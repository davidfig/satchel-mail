//! Agents proposing a change to, or the cancelling of, one occurrence of a
//! repeating event (or it and those after it), through the same paths as
//! the user (0087). They still only propose.

mod support;

use chrono::{DateTime, Duration, TimeZone, Utc};
use support::mail::*;

/// The series' first occurrence: tomorrow at 15:00 UTC, so the AI folder's
/// agenda (now to 60 days ahead) shows it.
fn first() -> DateTime<Utc> {
    let d = (Utc::now() + Duration::days(1)).date_naive();
    Utc.from_utc_datetime(&d.and_hms_opt(15, 0, 0).unwrap())
}

fn week(n: i64) -> DateTime<Utc> {
    first() + Duration::weeks(n)
}

/// Weekly at 15:00 UTC from tomorrow, six times.
fn series() -> String {
    let at = |t: DateTime<Utc>| t.format("%Y%m%dT%H%M%SZ").to_string();
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:standup-1\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:{}\r\nDTEND:{}\r\nRRULE:FREQ=WEEKLY;COUNT=6\r\nSUMMARY:Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        at(first()),
        at(first() + Duration::minutes(30))
    )
}

async fn list(engine: &Arc<Engine>) -> Vec<Occurrence> {
    let from = first() - Duration::days(1);
    let v = engine.handle(&Caller::User, Command::ListEvents { from, to: from + Duration::days(60), calendar_ids: None }).await.unwrap();
    serde_json::from_value(v).unwrap()
}

async fn synced(engine: &Arc<Engine>, fake: &Fake, account: &str) -> Vec<Occurrence> {
    fake.events.lock().unwrap().push(("standup".into(), series()));
    engine.handle(&Caller::User, Command::SyncNow { account_id: None }).await.unwrap();
    wait_for(|| !engine.store().events_by_uid(account, "standup-1").unwrap().is_empty()).await;
    list(engine).await
}

fn starts(occ: &[Occurrence]) -> Vec<(DateTime<Utc>, String)> {
    occ.iter().map(|o| (o.start, o.event.title.clone())).collect()
}

async fn propose(engine: &Arc<Engine>, a: &Caller, action: ProposalAction) -> Result<Proposal, ApiError> {
    engine.handle(a, Command::CreateProposal { action, rationale: "r".into(), source_thread_ids: vec![] }).await.map(|v| serde_json::from_value(v).unwrap())
}

async fn approve(engine: &Arc<Engine>, id: &str) {
    engine.handle(&Caller::User, Command::ApproveProposal { proposal_id: id.into(), edited: None }).await.unwrap();
}

fn one(rid: DateTime<Utc>, scope: RecurrenceScope) -> Option<OccurrenceEdit> {
    Some(OccurrenceEdit { recurrence_id: rid, scope })
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_propose_changing_one_occurrence() {
    let (engine, fake, account, _dir) = setup().await;
    let occ = synced(&engine, &fake, &account).await;
    let a = agent(&engine, AgentPolicy::default()).await;
    let id = occ[1].event.id.clone().unwrap();

    // The agent reads the occurrence at its own time, with the series' rule.
    let v = engine.handle(&a, Command::GetEvent { event_id: id.clone(), recurrence_id: Some(week(1)) }).await.unwrap();
    let mut e: Event = serde_json::from_value(v).unwrap();
    assert_eq!((e.start, e.end), (week(1), week(1) + Duration::minutes(30)));
    assert!(e.rrule.is_some());

    (e.title, e.start, e.end) = ("Standup (moved)".into(), week(1) + Duration::hours(2), week(1) + Duration::hours(3));
    let p = propose(&engine, &a, ProposalAction::UpdateEvent { event: e, occurrence: one(week(1), RecurrenceScope::This) }).await.unwrap();
    assert_eq!(p.status, ProposalStatus::Pending, "agents only propose");
    assert!(p.summary.contains("only the occurrence on"), "{}", p.summary);
    assert_eq!(starts(&list(&engine).await), starts(&occ), "nothing changes before approval");

    approve(&engine, &p.id).await;
    let after = list(&engine).await;
    assert_eq!(after.len(), 6);
    assert_eq!((after[1].start, after[1].event.title.as_str()), (week(1) + Duration::hours(2), "Standup (moved)"));
    assert!(after.iter().enumerate().filter(|(i, _)| *i != 1).all(|(_, o)| o.event.title == "Standup"));
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_propose_cancelling_one_occurrence_or_the_rest() {
    let (engine, fake, account, _dir) = setup_imap().await;
    let occ = synced(&engine, &fake, &account).await;
    let a = agent(&engine, AgentPolicy::default()).await;
    let id = occ[0].event.id.clone().unwrap();

    let p = propose(&engine, &a, ProposalAction::CancelEvent { event_id: id.clone(), occurrence: one(week(2), RecurrenceScope::This) }).await.unwrap();
    assert!(p.summary.starts_with("Cancel event: Standup, only the occurrence on"), "{}", p.summary);
    assert!(p.warnings.iter().any(|w| w == "Deletes only this occurrence"), "{:?}", p.warnings);
    approve(&engine, &p.id).await;
    let after = list(&engine).await;
    assert_eq!(after.iter().map(|o| o.start).collect::<Vec<_>>(), [week(0), week(1), week(3), week(4), week(5)]);

    let p = propose(&engine, &a, ProposalAction::CancelEvent { event_id: id, occurrence: one(week(4), RecurrenceScope::Following) }).await.unwrap();
    assert!(p.warnings.iter().any(|w| w.starts_with("Ends the series before")), "{:?}", p.warnings);
    approve(&engine, &p.id).await;
    let after = list(&engine).await;
    assert_eq!(after.iter().map(|o| o.start).collect::<Vec<_>>(), [week(0), week(1), week(3)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_occurrence_must_exist_and_be_in_scope() {
    let (engine, fake, account, _dir) = setup().await;
    let occ = synced(&engine, &fake, &account).await;
    let id = occ[0].event.id.clone().unwrap();
    let a = agent(&engine, AgentPolicy::default()).await;

    // A time the series doesn't have.
    let err = propose(&engine, &a, ProposalAction::CancelEvent { event_id: id.clone(), occurrence: one(week(1) + Duration::hours(1), RecurrenceScope::This) }).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");
    // One past the series' COUNT.
    let err = propose(&engine, &a, ProposalAction::CancelEvent { event_id: id.clone(), occurrence: one(week(6), RecurrenceScope::This) }).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");

    // An occurrence of an event the agent can't see is "not found".
    let blind = agent(&engine, AgentPolicy { allow_calendar: false, ..Default::default() }).await;
    let err = propose(&engine, &blind, ProposalAction::CancelEvent { event_id: id.clone(), occurrence: one(week(1), RecurrenceScope::This) }).await.unwrap_err();
    assert!(matches!(err.code, ErrorCode::Forbidden | ErrorCode::NotFound), "{err:?}");

    // Once deleted, it can't be proposed again.
    let p = propose(&engine, &a, ProposalAction::CancelEvent { event_id: id.clone(), occurrence: one(week(1), RecurrenceScope::This) }).await.unwrap();
    approve(&engine, &p.id).await;
    let err = propose(&engine, &a, ProposalAction::CancelEvent { event_id: id, occurrence: one(week(1), RecurrenceScope::This) }).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_following_change_splits_the_series_and_says_so() {
    let (engine, fake, account, _dir) = setup_imap().await;
    let occ = synced(&engine, &fake, &account).await;
    let a = agent(&engine, AgentPolicy::default()).await;
    let v = engine.handle(&a, Command::GetEvent { event_id: occ[3].event.id.clone().unwrap(), recurrence_id: Some(week(3)) }).await.unwrap();
    let mut e: Event = serde_json::from_value(v).unwrap();
    e.title = "Standup v2".into();
    let p = propose(&engine, &a, ProposalAction::UpdateEvent { event: e, occurrence: one(week(3), RecurrenceScope::Following) }).await.unwrap();
    assert!(p.warnings.iter().any(|w| w.starts_with("Splits the series")), "{:?}", p.warnings);
    assert!(p.summary.contains("and later ones"), "{}", p.summary);
    approve(&engine, &p.id).await;
    let after = list(&engine).await;
    let titles: Vec<&str> = after.iter().map(|o| o.event.title.as_str()).collect();
    assert_eq!(titles, ["Standup", "Standup", "Standup", "Standup v2", "Standup v2", "Standup v2"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn ai_folder_files_name_an_occurrence_from_the_agenda() {
    let (engine, fake, account, dir) = setup().await;
    let occ = synced(&engine, &fake, &account).await;
    let id = occ[0].event.id.clone().unwrap();

    // The agenda names each occurrence.
    engine.mirror_pass(true).unwrap();
    let agenda = std::fs::read_to_string(dir.path().join("mirror/calendar/AGENDA.md")).unwrap();
    let rid = week(2).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    assert!(agenda.contains(&format!("occurrence `{rid}`")), "{agenda}");

    // Fields left out keep the occurrence's own time, not the series' first.
    let text = format!("---\naction: update_event\nevent: {id}\noccurrence: {rid}\ntitle: Standup (demo)\nwhy: Demo week\n---\n");
    let done = drop_proposal(&engine, &dir, "one.md", &text).await;
    assert_eq!(field(&done, "status"), Some("pending"), "{done}");
    let p: Proposal = serde_json::from_value(engine.handle(&Caller::User, Command::GetProposal { proposal_id: field(&done, "proposal").unwrap().into() }).await.unwrap()).unwrap();
    let ProposalAction::UpdateEvent { event, occurrence } = &p.action else { panic!("expected update_event") };
    assert_eq!(*occurrence, one(week(2), RecurrenceScope::This));
    assert_eq!(event.start, week(2));
    approve(&engine, &p.id).await;
    let after = list(&engine).await;
    assert_eq!((after[2].start, after[2].event.title.as_str()), (week(2), "Standup (demo)"));
    assert_eq!(after[3].event.title, "Standup");

    // scope: following on a cancel.
    let rid4 = week(4).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let done = drop_proposal(&engine, &dir, "rest.md", &format!("---\naction: cancel_event\nevent: {id}\noccurrence: {rid4}\nscope: following\n---\n")).await;
    let p: Proposal = serde_json::from_value(engine.handle(&Caller::User, Command::GetProposal { proposal_id: field(&done, "proposal").unwrap().into() }).await.unwrap()).unwrap();
    assert!(matches!(&p.action, ProposalAction::CancelEvent { occurrence: Some(o), .. } if o.scope == RecurrenceScope::Following));

    // Mistakes come back as errors.
    let done = drop_proposal(&engine, &dir, "bad.md", &format!("---\naction: cancel_event\nevent: {id}\nscope: following\n---\n")).await;
    assert!(field(&done, "error").unwrap().contains("needs `occurrence:`"), "{done}");
    let done = drop_proposal(&engine, &dir, "bad2.md", &format!("---\naction: cancel_event\nevent: {id}\noccurrence: {rid}\nscope: sometimes\n---\n")).await;
    assert!(field(&done, "error").unwrap().contains("scope"), "{done}");
}

#[test]
fn proposals_saved_before_occurrences_still_parse() {
    let old = serde_json::json!({ "type": "cancel_event", "event_id": "e1" });
    let a: ProposalAction = serde_json::from_value(old).unwrap();
    assert!(matches!(a, ProposalAction::CancelEvent { occurrence: None, .. }));
    // And a whole-event proposal is written as before.
    let v = serde_json::to_value(ProposalAction::CancelEvent { event_id: "e1".into(), occurrence: None }).unwrap();
    assert_eq!(v, serde_json::json!({ "type": "cancel_event", "event_id": "e1" }));
}
