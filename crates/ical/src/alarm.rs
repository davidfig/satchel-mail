// SPDX-License-Identifier: MIT OR Apache-2.0
//! VALARMs: reading an event's alerts and writing them back (0056).

use super::*;

/// Marks an alarm that came from a calendar's default reminders, so a
/// provider can tell "still the defaults" from an explicit choice.
pub const DEFAULT_MARK: &str = "X-SATCHEL-DEFAULT:TRUE";

/// When an alarm goes off.
#[derive(Debug, Clone, PartialEq)]
pub enum Trigger {
    /// Offset from the start (negative: before).
    Start(Duration),
    /// Offset from the end.
    End(Duration),
    At(DateTime<Utc>),
}

#[derive(Debug, Clone, Default)]
pub struct ParsedAlarm {
    /// DISPLAY, AUDIO, EMAIL… (uppercase).
    pub action: String,
    pub trigger: Option<Trigger>,
    /// From a calendar's default reminders (see [`DEFAULT_MARK`]).
    pub default: bool,
    /// Dismissed or snoozed on some device (0086).
    pub state: AlarmState,
}

/// The property that holds a shared snooze: `<trigger>/<until>`, both UTC.
pub const SNOOZE_PROP: &str = "X-SATCHEL-SNOOZE";

/// What every device should know about an alarm (0086): that its alerts
/// went off up to `acknowledged` were dismissed (RFC 9074 ACKNOWLEDGED),
/// and that the one that went off at `snooze.0` is snoozed until `snooze.1`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AlarmState {
    pub acknowledged: Option<DateTime<Utc>>,
    pub snooze: Option<(DateTime<Utc>, DateTime<Utc>)>,
}

impl AlarmState {
    pub fn is_empty(&self) -> bool {
        self.acknowledged.is_none() && self.snooze.is_none()
    }

    /// The VALARM properties that hold it.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![];
        if let Some(t) = self.acknowledged {
            out.push(format!("ACKNOWLEDGED:{}", fmt_utc(&t)));
        }
        if let Some((at, until)) = self.snooze {
            out.push(format!("{SNOOZE_PROP}:{}/{}", fmt_utc(&at), fmt_utc(&until)));
        }
        out
    }

    /// The alert that went off at `trigger` was dismissed.
    pub fn dismissed(&self, trigger: DateTime<Utc>) -> bool {
        self.acknowledged.is_some_and(|a| a >= trigger)
    }

    /// When the alert that went off at `trigger` is snoozed until, if it is.
    pub fn snoozed_until(&self, trigger: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.snooze.filter(|(at, _)| (*at - trigger).num_seconds().abs() < 60).map(|(_, until)| until)
    }

    /// Dismiss the alert that went off at `trigger` (and any before it).
    pub fn dismiss(&mut self, trigger: DateTime<Utc>) {
        self.acknowledged = Some(self.acknowledged.map_or(trigger, |a| a.max(trigger)));
        if self.snooze.is_some_and(|(at, _)| at <= trigger + Duration::seconds(59)) {
            self.snooze = None;
        }
    }
}

fn utc_basic(s: &str) -> Option<DateTime<Utc>> {
    NaiveDateTime::parse_from_str(s.trim().strip_suffix('Z')?, "%Y%m%dT%H%M%S").ok().map(|n| Utc.from_utc_datetime(&n))
}

impl ParsedAlarm {
    /// Alarms that show on screen (or play a sound): the ones Satchel fires.
    pub fn shows(&self) -> bool {
        matches!(self.action.as_str(), "DISPLAY" | "AUDIO" | "")
    }

    pub(crate) fn read(&mut self, p: &Prop) {
        match p.name.as_str() {
            "ACTION" => self.action = p.value.trim().to_ascii_uppercase(),
            "TRIGGER" => {
                let v = p.value.trim();
                self.trigger = if p.param("VALUE").is_some_and(|x| x.eq_ignore_ascii_case("DATE-TIME")) {
                    parse_time(p).map(|t| Trigger::At(t.to_utc()))
                } else {
                    let d = parse_duration(v);
                    match p.param("RELATED") {
                        Some(r) if r.eq_ignore_ascii_case("END") => d.map(Trigger::End),
                        _ => d.map(Trigger::Start),
                    }
                };
            }
            "ACKNOWLEDGED" => self.state.acknowledged = parse_time(p).map(|t| t.to_utc()),
            SNOOZE_PROP => self.state.snooze = p.value.split_once('/').and_then(|(a, b)| Some((utc_basic(a)?, utc_basic(b)?))),
            _ if format!("{}:{}", p.name, p.value.trim()).eq_ignore_ascii_case(DEFAULT_MARK) => self.default = true,
            _ => {}
        }
    }
}

impl ParsedEvent {
    /// The alarms that show, as minutes before the start.
    pub fn alerts(&self) -> Vec<Alert> {
        self.alarms.iter().filter(|a| a.shows()).filter_map(|a| Some(Alert { minutes_before: self.minutes_before(a)? })).collect()
    }

    /// The shared state of each alarm that shows, by minutes before the
    /// start (0086). Alarms at the same time share one state.
    pub fn alarm_states(&self) -> Vec<(i32, AlarmState)> {
        self.alarms.iter().filter(|a| a.shows()).filter_map(|a| Some((self.minutes_before(a)?, a.state))).collect()
    }

    /// When `a` goes off, in minutes before this event's start.
    pub fn minutes_before(&self, a: &ParsedAlarm) -> Option<i32> {
        let before = match a.trigger.as_ref()? {
            Trigger::Start(d) => -*d,
            Trigger::End(d) => -(self.duration() + *d),
            Trigger::At(t) => self.start_utc() - *t,
        };
        i32::try_from(before.num_minutes()).ok()
    }
}

/// A VALARM block, folded and CRLF-separated, without a trailing CRLF.
pub fn valarm(minutes_before: i32, action: &str, extra: &[&str]) -> String {
    let m = i64::from(minutes_before);
    let trigger = if m == 0 { "PT0S".to_string() } else { format!("{}PT{}M", if m > 0 { "-" } else { "" }, m.abs()) };
    let mut lines = vec!["BEGIN:VALARM".to_string(), format!("ACTION:{action}"), format!("TRIGGER:{trigger}")];
    if action != "AUDIO" {
        lines.push("DESCRIPTION:Reminder".into());
    }
    if action == "EMAIL" {
        lines.push("SUMMARY:Reminder".into());
    }
    lines.extend(extra.iter().map(|s| s.to_string()));
    lines.push("END:VALARM".into());
    lines.iter().map(|l| fold(l)).collect::<String>().trim_end().to_string()
}

/// The VALARM blocks of the master component (the VEVENT without a
/// RECURRENCE-ID), refolded, each with whether it shows on screen.
pub fn alarm_blocks(ics: &str) -> Vec<(String, bool)> {
    let mut found: Option<Vec<(String, bool)>> = None;
    let mut cur: Vec<(String, bool)> = vec![];
    let mut alarm: Option<(String, ParsedAlarm)> = None;
    let (mut in_event, mut is_override, mut depth) = (false, false, 0);
    for l in unfold(ics) {
        let upper = l.to_ascii_uppercase();
        if upper == "BEGIN:VEVENT" {
            (in_event, is_override, depth) = (true, false, 0);
            cur.clear();
            continue;
        }
        if !in_event {
            continue;
        }
        if upper == "END:VEVENT" {
            in_event = false;
            if !is_override && found.is_none() {
                found = Some(std::mem::take(&mut cur));
            }
            continue;
        }
        if upper.starts_with("BEGIN:") {
            depth += 1;
            if depth == 1 && upper == "BEGIN:VALARM" {
                alarm = Some((String::new(), ParsedAlarm::default()));
            }
        }
        if let Some((text, a)) = alarm.as_mut() {
            text.push_str(&fold(&l));
            if depth == 1 && let Some(p) = parse_line(&l) {
                a.read(&p);
            }
        }
        if upper.starts_with("END:") {
            depth -= 1;
            if depth == 0 && let Some((text, a)) = alarm.take() {
                cur.push((text.trim_end().to_string(), a.shows()));
            }
        } else if depth == 0 && upper.starts_with("RECURRENCE-ID") {
            is_override = true;
        }
    }
    found.unwrap_or_default()
}

/// `ics` with the master's alarms that show `minutes_before` the start
/// carrying `state` (0086). Everything else is left as it was.
pub fn set_alarm_state(ics: &str, minutes_before: i32, state: AlarmState) -> String {
    let parsed = parse(ics);
    let Some(master) = parsed.events.iter().find(|e| e.recurrence_id.is_none()) else { return ics.to_string() };
    let mut out: Vec<String> = vec![];
    let mut event: Option<Vec<String>> = None;
    for l in unfold(ics) {
        let upper = l.to_ascii_uppercase();
        match event.as_mut() {
            None if upper == "BEGIN:VEVENT" => event = Some(vec![l]),
            None => out.push(l),
            Some(lines) => {
                lines.push(l);
                if upper == "END:VEVENT" {
                    let lines = event.take().unwrap_or_default();
                    out.extend(set_in_event(lines, master, minutes_before, state));
                }
            }
        }
    }
    out.extend(event.unwrap_or_default());
    out.iter().map(|l| fold(l)).collect()
}

/// One VEVENT's lines, with matching alarms given `state` if it's the master.
fn set_in_event(lines: Vec<String>, master: &ParsedEvent, minutes_before: i32, state: AlarmState) -> Vec<String> {
    let name = |l: &str| parse_line(l).map(|p| p.name).unwrap_or_default();
    // Depth 1: the VEVENT's own properties.
    let mut depth = 0;
    let is_override = lines.iter().any(|l| {
        let u = l.to_ascii_uppercase();
        if u.starts_with("BEGIN:") {
            depth += 1;
        } else if u.starts_with("END:") {
            depth -= 1;
        }
        depth == 1 && name(l) == "RECURRENCE-ID"
    });
    if is_override {
        return lines;
    }
    let mut out = vec![];
    let mut alarm: Option<Vec<String>> = None;
    let mut depth = 0;
    for l in lines {
        let u = l.to_ascii_uppercase();
        if u.starts_with("BEGIN:") {
            depth += 1;
            if depth == 2 && u == "BEGIN:VALARM" {
                alarm = Some(vec![]);
            }
        }
        let ending = u.starts_with("END:");
        match alarm.as_mut() {
            Some(a) => a.push(l),
            None => out.push(l),
        }
        if ending {
            depth -= 1;
            if depth == 1 && let Some(block) = alarm.take() {
                let mut parsed = ParsedAlarm::default();
                for p in block[1..block.len() - 1].iter().filter_map(|l| parse_line(l)) {
                    parsed.read(&p);
                }
                if !(parsed.shows() && master.minutes_before(&parsed) == Some(minutes_before)) {
                    out.extend(block);
                    continue;
                }
                let end = block.len() - 1;
                out.extend(block[..end].iter().filter(|l| !matches!(name(l).as_str(), "ACKNOWLEDGED" | SNOOZE_PROP)).cloned());
                out.extend(state.lines());
                out.push(block[end].clone());
            }
        }
    }
    out
}
