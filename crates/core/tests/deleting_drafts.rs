//! Delete in Drafts takes only the draft; the mail it answers stays put (0101).

mod support;

use satchel_api::MailboxRole::{Drafts, Inbox, Sent, Trash};
use support::mail::*;

/// Both kinds of account: Gmail's labels and IMAP's folders.
async fn each_account_kind() -> [(Arc<Engine>, Arc<Fake>, String, tempfile::TempDir); 2] {
    [setup_labels().await, setup().await]
}

/// Stores a reply to the "Kickoff" conversation, as a sync would.
fn put_reply(fake: &Fake, rid: &str, header: &str, draft: bool, mailboxes: &[&str]) -> String {
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    let mailboxes: Vec<_> = mailboxes.iter().map(|m| (m.to_string(), None)).collect();
    ctx.put_raw_message(rid, None, &raw(header, "Me <me@x.test>", "Re: Kickoff", Some("m1")), Flags { draft, seen: true, ..Default::default() }, &mailboxes, None).unwrap()
}

fn thread_of(engine: &Engine, id: &str) -> String {
    engine.store().message_row(id).unwrap().unwrap().summary.thread_id
}

async fn in_list(engine: &Arc<Engine>, role: MailboxRole) -> Vec<String> {
    let query = ThreadQuery { role: Some(role), limit: Some(100), ..Default::default() };
    let r = engine.handle(&Caller::User, Command::ListThreads { query }).await.unwrap();
    inbox_threads(r).into_iter().map(|t| t.subject).collect()
}

async fn trash_drafts(engine: &Arc<Engine>, thread: &str) -> Vec<Placement> {
    let r = engine.handle(&Caller::User, Command::TrashDrafts { thread_ids: vec![thread.into()] }).await.unwrap();
    serde_json::from_value(r["undo"].clone()).unwrap()
}

async fn all_sent(engine: &Arc<Engine>) {
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_draft_goes_and_undo_brings_it_back() {
    for ((engine, fake, account, _dir), op) in each_account_kind().await.into_iter().zip(["labels", "move"]) {
        let draft = put_reply(&fake, "reply", "reply", true, &["Drafts"]);
        let thread = thread_of(&engine, &draft);
        assert_eq!(thread, thread_of(&engine, &engine.store().message_id_by_remote(&account, "r1").unwrap().unwrap()), "one conversation");

        let undo = trash_drafts(&engine, &thread).await;

        assert!(in_list(&engine, Drafts).await.is_empty());
        assert!(in_role(&engine, &account, "reply", Trash));
        for received in ["r1", "r2"] {
            assert!(in_role(&engine, &account, received, Inbox), "{received} left the Inbox");
            assert!(!in_role(&engine, &account, received, Trash), "{received} went to Trash");
        }
        assert_eq!(undo.iter().map(|p| &p.message_id).collect::<Vec<_>>(), [&draft]);
        all_sent(&engine).await;
        assert_eq!(*fake.applied.lock().unwrap(), [op], "one change, to the draft");

        engine.handle(&Caller::User, Command::Restore { placements: undo }).await.unwrap();
        assert_eq!(in_list(&engine, Drafts).await, ["Kickoff"]);
        assert!(in_list(&engine, Trash).await.is_empty());
        all_sent(&engine).await;
    }
}

/// A draft left behind after it was sent has the sent message's Message-ID,
/// which makes them copies: elsewhere, deleting one deletes both.
#[tokio::test(flavor = "multi_thread")]
async fn the_sent_copy_of_a_draft_stays() {
    for (engine, fake, account, _dir) in each_account_kind().await {
        put_reply(&fake, "a-sent", "same", false, &["Sent"]);
        let draft = put_reply(&fake, "b-draft", "same", true, &["Drafts"]);

        let undo = trash_drafts(&engine, &thread_of(&engine, &draft)).await;

        assert!(in_role(&engine, &account, "b-draft", Trash));
        assert!(in_role(&engine, &account, "a-sent", Sent));
        assert!(!in_role(&engine, &account, "a-sent", Trash));
        assert_eq!(undo.len(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_already_in_trash_is_not_deleted_for_good() {
    let (engine, fake, account, _dir) = setup_labels().await;
    put_reply(&fake, "old", "old", true, &["Drafts", "Trash"]);
    let draft = put_reply(&fake, "new", "new", true, &["Drafts"]);
    let thread = thread_of(&engine, &draft);

    trash_drafts(&engine, &thread).await;
    // Again, as from a list that hasn't caught up: nothing is left to delete.
    assert!(trash_drafts(&engine, &thread).await.is_empty());

    all_sent(&engine).await;
    assert!(in_role(&engine, &account, "old", Trash));
    assert!(in_role(&engine, &account, "new", Trash));
    assert!(!fake.applied.lock().unwrap().iter().any(|a| a == "expunge"));
}

/// The conversation goes too, some time after its draft did.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_the_conversation_later_keeps_the_draft_until_all_is_in_trash() {
    for (engine, fake, account, _dir) in each_account_kind().await {
        let draft = put_reply(&fake, "reply", "reply", true, &["Drafts"]);
        let undo_draft = trash_drafts(&engine, &thread_of(&engine, &draft)).await;
        let ids: Vec<String> = ["r1", "r2", "reply"].iter().map(|r| engine.store().message_id_by_remote(&account, r).unwrap().unwrap()).collect();
        let trash = || engine.handle(&Caller::User, Command::Trash { message_ids: ids.clone() });

        let r = trash().await.unwrap();
        all_sent(&engine).await;
        assert!(!fake.applied.lock().unwrap().iter().any(|a| a == "expunge"), "deleted for good without asking");
        for undo in [serde_json::from_value(r["undo"].clone()).unwrap(), undo_draft] {
            engine.handle(&Caller::User, Command::Restore { placements: undo }).await.unwrap();
        }
        assert_eq!(in_list(&engine, Drafts).await, ["Kickoff"], "undoing both brings the draft back");
        assert!(in_role(&engine, &account, "r1", Inbox));

        // From Trash, with all of it there, it can still go for good.
        trash().await.unwrap();
        trash().await.unwrap();
        assert!(ids.iter().all(|id| engine.store().message_row(id).unwrap().is_none()));
    }
}

#[test]
fn agents_cannot_delete_drafts() {
    assert!(!Command::TrashDrafts { thread_ids: vec![] }.allowed_for_agent());
}

/// The reader shows one of the two. With the draft in Trash, and so not
/// shown, picking the draft would hide what was sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_shows_the_sent_message_not_its_leftover_draft() {
    let (engine, fake, _account, _dir) = setup().await;
    let draft = put_reply(&fake, "draft", "same", true, &["Drafts"]);
    let thread = thread_of(&engine, &draft);
    let shown = || async {
        let t = engine.handle(&Caller::User, Command::GetThread { thread_id: thread.clone() }).await.unwrap();
        serde_json::from_value::<Thread>(t).unwrap().messages.into_iter().map(|m| m.summary.id).collect::<Vec<_>>()
    };
    assert!(shown().await.contains(&draft), "a draft on its own shows");

    // Sent a minute later, so the draft comes first.
    let later = String::from_utf8(raw("same", "Me <me@x.test>", "Re: Kickoff", Some("m1"))).unwrap().replace("10:00:00", "10:01:00");
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    let sent = ctx.put_raw_message("sent", None, later.as_bytes(), Flags { seen: true, ..Default::default() }, &[("Sent".into(), None)], None).unwrap();

    for _ in 0..2 {
        let ids = shown().await;
        assert!(ids.contains(&sent) && !ids.contains(&draft), "{ids:?}");
        trash_drafts(&engine, &thread).await;
    }
}

/// A draft saved halfway isn't a copy of what was sent, whatever its
/// Message-ID says, so both show.
#[tokio::test(flavor = "multi_thread")]
async fn a_leftover_draft_with_other_text_does_not_hide_the_sent_message() {
    let (engine, fake, _account, _dir) = setup().await;
    let draft = put_reply(&fake, "draft", "same", true, &["Drafts"]);
    let thread = thread_of(&engine, &draft);
    let later = String::from_utf8(raw("same", "Me <me@x.test>", "Re: Kickoff", Some("m1"))).unwrap().replace("10:00:00", "10:01:00").replace("Body of", "Finished text of");
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    let sent = ctx.put_raw_message("sent", None, later.as_bytes(), Flags { seen: true, ..Default::default() }, &[("Sent".into(), None)], None).unwrap();

    let t: Thread = serde_json::from_value(engine.handle(&Caller::User, Command::GetThread { thread_id: thread.clone() }).await.unwrap()).unwrap();
    let ids: Vec<&String> = t.messages.iter().map(|m| &m.summary.id).collect();
    assert!(ids.contains(&&sent) && ids.contains(&&draft), "{ids:?}");
    // The reader reloads when these differ.
    assert_eq!(engine.store().get_thread_summary(&thread).unwrap().unwrap().message_count as usize, ids.len());
}
