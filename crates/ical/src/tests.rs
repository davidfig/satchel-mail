// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

const ICS: &str = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:abc\r\nDTSTART;TZID=America/New_York:20260105T090000\r\nDTEND;TZID=America/New_York:20260105T093000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=10\r\nEXDATE;TZID=America/New_York:20260112T090000\r\nSUMMARY:Stand\r\n  up\r\nORGANIZER;CN=Bob:mailto:bob@x.test\r\nATTENDEE;CN=\"Alice, A\";PARTSTAT=NEEDS-ACTION:mailto:alice@x.test\r\nBEGIN:VALARM\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:abc\r\nRECURRENCE-ID;TZID=America/New_York:20260119T090000\r\nDTSTART;TZID=America/New_York:20260119T110000\r\nDTEND;TZID=America/New_York:20260119T113000\r\nSUMMARY:Moved\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[test]
fn parse_and_expand() {
    let c = parse(ICS);
    assert_eq!(c.method.as_deref(), Some("REQUEST"));
    assert_eq!(c.events.len(), 2);
    let m = &c.events[0];
    assert_eq!(m.summary, "Stand up");
    assert_eq!(m.attendees[0].name.as_deref(), Some("Alice, A"));
    assert_eq!(m.start_utc().to_rfc3339(), "2026-01-05T14:00:00+00:00");
    let from = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    let to = Utc.with_ymd_and_hms(2026, 2, 1, 0, 0, 0).unwrap();
    let occ = expand(m, &c.events[1..], from, to);
    // Jan 5, (12 excluded), 19 moved, 26
    assert_eq!(occ.len(), 3);
    assert_eq!(occ[1].0.to_rfc3339(), "2026-01-19T16:00:00+00:00");
    assert_eq!(occ[1].2, Some(0));
}

#[test]
fn roundtrip() {
    let c = parse(ICS);
    let e = c.events[0].to_event("cal", Some("alice@x.test"));
    assert_eq!(e.my_status, Some(PartStat::NeedsAction));
    let s = serialize(&e, &SerializeOpts::default());
    let back = parse(&s);
    assert_eq!(back.events[0].summary, "Stand up");
    assert_eq!(back.events[0].start_utc(), e.start);
    assert_eq!(back.events[0].rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO;COUNT=10"));
    let r = reply(&c.events[0], "alice@x.test", None, PartStat::Accepted);
    let changed = set_partstat(ICS, "alice@x.test", PartStat::Accepted);
    let back = parse(&changed);
    assert_eq!(back.events[0].attendees[0].status, PartStat::Accepted);
    assert_eq!(back.events[0].attendees[0].name.as_deref(), Some("Alice, A"));
    assert_eq!(override_blocks(ICS).len(), 1);
    let with = serialize(&e, &SerializeOpts { extra_components: &override_blocks(ICS), ..Default::default() });
    assert_eq!(parse(&with).events.len(), 2);
    assert!(r.contains("METHOD:REPLY"));
    assert!(r.contains("PARTSTAT=ACCEPTED"));
}

#[test]
fn durations() {
    assert_eq!(parse_duration("PT1H30M"), Some(Duration::minutes(90)));
    assert_eq!(parse_duration("P1D"), Some(Duration::days(1)));
    assert_eq!(parse_duration("P2W"), Some(Duration::weeks(2)));
}

#[test]
fn hostile_durations_do_not_panic() {
    for d in ["P99999999999999W", "P99999999D", "PT9999999999999H", "PT99999999999999999999S", "P3654D"] {
        assert_eq!(parse_duration(d), None, "{d}");
    }
    assert_eq!(parse_duration("P520W"), Some(Duration::weeks(520)));
    assert_eq!(parse_duration("-PT15M"), Some(-Duration::minutes(15)));
    for d in ["P99999999999999W", "P99999999D", "PT9999999999999H"] {
        let ics = format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART:20260105T090000Z\r\nDURATION:{d}\r\nRRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let c = parse(&ics);
        let e = &c.events[0];
        assert_eq!(e.end_utc(), e.start_utc());
        let from = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let to = Utc.with_ymd_and_hms(2026, 2, 1, 0, 0, 0).unwrap();
        assert_eq!(expand(e, &[], from, to).len(), 3);
    }
    // An all-day event on the last representable date doesn't overflow either.
    let max = parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:y\r\nDTSTART;VALUE=DATE:+2621431231\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
    if let Some(e) = max.events.first() {
        let _ = e.end_utc();
        let _ = expand(e, &[], DateTime::<Utc>::MIN_UTC, DateTime::<Utc>::MAX_UTC);
    }
}

#[test]
fn alarms() {
    let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261105T160000Z\r\nDTEND:20261105T170000Z\r\n\
        BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nX-WR-ALARMUID:\r\n x1\r\nEND:VALARM\r\n\
        BEGIN:VALARM\r\nACTION:AUDIO\r\nTRIGGER;RELATED=END:-PT2H\r\nEND:VALARM\r\n\
        BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER;VALUE=DATE-TIME:20261104T160000Z\r\nEND:VALARM\r\n\
        BEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-P1D\r\nEND:VALARM\r\nEND:VEVENT\r\n\
        BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID:20261112T160000Z\r\nDTSTART:20261112T170000Z\r\nDTEND:20261112T180000Z\r\n\
        BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:PT5M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let c = parse(ics);
    let minutes = |e: &ParsedEvent| e.alerts().iter().map(|a| a.minutes_before).collect::<Vec<_>>();
    // Relative to the start, to the end (1 hour long), and at a fixed time; email doesn't show.
    assert_eq!(minutes(&c.events[0]), [15, 60, 1440]);
    assert_eq!(minutes(&c.events[1]), [-5], "an override has its own");
    let blocks = alarm_blocks(ics);
    assert_eq!(blocks.iter().map(|b| b.1).collect::<Vec<_>>(), [true, true, true, false], "the master's only");
    assert!(blocks[0].0.contains("X-WR-ALARMUID:x1"));

    // Written back: new alerts first, then the blocks kept.
    let mut e = c.events[0].to_event("cal", None);
    e.alerts = Some(vec![Alert { minutes_before: 0 }, Alert { minutes_before: -10 }]);
    let kept = vec![blocks[3].0.clone()];
    let out = serialize(&e, &SerializeOpts { alarms: &kept, ..Default::default() });
    assert!(out.contains("TRIGGER:PT0S") && out.contains("TRIGGER:PT10M") && out.contains("ACTION:EMAIL"), "{out}");
    assert_eq!(minutes(&parse(&out).events[0]), [0, -10]);
}

#[test]
fn alarm_state_is_set_on_the_master_only() {
    let at = |s: &str| Utc.from_utc_datetime(&NaiveDateTime::parse_from_str(s, "%Y%m%dT%H%M%S").unwrap());
    // The override has an alarm at the same time; it isn't the master's.
    let ics = ICS.replace("SUMMARY:Moved\r\n", "SUMMARY:Moved\r\nBEGIN:VALARM\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\n");
    let trigger = at("20260105T135000");
    let mut st = AlarmState::default();
    st.snooze = Some((trigger, at("20260105T140000")));
    let out = set_alarm_state(&ics, 10, st);
    assert_eq!(out.matches("X-SATCHEL-SNOOZE:20260105T135000Z/20260105T140000Z").count(), 1, "{out}");
    let p = parse(&out);
    assert_eq!(p.events[0].alarm_states(), vec![(10, st)]);
    assert_eq!(p.events[1].alarm_states(), vec![(10, AlarmState::default())]);
    assert_eq!(st.snoozed_until(trigger + Duration::seconds(30)), Some(at("20260105T140000")));

    // Dismissing replaces the snooze; it covers that alert and earlier ones.
    st.dismiss(trigger);
    let out = set_alarm_state(&out, 10, st);
    assert!(out.contains("ACKNOWLEDGED:20260105T135000Z") && !out.contains("X-SATCHEL-SNOOZE"), "{out}");
    let st = parse(&out).events[0].alarm_states()[0].1;
    assert!(st.dismissed(trigger) && st.dismissed(trigger - Duration::days(7)) && !st.dismissed(trigger + Duration::days(7)));
    // Nothing else changed.
    assert_eq!(out.replace("ACKNOWLEDGED:20260105T135000Z\r\n", ""), crate::unfold(&ics).iter().map(|l| fold(l)).collect::<String>());
    // No alarm that many minutes before: unchanged.
    assert_eq!(set_alarm_state(&out, 30, AlarmState::default()), out);
}

#[test]
fn exclude_one_occurrence_keeps_the_rest() {
    let jan19 = Utc.with_ymd_and_hms(2026, 1, 19, 14, 0, 0).unwrap();
    let jan26 = Utc.with_ymd_and_hms(2026, 1, 26, 14, 0, 0).unwrap();
    // The moved Jan 19 goes with its override; Jan 26 is a plain EXDATE.
    let out = exclude_occurrence(&exclude_occurrence(ICS, jan19), jan26);
    assert!(out.contains("EXDATE;TZID=America/New_York:20260126T090000\r\n"), "{out}");
    assert!(!out.contains("RECURRENCE-ID"), "{out}");
    assert!(out.contains("SEQUENCE:2"));
    assert!(out.contains("BEGIN:VALARM"), "alarms survive");
    let c = parse(&out);
    let occ = expand(&c.events[0], &c.events[1..], Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(), Utc.with_ymd_and_hms(2026, 2, 10, 0, 0, 0).unwrap());
    let days: Vec<String> = occ.iter().map(|o| o.0.format("%d").to_string()).collect();
    assert_eq!(days, ["05", "02", "09"]);
}

#[test]
fn replace_an_override() {
    let jan19 = Utc.with_ymd_and_hms(2026, 1, 19, 14, 0, 0).unwrap();
    let block = "BEGIN:VEVENT\r\nUID:abc\r\nRECURRENCE-ID;TZID=America/New_York:20260119T090000\r\nDTSTART;TZID=America/New_York:20260119T130000\r\nDTEND;TZID=America/New_York:20260119T133000\r\nSUMMARY:Later\r\nEND:VEVENT";
    let c = parse(&put_override(ICS, jan19, block));
    assert_eq!(c.events.len(), 2);
    assert_eq!(c.events[1].summary, "Later");
}

#[test]
fn end_a_series_early() {
    let jan19 = Utc.with_ymd_and_hms(2026, 1, 19, 14, 0, 0).unwrap();
    let out = end_series_before(ICS, jan19);
    let c = parse(&out);
    assert_eq!(c.events.len(), 1, "the override from Jan 19 on is gone");
    assert_eq!(c.events[0].rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO;UNTIL=20260119T135959Z"));
    assert_eq!(c.events[0].exdates.len(), 1, "an earlier EXDATE stays");
    let occ = expand(&c.events[0], &[], Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(), Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap());
    assert_eq!(occ.len(), 1, "Jan 5 only (Jan 12 was cancelled)");
    // Counting for the new series: Jan 5 and the cancelled Jan 12 came first.
    assert_eq!(occurrences_before(&parse(ICS).events[0], jan19), 2);
    assert_eq!(with_count("FREQ=WEEKLY;COUNT=10", 8), "FREQ=WEEKLY;COUNT=8");
    assert_eq!(rule_count("FREQ=WEEKLY;BYDAY=MO;COUNT=10"), Some(10));
    // All-day series end on the day before.
    let day = IcalTime::Date(NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    assert_eq!(rule_ending_before("FREQ=DAILY;UNTIL=20270101", &day, Utc.with_ymd_and_hms(2026, 1, 9, 0, 0, 0).unwrap()), "FREQ=DAILY;UNTIL=20260108");
}

#[test]
fn recurrence_id_matches_the_start() {
    let t = Utc.with_ymd_and_hms(2026, 1, 19, 14, 0, 0).unwrap();
    assert_eq!(time_like("RECURRENCE-ID", &IcalTime::Zoned(t.naive_utc(), "America/New_York".into()), t), "RECURRENCE-ID;TZID=America/New_York:20260119T090000");
    assert_eq!(time_like("RECURRENCE-ID", &IcalTime::Utc(t), t), "RECURRENCE-ID:20260119T140000Z");
    assert_eq!(time_like("EXDATE", &IcalTime::Date(t.date_naive()), t), "EXDATE;VALUE=DATE:20260119");
}
