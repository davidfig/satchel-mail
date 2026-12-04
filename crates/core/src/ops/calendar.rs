//! Calendar ops: event writes and deletes.

use chrono::{TimeZone, Utc};

use super::*;
use crate::provider::CalendarProvider;

impl Engine {
    pub(crate) async fn run_cal_op(&self, ctx: &SyncCtx, providers: &Providers, op: &OpRow) -> Result<()> {
        let cal = providers.calendar.as_ref().ok_or_else(|| anyhow!("account has no calendar provider"))?;
        let p = &op.payload;
        match op.kind.as_str() {
            "cal_put" => {
                let event_id = p["event_id"].as_str().context("event_id")?;
                let Some(ev) = self.store.get_event(event_id)? else { return Ok(()) };
                let Some(calendar) = self.store.get_calendar(&ev.calendar_id)? else { return Ok(()) };
                let remote = (!ev.remote_id.starts_with("local:")).then(|| ev.remote_id.clone());
                let series_remote_id = self.series_remote_id(&ev)?;
                let out = cal
                    .apply(ctx, &CalendarOp::Put { calendar_remote_id: calendar.remote_id.clone(), event_remote_id: remote.clone(), etag: ev.etag.clone(), uid: ev.uid.clone(), ics: ev.ics.clone(), series_remote_id })
                    .await?;
                let rid = out.event_remote_id.or(remote).unwrap_or_else(|| ev.remote_id.clone());
                self.store.set_event_remote(event_id, &rid, out.event_etag.as_deref())?;
            }
            "cal_delete" => {
                let calendar_remote = p["calendar_remote_id"].as_str().context("calendar_remote_id")?.to_string();
                let remote = p["remote_id"].as_str().context("remote_id")?.to_string();
                if !remote.starts_with("local:") {
                    let notify = p.get("notify").and_then(Value::as_bool).unwrap_or(true);
                    cal.apply(ctx, &CalendarOp::Delete { calendar_remote_id: calendar_remote, event_remote_id: remote, etag: p.get("etag").and_then(Value::as_str).map(String::from), notify })
                        .await?;
                }
            }
            "cal_alert" => {
                // Sharing is best effort: a failure isn't worth a warning or a resync.
                if let Err(e) = self.share_alert_op(ctx, cal.as_ref(), p).await {
                    if is_transient(&e) {
                        return Err(e);
                    }
                    warn!("sharing an alert failed: {e:#}");
                }
                return Ok(());
            }
            other => return Err(anyhow!("unknown calendar op {other}")),
        }
        ctx.calendar_changed();
        self.mirror_wake.notify_one();
        Ok(())
    }

    /// For a row holding only a changed occurrence, the remote id of the
    /// row holding its series, once the server has it.
    fn series_remote_id(&self, ev: &crate::store::StoredEvent) -> Result<Option<String>> {
        let only_override = satchel_ical::parse(&ev.ics).events.iter().all(|e| e.recurrence_id.is_some());
        if !only_override {
            return Ok(None);
        }
        Ok(self
            .store
            .events_by_uid(&ev.account_id, &ev.uid)?
            .into_iter()
            .filter(|r| r.calendar_id == ev.calendar_id && r.id != ev.id && !r.remote_id.starts_with("local:"))
            .find(|r| satchel_ical::parse(&r.ics).events.iter().any(|e| e.recurrence_id.is_none()))
            .map(|r| r.remote_id))
    }

    /// A `cal_alert` op: the event's alarm state as it's stored now (0086).
    async fn share_alert_op(&self, ctx: &SyncCtx, cal: &dyn CalendarProvider, p: &Value) -> Result<()> {
        let event_id = p["event_id"].as_str().context("event_id")?;
        let Some(ev) = self.store.get_event(event_id)? else { return Ok(()) };
        let Some(calendar) = self.store.get_calendar(&ev.calendar_id)? else { return Ok(()) };
        if ev.remote_id.starts_with("local:") {
            return Ok(());
        }
        let ms = |k: &str| p[k].as_i64().and_then(|t| Utc.timestamp_millis_opt(t).single());
        let op = CalendarOp::Alert {
            calendar_remote_id: calendar.remote_id,
            event_remote_id: ev.remote_id.clone(),
            etag: ev.etag.clone(),
            ics: ev.ics.clone(),
            minutes_before: p["minutes_before"].as_i64().and_then(|m| i32::try_from(m).ok()).context("minutes_before")?,
            trigger: ms("trigger").context("trigger")?,
            snoozed_until: ms("until"),
        };
        let out = cal.apply(ctx, &op).await?;
        // A new etag means the server took the write; keep it so the next
        // edit isn't refused as a conflict.
        if let Some(etag) = &out.event_etag {
            self.store.set_event_etag(event_id, etag)?;
        }
        Ok(())
    }
}
