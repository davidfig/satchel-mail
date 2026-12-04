//! Changing or deleting one occurrence of a repeating event, or it and the
//! ones after it (0087).
//!
//! Where a changed occurrence lives depends on the server. CalDAV keeps a
//! series in one resource, so the override is a VEVENT in the master's text.
//! Google keeps each changed occurrence as an event of its own, so the
//! override is a row of its own, written to the server's instance of the
//! series. Outlook stores every occurrence as its own event already, so its
//! events never come here.

use anyhow::Result;
use chrono::{DateTime, Utc};
use satchel_api::*;
use satchel_ical::ParsedEvent;
use serde_json::json;

use crate::engine::Engine;
use crate::error::{invalid, not_found};
use crate::store::{Store, StoredCalendar, StoredEvent, new_id};

/// A repeating event as stored.
struct Series {
    cal: StoredCalendar,
    /// The row holding the master (the RRULE).
    row: StoredEvent,
    master: ParsedEvent,
    /// The rows that hold only a changed occurrence (Google), with its RECURRENCE-ID.
    overrides: Vec<(StoredEvent, DateTime<Utc>)>,
    /// Whether changed occurrences get rows of their own.
    separate: bool,
    owner: String,
}

impl Series {
    fn override_row(&self, rid: DateTime<Utc>) -> Option<&StoredEvent> {
        self.overrides.iter().find(|(_, r)| *r == rid).map(|(s, _)| s)
    }
}

/// The series `event_id` belongs to (its master's row or a changed
/// occurrence's), and the account's kind.
fn load_series(store: &Store, event_id: &str) -> Result<(Series, ProviderKind)> {
    let stored = store.get_event(event_id)?.ok_or_else(|| not_found("event"))?;
    let cal = store.get_calendar(&stored.calendar_id)?.ok_or_else(|| not_found("calendar"))?;
    let acc = store.get_account(&stored.account_id)?.ok_or_else(|| not_found("account"))?;
    let mut master = None;
    let mut overrides = vec![];
    for row in store.events_by_uid(&stored.account_id, &stored.uid)?.into_iter().filter(|r| r.calendar_id == stored.calendar_id) {
        let parsed = satchel_ical::parse(&row.ics).events;
        if let Some(m) = parsed.iter().find(|e| e.recurrence_id.is_none() && e.rrule.is_some()) {
            master = Some((row.clone(), m.clone()));
        } else if let Some(rid) = parsed.first().and_then(|e| e.recurrence_id.as_ref()) {
            overrides.push((row.clone(), rid.to_utc()));
        }
    }
    let (row, master) = master.ok_or_else(|| invalid("this event doesn't repeat"))?;
    let series = Series { cal, row, master, overrides, separate: acc.kind == ProviderKind::Gmail, owner: acc.email };
    Ok((series, acc.kind))
}

/// The occurrence of a repeating event that `rid` names, as an event: at
/// its own time (a changed occurrence's, if it was changed), with the
/// series' rule and UID. Refuses a time the series doesn't have, or an
/// occurrence that was deleted.
pub fn occurrence_event(store: &Store, event_id: &str, rid: DateTime<Utc>) -> Result<Event> {
    let (s, _) = load_series(store, event_id)?;
    let missing = || invalid("this event has no occurrence at that recurrence_id; use one from list_events or AGENDA.md");
    let is_rid = |e: &ParsedEvent| e.recurrence_id.as_ref().is_some_and(|r| r.to_utc() == rid);
    let changed = s
        .override_row(rid)
        .and_then(|row| satchel_ical::parse(&row.ics).events.into_iter().find(is_rid).map(|p| (row.id.clone(), p)))
        .or_else(|| satchel_ical::parse(&s.row.ics).events.into_iter().find(is_rid).map(|p| (s.row.id.clone(), p)));
    let mut e = match changed {
        Some((id, o)) => {
            let mut e = o.to_event(&s.cal.cal.id, Some(&s.owner));
            e.id = Some(id);
            e
        }
        None => {
            // EXDATEs drop deleted occurrences from the expansion.
            if !satchel_ical::expand(&s.master, &[], rid, rid + chrono::Duration::seconds(1)).iter().any(|(start, _, _)| *start == rid) {
                return Err(missing());
            }
            let mut e = s.master.to_event(&s.cal.cal.id, Some(&s.owner));
            let length = e.end - e.start;
            (e.start, e.end) = (rid, rid + length);
            e.id = Some(s.row.id.clone());
            e
        }
    };
    if e.status == EventStatus::Cancelled {
        return Err(missing());
    }
    e.rrule = s.master.rrule.clone();
    e.uid = Some(s.master.uid.clone());
    Ok(e)
}

impl Engine {
    /// The series `event_id` belongs to, if it can change one occurrence at a time.
    fn series(&self, event_id: &str) -> Result<Series> {
        let (s, kind) = load_series(&self.store, event_id)?;
        if s.cal.cal.read_only {
            return Err(invalid("calendar is read-only"));
        }
        // Outlook's occurrences sync as events of their own; a series made
        // here can only change as a whole until they arrive.
        if kind == ProviderKind::Graph {
            return Err(invalid("Outlook can't change one occurrence of this series yet; change the whole series, or wait for the next sync"));
        }
        Ok(s)
    }

    /// For a proposal: that `o` can apply to the series `event_id` is in.
    /// Returns the occurrence as it is now.
    pub(crate) fn check_occurrence(&self, event_id: &str, o: &OccurrenceEdit) -> Result<Event> {
        self.series(event_id)?;
        occurrence_event(&self.store, event_id, o.recurrence_id)
    }

    pub(crate) fn update_occurrence(&self, mut e: Event, o: OccurrenceEdit, actor: &str) -> Result<Event> {
        let s = self.series(e.id.as_deref().ok_or_else(|| invalid("event id required"))?)?;
        let rid = o.recurrence_id;
        let first = rid <= s.master.start_utc();
        match o.scope {
            RecurrenceScope::All => self.update_series(&s, e, rid, actor),
            RecurrenceScope::Following if first => self.update_series(&s, e, rid, actor),
            RecurrenceScope::Following => {
                if !s.master.attendees.is_empty() && s.master.organizer.as_ref().is_some_and(|x| !x.email.eq_ignore_ascii_case(&s.owner)) {
                    return Err(invalid("only the organizer can change the rest of a series"));
                }
                // The new series keeps what's left of a COUNT, if the rule is unchanged.
                if let (Some(rule), Some(old)) = (e.rrule.clone(), s.master.rrule.as_deref())
                    && rule == old
                    && let Some(n) = satchel_ical::rule_count(old)
                {
                    let left = n.saturating_sub(satchel_ical::occurrences_before(&s.master, rid)).max(1);
                    e.rrule = Some(satchel_ical::with_count(old, left));
                }
                self.end_series_before(&s, rid, actor)?;
                e.id = None;
                e.uid = None;
                self.create_event(e, actor)
            }
            RecurrenceScope::This => {
                if e.calendar_id != s.cal.cal.id {
                    return Err(invalid("one occurrence can't move to another calendar; change the whole series instead"));
                }
                self.validate_event(&e)?;
                e.rrule = None;
                e.uid = Some(s.master.uid.clone());
                if e.alerts.is_none() {
                    e.alerts = Some(s.master.alerts());
                }
                let id = self.put_override(&s, &e, rid, actor)?;
                self.store.audit(actor, "occurrence_updated", &json!({ "title": e.title, "start": e.start }))?;
                e.id = Some(id);
                Ok(e)
            }
        }
    }

    /// A change to the whole series made from one occurrence: the series
    /// moves by as much as that occurrence did.
    fn update_series(&self, s: &Series, mut e: Event, rid: DateTime<Utc>, actor: &str) -> Result<Event> {
        let shown = match (s.separate, s.override_row(rid)) {
            (true, Some(row)) => satchel_ical::parse(&row.ics).events.first().map(|x| x.start_utc()),
            _ => satchel_ical::parse(&s.row.ics).events.iter().find(|x| x.recurrence_id.as_ref().is_some_and(|r| r.to_utc() == rid)).map(|x| x.start_utc()),
        }
        .unwrap_or(rid);
        let length = e.end - e.start;
        e.start = s.master.start_utc() + (e.start - shown);
        e.end = e.start + length;
        e.id = Some(s.row.id.clone());
        self.update_event(e, actor)
    }

    pub(crate) fn delete_occurrence(&self, event_id: &str, o: OccurrenceEdit, actor: &str) -> Result<()> {
        let s = self.series(event_id)?;
        let rid = o.recurrence_id;
        match o.scope {
            RecurrenceScope::Following if rid > s.master.start_utc() => self.end_series_before(&s, rid, actor),
            RecurrenceScope::All | RecurrenceScope::Following => {
                // The server drops the series' changed occurrences with it.
                for (row, _) in &s.overrides {
                    self.store.delete_event(&row.id)?;
                }
                self.delete_event(&s.row.id, actor)
            }
            RecurrenceScope::This if s.separate => {
                // A cancelled override: Google deletes that instance.
                let mut e = s.master.to_event(&s.cal.cal.id, None);
                let length = e.end - e.start;
                (e.start, e.end, e.rrule, e.status) = (rid, rid + length, None, EventStatus::Cancelled);
                self.put_override(&s, &e, rid, actor)?;
                self.store.audit(actor, "occurrence_deleted", &json!({ "title": e.title, "start": rid }))?;
                Ok(())
            }
            RecurrenceScope::This => {
                let ics = satchel_ical::exclude_occurrence(&s.row.ics, rid);
                self.rewrite_series(&s, &ics, actor)?;
                self.store.audit(actor, "occurrence_deleted", &json!({ "title": s.master.summary, "start": rid }))?;
                Ok(())
            }
        }
    }

    /// Write `e` as the changed occurrence at `rid`; returns the row it's in.
    fn put_override(&self, s: &Series, e: &Event, rid: DateTime<Utc>, actor: &str) -> Result<String> {
        let opts = satchel_ical::SerializeOpts {
            sequence: s.master.sequence + 1,
            recurrence_id: Some(satchel_ical::time_like("RECURRENCE-ID", &s.master.start, rid)),
            ..Default::default()
        };
        let ics = satchel_ical::serialize(e, &opts);
        if !s.separate {
            let block = satchel_ical::override_blocks(&ics).pop().ok_or_else(|| invalid("invalid event"))?;
            self.rewrite_series(s, &satchel_ical::put_override(&s.row.ics, rid, &block), actor)?;
            return Ok(s.row.id.clone());
        }
        let parsed = satchel_ical::parse(&ics);
        let range = crate::calendar::series_range(&parsed.events);
        let id = match s.override_row(rid) {
            Some(row) => {
                self.store.update_event_ics(&row.id, &ics, &e.title, e.location.trim(), range, false)?;
                row.id.clone()
            }
            None => self.store.upsert_event(&s.cal.cal.id, &s.cal.cal.account_id, &format!("local:{}", new_id()), None, &s.master.uid, &ics, &e.title, e.location.trim(), range, false, true)?,
        };
        self.enqueue(&s.cal.cal.account_id, "cal_put", json!({ "event_id": id }), actor)?;
        self.emit(CoreEvent::CalendarChanged { account_id: s.cal.cal.account_id.clone() });
        Ok(id)
    }

    /// End the series before `rid`. Changed occurrences from then on go too.
    fn end_series_before(&self, s: &Series, rid: DateTime<Utc>, actor: &str) -> Result<()> {
        for (row, _) in s.overrides.iter().filter(|(_, r)| *r >= rid) {
            self.store.delete_event(&row.id)?;
            if !row.remote_id.starts_with("local:") {
                self.enqueue(&row.account_id, "cal_delete", json!({ "calendar_remote_id": s.cal.remote_id, "remote_id": row.remote_id, "etag": row.etag, "notify": false }), actor)?;
            }
        }
        self.rewrite_series(s, &satchel_ical::end_series_before(&s.row.ics, rid), actor)?;
        self.store.audit(actor, "series_ended", &json!({ "title": s.master.summary, "before": rid }))
    }

    /// Store the series' new text and send it to the server.
    fn rewrite_series(&self, s: &Series, ics: &str, actor: &str) -> Result<()> {
        let parsed = satchel_ical::parse(ics);
        let range = crate::calendar::series_range(&parsed.events);
        self.store.update_event_ics(&s.row.id, ics, &s.master.summary, s.master.location.trim(), range, true)?;
        self.enqueue(&s.row.account_id, "cal_put", json!({ "event_id": s.row.id }), actor)?;
        self.emit(CoreEvent::CalendarChanged { account_id: s.row.account_id.clone() });
        Ok(())
    }
}
