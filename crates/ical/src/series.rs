// SPDX-License-Identifier: MIT OR Apache-2.0
//! Changing one occurrence of a repeating event, or ending a series early.
//! These edit the stored text line by line, so whatever we don't model
//! (other clients' properties, alarms, attachments) survives.

use super::*;

/// One VEVENT's logical lines, and its RECURRENCE-ID if it's an override.
struct Component {
    lines: Vec<String>,
    rid: Option<DateTime<Utc>>,
}

/// The lines outside any VEVENT (before and after them) and the VEVENTs.
fn split(ics: &str) -> (Vec<String>, Vec<Component>, Vec<String>) {
    let (mut head, mut comps, mut tail) = (vec![], vec![], vec![]);
    let mut cur: Option<Vec<String>> = None;
    for line in unfold(ics) {
        let upper = line.to_ascii_uppercase();
        if cur.is_none() && upper == "BEGIN:VEVENT" {
            cur = Some(vec![line]);
            continue;
        }
        if let Some(c) = cur.as_mut() {
            c.push(line);
            if upper == "END:VEVENT" {
                let lines = cur.take().unwrap();
                let rid = lines.iter().filter_map(|l| parse_line(l)).find(|p| p.name == "RECURRENCE-ID").and_then(|p| parse_time(&p)).map(|t| t.to_utc());
                comps.push(Component { lines, rid });
            }
            continue;
        }
        if comps.is_empty() { head.push(line) } else { tail.push(line) }
    }
    (head, comps, tail)
}

fn join(head: &[String], comps: &[Component], tail: &[String]) -> String {
    head.iter().chain(comps.iter().flat_map(|c| c.lines.iter())).chain(tail.iter()).map(|l| fold(l)).collect()
}

/// The master's top-level property index range: its own lines, before any
/// nested component (VALARM).
fn own_props(lines: &[String]) -> usize {
    lines.iter().skip(1).position(|l| l.to_ascii_uppercase().starts_with("BEGIN:")).map(|i| i + 1).unwrap_or(lines.len() - 1)
}

/// `name` written as the same kind of time as `like` (all-day, zoned,
/// floating or UTC), for RECURRENCE-ID and EXDATE.
pub fn time_like(name: &str, like: &IcalTime, t: DateTime<Utc>) -> String {
    match like {
        IcalTime::Date(_) => format!("{name};VALUE=DATE:{}", t.format("%Y%m%d")),
        IcalTime::Zoned(_, tz) => match tz.parse::<Tz>() {
            Ok(z) => format!("{name};TZID={tz}:{}", t.with_timezone(&z).format("%Y%m%dT%H%M%S")),
            Err(_) => format!("{name}:{}", t.format("%Y%m%dT%H%M%SZ")),
        },
        IcalTime::Floating(_) => format!("{name}:{}", t.format("%Y%m%dT%H%M%S")),
        IcalTime::Utc(_) => format!("{name}:{}", t.format("%Y%m%dT%H%M%SZ")),
    }
}

fn bump_sequence(lines: &mut Vec<String>) {
    let end = own_props(lines);
    match lines[..end].iter().position(|l| l.to_ascii_uppercase().starts_with("SEQUENCE:")) {
        Some(i) => {
            let n: i64 = lines[i][9..].trim().parse().unwrap_or(0);
            lines[i] = format!("SEQUENCE:{}", n + 1);
        }
        None => lines.insert(1, "SEQUENCE:1".into()),
    }
}

/// Leave the occurrence originally at `rid` out of the series: an EXDATE on
/// the master, and any changed copy of it removed.
pub fn exclude_occurrence(ics: &str, rid: DateTime<Utc>) -> String {
    let (head, mut comps, tail) = split(ics);
    comps.retain(|c| c.rid != Some(rid));
    if let Some(m) = comps.iter_mut().find(|c| c.rid.is_none()) {
        let start = parse(&m.lines.iter().map(|l| fold(l)).collect::<String>()).events.first().map(|e| e.start.clone());
        if let Some(start) = start {
            m.lines.insert(1, time_like("EXDATE", &start, rid));
        }
        bump_sequence(&mut m.lines);
    }
    join(&head, &comps, &tail)
}

/// Replace the changed copy of the occurrence at `rid` with `block` (a
/// VEVENT carrying that RECURRENCE-ID), or add it.
pub fn put_override(ics: &str, rid: DateTime<Utc>, block: &str) -> String {
    let (head, mut comps, tail) = split(ics);
    comps.retain(|c| c.rid != Some(rid));
    comps.push(Component { lines: unfold(block), rid: Some(rid) });
    join(&head, &comps, &tail)
}

/// The RRULE `rule` ending just before `rid`: no COUNT, and an UNTIL of the
/// day before (all-day series) or a second before, in UTC (RFC 5545 3.3.10).
pub fn rule_ending_before(rule: &str, start: &IcalTime, rid: DateTime<Utc>) -> String {
    let until = match start {
        IcalTime::Date(_) => (rid - Duration::days(1)).format("%Y%m%d").to_string(),
        IcalTime::Floating(_) => (rid - Duration::seconds(1)).format("%Y%m%dT%H%M%S").to_string(),
        _ => (rid - Duration::seconds(1)).format("%Y%m%dT%H%M%SZ").to_string(),
    };
    let mut parts: Vec<&str> = rule.trim().trim_start_matches("RRULE:").split(';').filter(|p| {
        let k = p.split('=').next().unwrap_or("").to_ascii_uppercase();
        !p.is_empty() && k != "COUNT" && k != "UNTIL"
    }).collect();
    let until = format!("UNTIL={until}");
    parts.push(&until);
    parts.join(";")
}

/// End the series before the occurrence at `rid`: the rule stops there, and
/// cancelled dates and changed occurrences from then on go.
pub fn end_series_before(ics: &str, rid: DateTime<Utc>) -> String {
    let (head, mut comps, tail) = split(ics);
    comps.retain(|c| c.rid.is_none_or(|r| r < rid));
    if let Some(m) = comps.iter_mut().find(|c| c.rid.is_none()) {
        let Some(master) = parse(&m.lines.iter().map(|l| fold(l)).collect::<String>()).events.into_iter().next() else { return join(&head, &comps, &tail) };
        let end = own_props(&m.lines);
        let mut kept = vec![];
        for (i, l) in m.lines.iter().enumerate() {
            let p = (i < end).then(|| parse_line(l)).flatten();
            match p {
                Some(p) if p.name == "RRULE" => kept.push(format!("RRULE:{}", rule_ending_before(&p.value, &master.start, rid))),
                Some(p) if p.name == "EXDATE" => {
                    let left: Vec<&str> = p.value.split(',').filter(|v| parse_time(&Prop { value: v.to_string(), ..p.clone() }).is_some_and(|t| t.to_utc() < rid)).collect();
                    if !left.is_empty() {
                        // The name and parameters: everything before the value.
                        kept.push(format!("{}:{}", &l[..l.len() - p.value.len() - 1], left.join(",")));
                    }
                }
                _ => kept.push(l.clone()),
            }
        }
        m.lines = kept;
        bump_sequence(&mut m.lines);
    }
    join(&head, &comps, &tail)
}

/// The number of occurrences the rule makes before `rid` (cancelled ones
/// included: COUNT counts them).
pub fn occurrences_before(master: &ParsedEvent, rid: DateTime<Utc>) -> usize {
    let bare = ParsedEvent { exdates: vec![], ..master.clone() };
    expand(&bare, &[], master.start_utc(), rid).iter().filter(|(s, _, _)| *s < rid).count()
}

/// A COUNT in `rule`, if it has one.
pub fn rule_count(rule: &str) -> Option<usize> {
    rule.split(';').find_map(|p| p.split_once('=').filter(|(k, _)| k.eq_ignore_ascii_case("COUNT")).and_then(|(_, v)| v.trim().parse().ok()))
}

/// `rule` with its COUNT set to `n`.
pub fn with_count(rule: &str, n: usize) -> String {
    rule.split(';').map(|p| if p.split('=').next().is_some_and(|k| k.eq_ignore_ascii_case("COUNT")) { format!("COUNT={n}") } else { p.to_string() }).collect::<Vec<_>>().join(";")
}
