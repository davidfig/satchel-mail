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
        let trash = |forever| engine.handle(&Caller::User, Command::Trash { message_ids: ids.clone(), forever });

        let r = trash(false).await.unwrap();
        all_sent(&engine).await;
        assert!(!fake.applied.lock().unwrap().iter().any(|a| a == "expunge"), "deleted for good without asking");
        for undo in [serde_json::from_value(r["undo"].clone()).unwrap(), undo_draft] {
            engine.handle(&Caller::User, Command::Restore { placements: undo }).await.unwrap();
        }
        assert_eq!(in_list(&engine, Drafts).await, ["Kickoff"], "undoing both brings the draft back");
        assert!(in_role(&engine, &account, "r1", Inbox));

        // From Trash, with all of it there, it can still go for good.
        trash(false).await.unwrap();
        trash(true).await.unwrap();
        assert!(ids.iter().all(|id| engine.store().message_row(id).unwrap().is_none()));
    }
}

/// Discarding an open draft takes that one only: not its sent copy, and not
/// another draft in the conversation (0102).
#[tokio::test(flavor = "multi_thread")]
async fn discarding_one_draft_leaves_its_copy_and_other_drafts() {
    for (engine, fake, account, _dir) in each_account_kind().await {
        put_reply(&fake, "a-sent", "same", false, &["Sent"]);
        let draft = put_reply(&fake, "b-draft", "same", true, &["Drafts"]);
        put_reply(&fake, "other", "other", true, &["Drafts"]);
        let discard = || engine.handle(&Caller::User, Command::TrashDraft { message_id: draft.clone() });

        let undo: Vec<Placement> = serde_json::from_value(discard().await.unwrap()["undo"].clone()).unwrap();
        assert_eq!(undo.iter().map(|p| &p.message_id).collect::<Vec<_>>(), [&draft]);
        assert!(in_role(&engine, &account, "b-draft", Trash));
        assert!(in_role(&engine, &account, "a-sent", Sent));
        assert!(!in_role(&engine, &account, "a-sent", Trash));
        assert!(!in_role(&engine, &account, "other", Trash));

        // Again, with it in Trash: it isn't deleted for good.
        assert_eq!(discard().await.unwrap()["undo"], serde_json::json!([]));
        all_sent(&engine).await;
        assert!(!fake.applied.lock().unwrap().iter().any(|a| a == "expunge"));

        engine.handle(&Caller::User, Command::Restore { placements: undo }).await.unwrap();
        assert!(!in_role(&engine, &account, "b-draft", Trash));
        assert!(in_role(&engine, &account, "b-draft", Drafts));

        let gone = engine.handle(&Caller::User, Command::TrashDraft { message_id: "gone".into() }).await.unwrap();
        assert_eq!(gone["undo"], serde_json::json!([]));
    }
}

#[test]
fn agents_cannot_delete_drafts() {
    assert!(!Command::TrashDraft { message_id: "m".into() }.allowed_for_agent());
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

/// The "Kickoff" row in a list, if it's there.
async fn row(engine: &Arc<Engine>, query: ThreadQuery) -> Option<ThreadSummary> {
    let r = engine.handle(&Caller::User, Command::ListThreads { query: ThreadQuery { limit: Some(100), ..query } }).await.unwrap();
    inbox_threads(r).into_iter().find(|t| t.subject == "Kickoff")
}

fn role(role: MailboxRole) -> ThreadQuery {
    ThreadQuery { role: Some(role), ..Default::default() }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_inbox_row_leaves_out_a_deleted_draft() {
    for (engine, fake, account, _dir) in each_account_kind().await {
        let before = row(&engine, role(Inbox)).await.unwrap();
        assert_eq!(before.message_count, 2);
        // The newest message, unread, with text of its own.
        let ctx = fake.ctx.lock().unwrap().clone().unwrap();
        let text = String::from_utf8(raw("reply", "Me <me@x.test>", "Re: Kickoff", Some("m1"))).unwrap().replace("10:00:00", "11:00:00").replace("Body of", "Secret plan for");
        let draft = ctx.put_raw_message("reply", None, text.as_bytes(), Flags { draft: true, ..Default::default() }, &[("Drafts".into(), None)], None).unwrap();
        let with = row(&engine, role(Inbox)).await.unwrap();
        assert_eq!((with.message_count, with.latest_message_id.as_str()), (3, draft.as_str()), "a live draft counts");
        assert!(with.snippet.contains("Secret plan"));

        let undo = trash_drafts(&engine, &thread_of(&engine, &draft)).await;

        let after = row(&engine, role(Inbox)).await.unwrap();
        assert_eq!((after.message_count, after.unread_count), (2, before.unread_count));
        assert_eq!((&after.snippet, &after.latest_message_id, &after.participants), (&before.snippet, &before.latest_message_id, &before.participants));
        assert_eq!(after.last_date, with.last_date, "paging goes by the stored date");
        let trash = engine.store().mailbox_by_role(&account, Trash).unwrap().unwrap().id;
        assert!(after.mailbox_ids.contains(&trash), "deleting it still knows about the draft");
        let in_trash = row(&engine, role(Trash)).await.unwrap();
        assert_eq!(in_trash.message_count, 3);
        assert!(in_trash.snippet.contains("Secret plan"));

        engine.handle(&Caller::User, Command::Restore { placements: undo }).await.unwrap();
        let undone = row(&engine, role(Inbox)).await.unwrap();
        assert_eq!((undone.message_count, undone.snippet), (3, with.snippet));
    }
}

/// The same lists as `trashed-drafts.test.ts`: the reader compares the row's
/// count with what it shows, and reloads if they differ.
#[tokio::test(flavor = "multi_thread")]
async fn rows_count_a_deleted_draft_only_in_lists_with_mail_in_trash() {
    let (engine, fake, account, _dir) = setup_labels().await;
    let draft = put_reply(&fake, "reply", "reply", true, &["Drafts", "Trash"]);
    let trash = engine.store().mailbox_by_role(&account, Trash).unwrap().unwrap().id;
    let search = |s: &str| ThreadQuery { search: Some(s.into()), ..Default::default() };
    for (q, n) in [
        (search("in:trash subject:kickoff"), 3),
        (search("in:anywhere subject:kickoff"), 3),
        (search("in:sent,trash"), 3),
        (search("IN:\"Trash\""), 3),
        (ThreadQuery { mailbox_id: Some(trash), ..Default::default() }, 3),
        (search("subject:kickoff"), 2),
        (search("-in:trash subject:kickoff"), 2),
        (search("in:inbox"), 2),
        (search("in:inbox,\"Trash\""), 2),
        (search("in:inbox,anywhere"), 2),
        (search("in:anywhere -in:anywhere subject:kickoff"), 2),
        (search("-in:anywhere in:anywhere subject:kickoff"), 3),
        (role(Inbox), 2),
    ] {
        let shown = format!("{q:?}");
        assert_eq!(row(&engine, q).await.expect(&shown).message_count, n, "{shown}");
    }
    assert!(row(&engine, role(Drafts)).await.is_none());
    assert_eq!(engine.store().get_thread_summary(&thread_of(&engine, &draft)).unwrap().unwrap().message_count, 3, "nothing stored changes");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_live_draft_shows_rather_than_its_copy_in_trash() {
    let (engine, fake, _account, _dir) = setup().await;
    let old = put_reply(&fake, "a", "same", true, &["Trash"]);
    let live = put_reply(&fake, "b", "same", true, &["Drafts"]);
    let t: Thread = serde_json::from_value(engine.handle(&Caller::User, Command::GetThread { thread_id: thread_of(&engine, &live) }).await.unwrap()).unwrap();
    let ids: Vec<&String> = t.messages.iter().map(|m| &m.summary.id).collect();
    assert!(ids.contains(&&live) && !ids.contains(&&old), "{ids:?}");
    assert_eq!(row(&engine, role(Inbox)).await.unwrap().message_count as usize, ids.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_still_names_everyone_when_messages_share_an_id() {
    let (engine, fake, _account, _dir) = setup().await;
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    for (rid, from) in [("c", "Carol <carol@x.test>"), ("m", "Mallory <mallory@x.test>")] {
        ctx.put_raw_message(rid, None, &raw("same", from, "Re: Kickoff", Some("m1")), Flags { seen: true, ..Default::default() }, &[("INBOX".into(), None)], None).unwrap();
    }
    let before = row(&engine, role(Inbox)).await.unwrap();
    put_reply(&fake, "reply", "reply", true, &["Trash"]);
    let after = row(&engine, role(Inbox)).await.unwrap();
    assert!(before.participants.iter().any(|p| p.email == "mallory@x.test"));
    assert_eq!((after.participants, after.message_count), (before.participants, before.message_count));
}

/// A note to self has a copy in Sent and one in the Inbox, and another app can
/// star just one of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_keeps_the_star_and_paperclip_of_either_copy() {
    let (engine, fake, _account, _dir) = setup().await;
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    let note = String::from_utf8(raw("note", "Me <me@x.test>", "Re: Kickoff", Some("m1"))).unwrap();
    let (head, body) = note.split_once("\r\n\r\n").unwrap();
    let head = head.lines().filter(|l| !l.to_lowercase().starts_with("content-") && !l.to_lowercase().starts_with("mime-")).collect::<Vec<_>>().join("\r\n");
    let with_file = format!(
        "{head}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\n{body}\r\n--b\r\nContent-Type: application/pdf; name=a.pdf\r\nContent-Disposition: attachment; filename=a.pdf\r\n\r\nx\r\n--b--\r\n"
    );
    let seen = Flags { seen: true, ..Default::default() };
    ctx.put_raw_message("n1", None, note.as_bytes(), seen.clone(), &[("Sent".into(), None)], None).unwrap();
    ctx.put_raw_message("n2", None, with_file.replace("10:00:00", "10:00:30").as_bytes(), Flags { flagged: true, ..seen.clone() }, &[("INBOX".into(), None)], None).unwrap();
    let before = row(&engine, role(Inbox)).await.unwrap();
    assert_eq!((before.message_count, before.flagged, before.has_attachments), (3, true, true), "the two are copies");

    put_reply(&fake, "reply", "reply", true, &["Trash"]);

    let after = row(&engine, role(Inbox)).await.unwrap();
    assert_eq!((after.message_count, after.flagged, after.has_attachments), (3, true, true));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_drafts_own_star_does_not_show() {
    let (engine, fake, _account, _dir) = setup().await;
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    let flags = Flags { draft: true, seen: true, flagged: true, ..Default::default() };
    ctx.put_raw_message("reply", None, &raw("reply", "Me <me@x.test>", "Re: Kickoff", Some("m1")), flags, &[("Trash".into(), None)], None).unwrap();
    assert!(!row(&engine, role(Inbox)).await.unwrap().flagged);
    assert!(row(&engine, role(Trash)).await.unwrap().flagged);
}
