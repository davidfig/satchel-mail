//! Sharing alert dismissals and snoozes between devices (0086).
//!
//! The shared state lives in the stored event, on each alarm, as
//! [`satchel_ical::AlarmState`] (ACKNOWLEDGED and X-SATCHEL-SNOOZE). Each
//! provider carries it to and from its server: CalDAV as those properties,
//! Google in a private extended property, Outlook through its own reminder
//! dismiss and snooze. Dismissing or snoozing here writes the stored event
//! and queues a `cal_alert` op; the alerts worker reads it back when deciding
//! what goes off (`alerts.rs`).

use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Utc};
use satchel_ical::AlarmState;
use serde_json::json;
use tracing::warn;

use super::alerts::{occurrence_of, parse_alert_id, trigger};
use crate::engine::Engine;
use crate::store::{AlertState, Store};

/// The alarm states of each event's master, by minutes before the start.
fn states_of(ics: &str) -> HashMap<i32, AlarmState> {
    let parsed = satchel_ical::parse(ics);
    let master = parsed.events.iter().find(|e| e.recurrence_id.is_none()).or(parsed.events.first());
    master.map(|m| m.alarm_states().into_iter().collect()).unwrap_or_default()
}

/// Shared alarm states, read once per event during a pass.
pub(super) struct Shared<'a> {
    store: &'a Store,
    events: HashMap<String, HashMap<i32, AlarmState>>,
}

impl<'a> Shared<'a> {
    pub(super) fn new(store: &'a Store) -> Self {
        Self { store, events: HashMap::new() }
    }

    pub(super) fn get(&mut self, event_id: &str, minutes_before: i32) -> Result<AlarmState> {
        if !self.events.contains_key(event_id) {
            let states = self.store.get_event(event_id)?.map(|e| states_of(&e.ics)).unwrap_or_default();
            self.events.insert(event_id.to_string(), states);
        }
        Ok(self.events[event_id].get(&minutes_before).copied().unwrap_or_default())
    }
}

/// An alert that is showing on this device: what a provider needs to look
/// up whether it was dismissed or snoozed elsewhere.
#[derive(Debug, Clone)]
pub struct ShowingAlert {
    pub event_id: String,
    pub event_remote_id: String,
    pub title: String,
    pub occurrence_start: DateTime<Utc>,
    pub occurrence_end: DateTime<Utc>,
    pub minutes_before: i32,
    /// When it went off (before any snooze).
    pub trigger: DateTime<Utc>,
}

/// The alerts showing now for `account_id`'s events.
pub(crate) fn showing_alerts(store: &Store, account_id: &str, now: DateTime<Utc>) -> Result<Vec<ShowingAlert>> {
    let mut out = vec![];
    for r in store.list_alert_rows()? {
        if r.state == AlertState::Dismissed || (r.state == AlertState::Snoozed && r.due_at > now) {
            continue;
        }
        let Some(ev) = store.get_event(&r.event_id)?.filter(|e| e.account_id == account_id) else { continue };
        let Some(o) = occurrence_of(store, &r.event_id, r.occurrence)? else { continue };
        let Some(at) = trigger(&o, r.minutes_before) else { continue };
        out.push(ShowingAlert {
            event_id: r.event_id,
            event_remote_id: ev.remote_id,
            title: o.event.title.clone(),
            occurrence_start: o.start,
            occurrence_end: o.end,
            minutes_before: r.minutes_before,
            trigger: at,
        });
    }
    Ok(out)
}

/// Record what another device did to an alarm, as a provider learned it.
/// Only ever adds to what's known: a later dismissal, or a snooze.
pub(crate) fn learn_alarm_state(store: &Store, event_id: &str, minutes_before: i32, learned: AlarmState) -> Result<bool> {
    let Some(ev) = store.get_event(event_id)? else { return Ok(false) };
    let mut st = states_of(&ev.ics).get(&minutes_before).copied().unwrap_or_default();
    let before = st;
    if let Some(t) = learned.acknowledged {
        st.dismiss(t);
    }
    if learned.snooze.is_some() {
        st.snooze = learned.snooze;
    }
    if st == before {
        return Ok(false);
    }
    store.set_event_alarms(event_id, &satchel_ical::set_alarm_state(&ev.ics, minutes_before, st))?;
    Ok(true)
}

impl Engine {
    /// Tell the account's other devices that alert `id` was dismissed
    /// (`until: None`) or snoozed. Failing here only costs the sharing, so
    /// it's logged rather than returned.
    pub(super) fn share_alert(&self, id: &str, until: Option<DateTime<Utc>>) {
        if let Err(e) = self.try_share_alert(id, until) {
            warn!("sharing alert {id}: {e:#}");
        }
    }

    fn try_share_alert(&self, id: &str, until: Option<DateTime<Utc>>) -> Result<()> {
        let Some((event_id, start, minutes)) = parse_alert_id(id) else { return Ok(()) };
        let Some(ev) = self.store.get_event(&event_id)? else { return Ok(()) };
        if self.store.get_calendar(&ev.calendar_id)?.is_none_or(|c| c.cal.read_only) {
            return Ok(());
        }
        let Some(o) = occurrence_of(&self.store, &event_id, start)? else { return Ok(()) };
        let Some(at) = trigger(&o, minutes) else { return Ok(()) };
        let mut st = states_of(&ev.ics).get(&minutes).copied().unwrap_or_default();
        let before = st;
        match until {
            Some(u) => st.snooze = Some((at, u)),
            None => st.dismiss(at),
        }
        if st == before {
            return Ok(());
        }
        self.store.set_event_alarms(&event_id, &satchel_ical::set_alarm_state(&ev.ics, minutes, st))?;
        if !ev.remote_id.starts_with("local:") {
            let payload = json!({ "event_id": event_id, "minutes_before": minutes, "trigger": at.timestamp_millis(), "until": until.map(|u| u.timestamp_millis()) });
            self.enqueue(&ev.account_id, "cal_alert", payload, "user")?;
        }
        Ok(())
    }
}
