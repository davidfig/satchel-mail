//! Changing and deleting single occurrences of a repeating event, and
//! splitting a series (0087).

mod support;

use chrono::{DateTime, Duration, TimeZone, Utc};
use support::mail::*;

/// Mondays at 15:00 UTC from 4 Jan 2027, six times.
const SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:standup-1\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20270104T150000Z\r\nDTEND:20270104T153000Z\r\nRRULE:FREQ=WEEKLY;COUNT=6\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

fn day(d: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2027, 1, d, 15, 0, 0).unwrap()
}

async fn list(engine: &Arc<Engine>) -> Vec<Occurrence> {
    let from = Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap();
    let v = engine.handle(&Caller::User, Command::ListEvents { from, to: from + Duration::days(60), calendar_ids: None }).await.unwrap();
    serde_json::from_value(v).unwrap()
}

/// Sync the series in and return its occurrences.
async fn synced(engine: &Arc<Engine>, fake: &Fake, account: &str) -> Vec<Occurrence> {
    fake.events.lock().unwrap().push(("standup".into(), SERIES.into()));
    engine.handle(&Caller::User, Command::SyncNow { account_id: None }).await.unwrap();
    wait_for(|| !engine.store().events_by_uid(account, "standup-1").unwrap().is_empty()).await;
    list(engine).await
}

fn titles(occ: &[Occurrence]) -> Vec<(String, String)> {
    occ.iter().map(|o| (o.start.format("%m-%d %H:%M").to_string(), o.event.title.clone())).collect()
}

async fn update(engine: &Arc<Engine>, e: Event, rid: DateTime<Utc>, scope: RecurrenceScope) -> Event {
    let v = engine.handle(&Caller::User, Command::UpdateEvent { event: e, occurrence: Some(OccurrenceEdit { recurrence_id: rid, scope }) }).await.unwrap();
    serde_json::from_value(v).unwrap()
}

async fn delete(engine: &Arc<Engine>, id: &str, rid: DateTime<Utc>, scope: RecurrenceScope) {
    engine.handle(&Caller::User, Command::DeleteEvent { event_id: id.into(), occurrence: Some(OccurrenceEdit { recurrence_id: rid, scope }) }).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn google_keeps_each_changed_occurrence_as_its_own_event() {
    let (engine, fake, account, _dir) = setup().await;
    let occ = synced(&engine, &fake, &account).await;
    assert_eq!(occ.len(), 6);
    assert_eq!(occ[1].recurrence_id, Some(day(11)));

    let mut e = occ[1].event.clone();
    (e.title, e.start, e.end) = ("Standup (moved)".into(), day(11) + Duration::hours(2), day(11) + Duration::hours(3));
    update(&engine, e, day(11), RecurrenceScope::This).await;
    let id = occ[2].event.id.clone().unwrap();
    delete(&engine, &id, day(18), RecurrenceScope::This).await;

    let after = list(&engine).await;
    assert_eq!(
        titles(&after),
        [("01-04 15:00", "Standup"), ("01-11 17:00", "Standup (moved)"), ("01-25 15:00", "Standup"), ("02-01 15:00", "Standup"), ("02-08 15:00", "Standup")].map(|(a, b)| (a.to_string(), b.to_string()))
    );
    // The changed occurrence reopens as itself, still part of the series.
    assert_eq!(after[1].recurrence_id, Some(day(11)));
    assert_eq!(engine.store().events_by_uid(&account, "standup-1").unwrap().len(), 3, "the series and two occurrences");

    wait_for(|| fake.cal_puts.lock().unwrap().len() >= 2).await;
    let puts = fake.cal_puts.lock().unwrap().clone();
    assert!(puts.iter().all(|(ics, series)| ics.contains("RECURRENCE-ID:2027011") && series.as_deref() == Some("standup")), "{puts:?}");
    assert!(puts[1].0.contains("STATUS:CANCELLED"));
}

#[tokio::test(flavor = "multi_thread")]
async fn caldav_keeps_changed_occurrences_in_the_series() {
    let (engine, fake, account, _dir) = setup_imap().await;
    let occ = synced(&engine, &fake, &account).await;
    let mut e = occ[1].event.clone();
    e.title = "Standup (moved)".into();
    update(&engine, e, day(11), RecurrenceScope::This).await;
    delete(&engine, occ[2].event.id.as_deref().unwrap(), day(18), RecurrenceScope::This).await;

    let rows = engine.store().events_by_uid(&account, "standup-1").unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].ics.contains("EXDATE:20270118T150000Z"), "{}", rows[0].ics);
    assert!(rows[0].ics.contains("RECURRENCE-ID:20270111T150000Z"));
    assert_eq!(titles(&list(&engine).await).iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), ["Standup", "Standup (moved)", "Standup", "Standup", "Standup"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn this_and_following_splits_the_series() {
    let (engine, fake, account, _dir) = setup_imap().await;
    let occ = synced(&engine, &fake, &account).await;
    let mut e = occ[2].event.clone();
    (e.title, e.start, e.end) = ("Later standup".into(), day(18) + Duration::hours(1), day(18) + Duration::minutes(90));
    let new = update(&engine, e, day(18), RecurrenceScope::Following).await;

    assert_ne!(new.uid.as_deref(), Some("standup-1"), "a new series");
    assert_eq!(new.rrule.as_deref(), Some("FREQ=WEEKLY;COUNT=4"), "with what was left of the count");
    let old = engine.store().events_by_uid(&account, "standup-1").unwrap();
    assert!(old[0].ics.contains("RRULE:FREQ=WEEKLY;UNTIL=20270118T145959Z"), "{}", old[0].ics);
    assert_eq!(
        titles(&list(&engine).await).iter().map(|(d, t)| format!("{d} {t}")).collect::<Vec<_>>(),
        ["01-04 15:00 Standup", "01-11 15:00 Standup", "01-18 16:00 Later standup", "01-25 16:00 Later standup", "02-01 16:00 Later standup", "02-08 16:00 Later standup"]
    );

    // Deleting from the second occurrence on leaves the first.
    delete(&engine, &old[0].id, day(11), RecurrenceScope::Following).await;
    assert_eq!(list(&engine).await.iter().filter(|o| o.event.uid.as_deref() == Some("standup-1")).count(), 1);
    // From the first occurrence, "following" is the whole series.
    delete(&engine, &old[0].id, day(4), RecurrenceScope::Following).await;
    assert!(engine.store().events_by_uid(&account, "standup-1").unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn changing_all_from_an_occurrence_moves_the_series_by_as_much() {
    let (engine, fake, account, _dir) = setup().await;
    let occ = synced(&engine, &fake, &account).await;
    let mut e = occ[3].event.clone();
    (e.start, e.end) = (day(25) + Duration::minutes(30), day(25) + Duration::hours(1));
    update(&engine, e, day(25), RecurrenceScope::All).await;
    let after = list(&engine).await;
    assert_eq!(after.len(), 6);
    assert!(after.iter().all(|o| o.start.format("%H:%M").to_string() == "15:30" && o.end - o.start == Duration::minutes(30)));
    assert_eq!(engine.store().events_by_uid(&account, "standup-1").unwrap().len(), 1);
}
