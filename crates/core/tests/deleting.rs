//! A deleted message stays deleted: it leaves its folder at once, and neither
//! a refresh nor a sync that read the server beforehand brings it back.

mod support;

use std::sync::atomic::{AtomicBool, Ordering};

use satchel_api::MailboxRole::{Drafts, Inbox, Junk, Sent, Trash};
use support::mail::*;

fn query(role: MailboxRole) -> Command {
    Command::ListThreads { query: ThreadQuery { role: Some(role), limit: Some(100), ..Default::default() } }
}

async fn subjects(engine: &Arc<Engine>, cmd: Command) -> Vec<String> {
    inbox_threads(engine.handle(&Caller::User, cmd).await.unwrap()).into_iter().map(|t| t.subject).collect()
}

async fn in_list(engine: &Arc<Engine>, role: MailboxRole) -> Vec<String> {
    subjects(engine, query(role)).await
}

async fn deliver_and_sync(engine: &Arc<Engine>, fake: &Fake, account: &str, mail: &[(&str, &str, &str)]) -> Vec<String> {
    for (rid, subject, mailbox) in mail {
        deliver(fake, rid, raw(rid, "Spammer <x@evil.test>", subject, None), mailbox);
    }
    engine.handle(&Caller::User, Command::SyncNow { account_id: None }).await.unwrap();
    let last = mail.last().unwrap().0;
    wait_for(|| engine.store().message_id_by_remote(account, last).ok().flatten().is_some()).await;
    mail.iter().map(|(rid, ..)| engine.store().message_id_by_remote(account, rid).unwrap().unwrap()).collect()
}

/// Both kinds of account: Gmail's labels and IMAP's folders.
async fn each_account_kind() -> [(Arc<Engine>, Arc<Fake>, String, tempfile::TempDir); 2] {
    [setup_labels().await, setup().await]
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_from_spam_takes_it_out_of_spam() {
    for (engine, fake, account, _dir) in each_account_kind().await {
        let ids = deliver_and_sync(&engine, &fake, &account, &[("j1", "Win", "Junk"), ("j2", "Win again", "Junk")]).await;

        engine.handle(&Caller::User, Command::Trash { message_ids: vec![ids[0].clone()], forever: false }).await.unwrap();

        assert_eq!(in_list(&engine, Junk).await, vec!["Win again"], "the list re-read after a delete no longer has it");
        assert!(in_list(&engine, Trash).await.contains(&"Win".to_string()));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn gmail_is_told_to_take_a_deleted_message_out_of_spam() {
    let (engine, fake, account, _dir) = setup_labels().await;
    let ids = deliver_and_sync(&engine, &fake, &account, &[("j1", "Win", "Junk")]).await;

    engine.handle(&Caller::User, Command::Trash { message_ids: ids, forever: false }).await.unwrap();

    wait_for(|| !fake.labels.lock().unwrap().is_empty()).await;
    let (add, remove) = fake.labels.lock().unwrap()[0].clone();
    assert_eq!(add, vec!["Trash"]);
    assert!(remove.contains(&"Junk".to_string()), "still labelled Spam on the server: {remove:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn spam_and_delete_stays_gone_after_a_sync() {
    for (engine, fake, account, _dir) in each_account_kind().await {
        let ids = deliver_and_sync(&engine, &fake, &account, &[("j1", "Win", "Junk")]).await;

        // What the Spam button does on mail already in Spam.
        engine.handle(&Caller::User, Command::MarkSpam { message_ids: ids.clone() }).await.unwrap();
        engine.handle(&Caller::User, Command::Trash { message_ids: ids.clone(), forever: false }).await.unwrap();
        assert!(in_list(&engine, Junk).await.is_empty());

        // Sync runs the sender rules, which mustn't file it under Spam again.
        wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
        engine.handle(&Caller::User, Command::SyncNow { account_id: None }).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(in_list(&engine, Junk).await.is_empty());
        assert_eq!(in_list(&engine, Trash).await, vec!["Win"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn gmail_keeps_a_deleted_messages_labels_but_only_trash_lists_it() {
    let (engine, fake, account, _dir) = setup_labels().await;
    fake.folders.lock().unwrap().push(("receipts".into(), "Receipts".into(), "Receipts".into()));
    let ids = deliver_and_sync(&engine, &fake, &account, &[("l1", "Your receipt", "receipts"), ("s1", "I wrote this", "Sent")]).await;
    let receipts = engine.store().mailbox_by_remote(&account, "receipts").unwrap().unwrap().id;
    let in_receipts = Command::ListThreads { query: ThreadQuery { mailbox_id: Some(receipts.clone()), limit: Some(100), ..Default::default() } };
    assert_eq!(subjects(&engine, in_receipts.clone()).await, vec!["Your receipt"]);

    engine.handle(&Caller::User, Command::Trash { message_ids: ids, forever: false }).await.unwrap();

    assert!(subjects(&engine, in_receipts).await.is_empty());
    assert!(in_list(&engine, Sent).await.is_empty());
    assert_eq!(in_list(&engine, Trash).await.len(), 2);
    // The count sizes the list, so it has to agree.
    let count = engine.handle(&Caller::User, Command::CountThreads { query: ThreadQuery { mailbox_id: Some(receipts), ..Default::default() } }).await.unwrap();
    assert_eq!(count["total"], 0);
}

/// Runs `sync`, as a sync that read the server before the user acted would, on
/// another thread for as long as `act` takes.
async fn racing<S, A, F>(sync: S, act: A)
where
    S: Fn() + Send + 'static,
    A: FnOnce() -> F,
    F: std::future::Future<Output = ()>,
{
    let stop = Arc::new(AtomicBool::new(false));
    let running = stop.clone();
    let writer = std::thread::spawn(move || {
        while !running.load(Ordering::Relaxed) {
            sync();
        }
    });
    act().await;
    stop.store(true, Ordering::Relaxed);
    writer.join().unwrap();
}

/// `count` messages in Spam, with the op queue held so that what the user does
/// stays on its way to the server. Returns the messages' ids and the sync context.
async fn queued_up(count: usize) -> (Arc<Engine>, Arc<Fake>, String, tempfile::TempDir, Vec<String>, SyncCtx) {
    let (engine, fake, account, dir) = setup_labels().await;
    let rids: Vec<String> = (0..count).map(|i| format!("j{i}")).collect();
    let mail: Vec<(&str, &str, &str)> = rids.iter().map(|r| (r.as_str(), r.as_str(), "Junk")).collect();
    let ids = deliver_and_sync(&engine, &fake, &account, &mail).await;
    fake.hold_ops.store(true, Ordering::Relaxed);
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    (engine, fake, account, dir, ids, ctx)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sync_during_a_delete_cant_put_messages_back() {
    let (engine, fake, _account, _dir, ids, ctx) = queued_up(40).await;
    let rids: Vec<String> = (0..ids.len()).map(|i| format!("j{i}")).collect();

    racing(
        move || {
            for r in &rids {
                ctx.set_memberships_remote(r, &[("Junk".into(), None)]).unwrap();
            }
        },
        || async { engine.handle(&Caller::User, Command::Trash { message_ids: ids.clone(), forever: false }).await.unwrap(); },
    )
    .await;

    assert!(in_list(&engine, Junk).await.is_empty(), "a stale sync put deleted mail back in Spam");
    assert_eq!(in_list(&engine, Trash).await.len(), ids.len());
    fake.hold_ops.store(false, Ordering::Relaxed);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sync_during_a_read_cant_mark_messages_unread() {
    let (engine, fake, _account, _dir, ids, ctx) = queued_up(40).await;
    let rids: Vec<String> = (0..ids.len()).map(|i| format!("j{i}")).collect();

    racing(
        move || {
            for r in &rids {
                ctx.set_flags_remote(r, Flags::default()).unwrap();
            }
        },
        || async { engine.handle(&Caller::User, Command::SetFlags { message_ids: ids.clone(), seen: Some(true), flagged: None }).await.unwrap(); },
    )
    .await;

    for id in &ids {
        assert!(engine.store().message_ref(id).unwrap().unwrap().flags.seen, "a stale sync undid marking it read");
    }
    fake.hold_ops.store(false, Ordering::Relaxed);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sync_during_a_permanent_delete_cant_store_messages_again() {
    let (engine, fake, account, _dir) = setup_labels().await;
    let rids: Vec<String> = (0..40).map(|i| format!("t{i}")).collect();
    let mail: Vec<(&str, &str, &str)> = rids.iter().map(|r| (r.as_str(), r.as_str(), "Trash")).collect();
    let ids = deliver_and_sync(&engine, &fake, &account, &mail).await;
    fake.hold_ops.store(true, Ordering::Relaxed);
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();

    let stale = rids.clone();
    racing(
        move || {
            for r in &stale {
                ctx.put_raw_message(r, None, &raw(r, "Spammer <x@evil.test>", r, None), Flags::default(), &[("Trash".into(), None)], None).unwrap();
            }
        },
        || async { engine.handle(&Caller::User, Command::Trash { message_ids: ids.clone(), forever: true }).await.unwrap(); },
    )
    .await;

    for r in &rids {
        assert!(engine.store().message_id_by_remote(&account, r).unwrap().is_none(), "{r} was stored again while being deleted");
    }
    fake.hold_ops.store(false, Ordering::Relaxed);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_catching_up_leaves_a_deleted_message_deleted() {
    let (engine, fake, account, _dir, ids, ctx) = queued_up(1).await;

    engine.handle(&Caller::User, Command::Trash { message_ids: ids.clone(), forever: false }).await.unwrap();
    // Still on its way: the server says Spam, and the delete stands.
    ctx.set_memberships_remote("j0", &[("Junk".into(), None)]).unwrap();
    assert!(in_list(&engine, Junk).await.is_empty());

    // It arrives, and the server now says what the user did.
    fake.hold_ops.store(false, Ordering::Relaxed);
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    ctx.set_memberships_remote("j0", &[("Trash".into(), None)]).unwrap();
    assert!(in_list(&engine, Junk).await.is_empty());
    assert!(in_role(&engine, &account, "j0", Trash));
    assert!(!in_role(&engine, &account, "j0", Inbox));
}

#[tokio::test(flavor = "multi_thread")]
async fn discarding_a_server_draft_tells_the_ui_it_is_gone() {
    let (engine, fake, account, _dir) = setup().await;
    let [id] = deliver_and_sync(&engine, &fake, &account, &[("d1", "Half written", "INBOX")]).await.try_into().unwrap();
    let draft: Draft = serde_json::from_value(engine.handle(&Caller::User, Command::EditDraft { message_id: id.clone() }).await.unwrap()).unwrap();
    fake.slow_sync.store(true, Ordering::Relaxed);
    let mut events = engine.subscribe();
    engine.handle(&Caller::User, Command::DeleteDraft { draft_id: draft.id.unwrap() }).await.unwrap();
    wait_for(|| fake.applied.lock().unwrap().iter().any(|a| a == "delete_draft")).await;
    // At once, not when the rest of the sync pass ends: until then the list
    // and the Drafts count keep showing it, as if the delete hadn't worked.
    let changed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(CoreEvent::MessagesChanged { account_id }) = events.recv().await
                && account_id == account
            {
                break;
            }
        }
    });
    changed.await.expect("a messages_changed event");
    assert!(engine.store().message_row(&id).unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn undoing_a_delete_or_archive_puts_mail_back() {
    for (engine, fake, account, _dir) in each_account_kind().await {
        let ids = deliver_and_sync(&engine, &fake, &account, &[("i1", "Lunch", "INBOX"), ("i2", "Dinner", "INBOX")]).await;
        let has = |list: Vec<String>, s: &str| list.contains(&s.to_string());

        let r = engine.handle(&Caller::User, Command::Trash { message_ids: vec![ids[0].clone()], forever: false }).await.unwrap();
        assert!(!has(in_list(&engine, Inbox).await, "Lunch"));
        let undo: Vec<Placement> = serde_json::from_value(r["undo"].clone()).unwrap();
        engine.handle(&Caller::User, Command::Restore { placements: undo }).await.unwrap();
        assert!(has(in_list(&engine, Inbox).await, "Lunch"), "back in the Inbox after undo");
        assert!(in_list(&engine, Trash).await.is_empty(), "and out of Trash");

        let r = engine.handle(&Caller::User, Command::Archive { message_ids: vec![ids[1].clone()] }).await.unwrap();
        assert!(!has(in_list(&engine, Inbox).await, "Dinner"));
        let undo: Vec<Placement> = serde_json::from_value(r["undo"].clone()).unwrap();
        engine.handle(&Caller::User, Command::Restore { placements: undo }).await.unwrap();
        assert!(has(in_list(&engine, Inbox).await, "Dinner"), "archive undone too");

        // The server ends up agreeing once the queued moves run.
        wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    }
}

async fn undo(engine: &Arc<Engine>, placements: Vec<Placement>) {
    engine.handle(&Caller::User, Command::Restore { placements }).await.unwrap();
}

/// What an Outlook sync does when a folder's changes say a message left it.
fn server_says_it_left(fake: &Fake, engine: &Engine, account: &str, id: &str, role: MailboxRole) {
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    let mb = engine.store().mailbox_by_role(account, role).unwrap().unwrap();
    ctx.store.remove_from_mailbox(id, &mb.id).unwrap();
}

/// Delete, undo, delete, undo: a sync between the last two reports the second
/// delete while its undo waits. That must not take the message off the list.
#[tokio::test(flavor = "multi_thread")]
async fn undoing_a_second_delete_survives_a_sync_that_saw_the_delete() {
    let (engine, fake, account, _dir) = setup_imap().await;
    fake.rekey_moves.store(true, Ordering::Relaxed);
    let id = deliver_and_sync(&engine, &fake, &account, &[("i1", "Alarm bill", "INBOX")]).await.remove(0);
    undo(&engine, trash(&engine, &id).await).await;
    let placements = trash(&engine, &id).await;
    wait_for(|| fake.moves.lock().unwrap().len() == 3).await;
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    fake.hold_ops.store(true, Ordering::Relaxed);
    undo(&engine, placements).await;
    server_says_it_left(&fake, &engine, &account, &id, Inbox);
    assert_eq!(in_list(&engine, Inbox).await.iter().filter(|s| *s == "Alarm bill").count(), 1, "still back in the Inbox");
    fake.hold_ops.store(false, Ordering::Relaxed);
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    assert!(in_list(&engine, Inbox).await.contains(&"Alarm bill".to_string()));
    assert_eq!(fake.moves.lock().unwrap().last().unwrap(), "INBOX");
}

/// The same a step earlier: the sync reports the first undo while the second
/// delete waits. Undo must still find the message, or it stays in the
/// server's Trash, which empties itself.
#[tokio::test(flavor = "multi_thread")]
async fn undo_still_reaches_the_server_after_a_sync_saw_the_last_undo() {
    let (engine, fake, account, _dir) = setup_imap().await;
    fake.rekey_moves.store(true, Ordering::Relaxed);
    let id = deliver_and_sync(&engine, &fake, &account, &[("i1", "Alarm bill", "INBOX")]).await.remove(0);
    undo(&engine, trash(&engine, &id).await).await;
    wait_for(|| fake.moves.lock().unwrap().len() == 2).await;
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    fake.hold_ops.store(true, Ordering::Relaxed);
    let placements = trash(&engine, &id).await;
    server_says_it_left(&fake, &engine, &account, &id, Trash);
    undo(&engine, placements).await;
    fake.hold_ops.store(false, Ordering::Relaxed);
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    assert_eq!(fake.moves.lock().unwrap().last().unwrap(), "INBOX", "the server has it in the Inbox, not Trash");
    assert!(in_list(&engine, Inbox).await.contains(&"Alarm bill".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_says_so_when_the_message_is_gone() {
    let (engine, fake, account, _dir) = setup_imap().await;
    let id = deliver_and_sync(&engine, &fake, &account, &[("i1", "Alarm bill", "INBOX")]).await.remove(0);
    let other = engine.store().message_id_by_remote(&account, "r3").unwrap().unwrap();
    let mut placements = trash(&engine, &id).await;
    placements.extend(trash(&engine, &other).await);
    engine.store().delete_message(&id).unwrap();
    assert!(engine.handle(&Caller::User, Command::Restore { placements }).await.is_err(), "not \"Moved back\"");
    assert!(in_list(&engine, Inbox).await.contains(&"Invoice".to_string()), "the one it still has goes back");
}

/// A reply came to a conversation already in Trash. Deleting both moves the
/// reply; the older message stays in Trash, and only a delete with everything
/// in Trash is for good.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_conversation_again_keeps_what_is_already_in_trash() {
    for (engine, fake, account, _dir) in each_account_kind().await {
        let ids = deliver_and_sync(&engine, &fake, &account, &[("i1", "Alarm bill", "INBOX")]).await;
        trash_all(&engine, &ids).await;
        deliver(&fake, "i2", raw("i2", "Spammer <x@evil.test>", "Re: Alarm bill", Some("i1")), "INBOX");
        engine.handle(&Caller::User, Command::SyncNow { account_id: None }).await.unwrap();
        wait_for(|| engine.store().message_id_by_remote(&account, "i2").unwrap().is_some()).await;
        let ids = [ids[0].clone(), engine.store().message_id_by_remote(&account, "i2").unwrap().unwrap()];
        assert_eq!(engine.store().thread_of(&ids[0]).unwrap(), engine.store().thread_of(&ids[1]).unwrap(), "one conversation");

        let r = engine.handle(&Caller::User, Command::Trash { message_ids: ids.to_vec(), forever: false }).await.unwrap();
        wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
        assert!(!fake.applied.lock().unwrap().iter().any(|a| a == "expunge"), "deleted for good on the server");
        assert!(in_role(&engine, &account, "i1", Trash) && in_role(&engine, &account, "i2", Trash));

        let placements: Vec<Placement> = serde_json::from_value(r["undo"].clone()).unwrap();
        assert_eq!(placements.iter().map(|p| &p.message_id).collect::<Vec<_>>(), [&ids[1]], "only the reply moved");
        undo(&engine, placements).await;
        assert!(in_role(&engine, &account, "i2", Inbox), "the reply is back");
        assert!(in_role(&engine, &account, "i1", Trash), "the older message stays where it was");

        // With all of it in Trash it can go for good, once the user says so.
        trash_all(&engine, &ids).await;
        let r = engine.handle(&Caller::User, Command::Trash { message_ids: ids.to_vec(), forever: false }).await.unwrap();
        assert_eq!((&r["undo"], &r["deleted"], &r["deletable"]), (&json!([]), &json!(0), &json!(2)));
        assert!(ids.iter().all(|id| engine.store().message_row(id).unwrap().is_some()), "deleted for good without asking");
        let r = erase_all(&engine, &ids).await;
        assert!(ids.iter().all(|id| engine.store().message_row(id).unwrap().is_none()));
        assert_eq!((&r["undo"], &r["deleted"]), (&json!([]), &json!(2)), "nothing to undo");
    }
}

/// "Yes, forever" was about mail in Trash. What isn't only moves there, such as
/// Gmail mail in Trash and the Inbox at once, and the rest stays.
#[tokio::test(flavor = "multi_thread")]
async fn forever_still_erases_nothing_while_some_is_outside_trash() {
    let (engine, fake, account, _dir) = setup_labels().await;
    let ids = deliver_and_sync(&engine, &fake, &account, &[("i1", "Old news", "Trash"), ("i2", "Alarm bill", "INBOX")]).await;
    let (inbox, trash) = (Inbox, Trash);
    let mb = |role| engine.store().mailbox_by_role(&account, role).unwrap().unwrap().id;
    engine.store().set_memberships(&ids[1], &[(mb(inbox), None), (mb(trash), None)]).unwrap();
    let r = erase_all(&engine, &ids).await;
    assert_eq!((&r["deleted"], r["undo"].as_array().unwrap().len()), (&json!(0), 1));
    assert!(in_role(&engine, &account, "i1", Trash) && in_role(&engine, &account, "i2", Trash) && !in_role(&engine, &account, "i2", Inbox));
}

/// The same with several conversations selected: one in Trash stays there when
/// another isn't.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_several_conversations_keeps_the_one_already_in_trash() {
    for (engine, fake, account, _dir) in each_account_kind().await {
        let ids = deliver_and_sync(&engine, &fake, &account, &[("i1", "Old news", "Trash"), ("i2", "Alarm bill", "INBOX")]).await;
        trash_all(&engine, &ids).await;
        wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
        assert!(in_role(&engine, &account, "i1", Trash) && in_role(&engine, &account, "i2", Trash));
        assert!(!fake.applied.lock().unwrap().iter().any(|a| a == "expunge"));
    }
}

/// The row can go while the server is being asked. The move was made, so it's
/// done: retrying would hold back every change queued after it.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_whose_message_went_meanwhile_is_not_retried() {
    let (engine, fake, account, _dir) = setup_imap().await;
    fake.rekey_moves.store(true, Ordering::Relaxed);
    let id = deliver_and_sync(&engine, &fake, &account, &[("i1", "Alarm bill", "INBOX")]).await.remove(0);
    fake.hold_ops.store(true, Ordering::Relaxed);
    trash(&engine, &id).await;
    engine.store().delete_message(&id).unwrap();
    fake.hold_ops.store(false, Ordering::Relaxed);
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    assert_eq!(fake.moves.lock().unwrap().len(), 1);
}

/// A waiting flag change says nothing about where the message is.
#[tokio::test(flavor = "multi_thread")]
async fn mail_moved_elsewhere_leaves_the_list_while_a_flag_change_waits() {
    let (engine, fake, account, _dir) = setup_imap().await;
    let id = deliver_and_sync(&engine, &fake, &account, &[("i1", "Alarm bill", "INBOX")]).await.remove(0);
    fake.hold_ops.store(true, Ordering::Relaxed);
    engine.handle(&Caller::User, Command::SetFlags { message_ids: vec![id.clone()], seen: None, flagged: Some(true) }).await.unwrap();
    server_says_it_left(&fake, &engine, &account, &id, Inbox);
    assert!(!in_list(&engine, Inbox).await.contains(&"Alarm bill".to_string()));
    fake.hold_ops.store(false, Ordering::Relaxed);
}

/// One move finishing must not show the message where that move put it while
/// a newer one waits. Here the first delete finishes before the undo: the
/// second delete must be a move to Trash, not a delete for good.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_delete_while_the_undo_waits_is_not_for_good() {
    let (engine, fake, account, _dir) = setup_imap().await;
    fake.rekey_moves.store(true, Ordering::Relaxed);
    let id = deliver_and_sync(&engine, &fake, &account, &[("i1", "Alarm bill", "INBOX")]).await.remove(0);
    fake.hold_ops.store(true, Ordering::Relaxed);
    undo(&engine, trash(&engine, &id).await).await;
    fake.let_through.store(1, Ordering::Relaxed);
    wait_for(|| engine.store().list_outbox().unwrap().len() == 1).await;
    let placements = trash(&engine, &id).await;
    undo(&engine, placements).await;
    fake.hold_ops.store(false, Ordering::Relaxed);
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    assert!(!fake.applied.lock().unwrap().contains(&"expunge".to_string()), "deleted for good");
    assert_eq!(*fake.moves.lock().unwrap(), ["Trash", "INBOX", "Trash", "INBOX"]);
    assert!(in_list(&engine, Inbox).await.contains(&"Alarm bill".to_string()));
}

/// Here the first undo finishes while the second delete waits: the second
/// undo must still see the message as in Trash, and move it.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_undo_counts_when_the_first_has_only_just_finished() {
    let (engine, fake, account, _dir) = setup_imap().await;
    fake.rekey_moves.store(true, Ordering::Relaxed);
    let id = deliver_and_sync(&engine, &fake, &account, &[("i1", "Alarm bill", "INBOX")]).await.remove(0);
    let placements = trash(&engine, &id).await;
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    fake.hold_ops.store(true, Ordering::Relaxed);
    undo(&engine, placements).await;
    let placements = trash(&engine, &id).await;
    fake.let_through.store(1, Ordering::Relaxed);
    wait_for(|| engine.store().list_outbox().unwrap().len() == 1).await;
    undo(&engine, placements).await;
    fake.hold_ops.store(false, Ordering::Relaxed);
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    assert_eq!(*fake.moves.lock().unwrap(), ["Trash", "INBOX", "Trash", "INBOX"]);
    assert!(in_list(&engine, Inbox).await.contains(&"Alarm bill".to_string()));
}

/// A Gmail account with one draft in Drafts. Gmail never takes the Drafts
/// label off a draft, even in Trash.
async fn gmail_draft() -> (Arc<Engine>, Arc<Fake>, String, tempfile::TempDir, String) {
    let (engine, fake, account, dir) = setup_labels().await;
    fake.all_mail.store(true, Ordering::Relaxed);
    engine.handle(&Caller::User, Command::SyncNow { account_id: None }).await.unwrap();
    wait_for(|| engine.store().mailbox_by_remote(&account, "ALL").unwrap().is_some()).await;
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    put_draft(&ctx, &["Drafts", "ALL"]);
    let id = engine.store().message_id_by_remote(&account, "d1").unwrap().unwrap();
    engine.store().recount_mailboxes(&account).unwrap();
    (engine, fake, account, dir, id)
}

/// What a sync writes for the draft when the server has it under `labels`.
fn put_draft(ctx: &SyncCtx, labels: &[&str]) {
    let labels: Vec<_> = labels.iter().map(|l| (l.to_string(), None)).collect();
    ctx.put_raw_message("d1", None, &raw("d1", "Me <me@x.test>", "Half written", None), Flags { draft: true, seen: true, ..Default::default() }, &labels, None).unwrap();
    ctx.set_memberships_remote("d1", &labels).unwrap();
}

fn drafts_mailbox(engine: &Engine, account: &str) -> Mailbox {
    engine.store().mailbox_by_role(account, Drafts).unwrap().unwrap()
}

async fn trash(engine: &Arc<Engine>, id: &str) -> Vec<Placement> {
    let r = engine.handle(&Caller::User, Command::Trash { message_ids: vec![id.into()], forever: false }).await.unwrap();
    serde_json::from_value(r["undo"].clone()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gmail_draft_deleted_from_the_list_leaves_drafts_for_good() {
    let (engine, fake, account, _dir, id) = gmail_draft().await;
    let drafts = drafts_mailbox(&engine, &account);
    let one_account = Command::ListThreads { query: ThreadQuery { mailbox_id: Some(drafts.id.clone()), limit: Some(100), ..Default::default() } };
    assert_eq!(in_list(&engine, Drafts).await, ["Half written"]);
    assert_eq!(drafts.total, 1);

    let undo = trash(&engine, &id).await;
    assert!(in_list(&engine, Drafts).await.is_empty(), "still in the combined Drafts");
    assert!(subjects(&engine, one_account.clone()).await.is_empty(), "still in the account's own Drafts");
    assert_eq!(drafts_mailbox(&engine, &account).total, 0, "the Drafts badge still counts it");
    assert_eq!(in_list(&engine, Trash).await, ["Half written"]);

    // The delete reaches Gmail, which then reports both labels.
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    put_draft(&fake.ctx.lock().unwrap().clone().unwrap(), &["Drafts", "Trash"]);
    assert!(in_list(&engine, Drafts).await.is_empty(), "a sync brought it back");

    engine.handle(&Caller::User, Command::Restore { placements: undo }).await.unwrap();
    assert_eq!(in_list(&engine, Drafts).await, ["Half written"], "undo puts it back");
    assert_eq!(drafts_mailbox(&engine, &account).total, 1);
    assert!(in_list(&engine, Trash).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_draft_in_a_conversation_leaves_drafts() {
    let (engine, fake, account, _dir) = setup_labels().await;
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    // Enough mail that a small folder's list is read from the folder's side.
    for i in 0..30 {
        ctx.put_raw_message(&format!("n{i}"), None, &raw(&format!("n{i}"), "News <n@x.test>", &format!("News {i}"), None), Flags::default(), &[("INBOX".into(), None)], None).unwrap();
    }
    let reply = raw("reply", "Me <me@x.test>", "Re: Kickoff", Some("m1"));
    let id = ctx.put_raw_message("reply", None, &reply, Flags { draft: true, seen: true, ..Default::default() }, &[("Drafts".into(), None)], None).unwrap();
    engine.store().recount_mailboxes(&account).unwrap();
    assert_eq!(in_list(&engine, Drafts).await, ["Kickoff"]);

    trash(&engine, &id).await;

    assert!(in_list(&engine, Drafts).await.is_empty());
    assert!(in_list(&engine, Inbox).await.contains(&"Kickoff".to_string()), "the conversation stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gmail_draft_in_trash_can_be_deleted_forever() {
    for empty in [false, true] {
        let (engine, fake, account, _dir, id) = gmail_draft().await;
        trash(&engine, &id).await;
        if empty {
            let r = engine.handle(&Caller::User, Command::EmptyMailbox { mailbox_id: None, role: Some(Trash) }).await.unwrap();
            assert_eq!(r["deleted"], 1);
        } else {
            erase_all(&engine, std::slice::from_ref(&id)).await;
        }
        assert!(engine.store().message_id_by_remote(&account, "d1").unwrap().is_none(), "empty: {empty}");
        assert!(in_list(&engine, Drafts).await.is_empty());
        wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
        assert_eq!(fake.applied.lock().unwrap().iter().filter(|a| *a == "expunge").count(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gmail_draft_that_is_not_in_trash_is_never_deleted_forever() {
    let (engine, fake, account, _dir, _id) = gmail_draft().await;
    engine.handle(&Caller::User, Command::EmptyMailbox { mailbox_id: None, role: Some(Trash) }).await.unwrap();
    assert!(engine.store().message_id_by_remote(&account, "d1").unwrap().is_some());
    assert!(!fake.applied.lock().unwrap().iter().any(|a| a == "expunge"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gmail_draft_moved_from_trash_goes_back_to_drafts() {
    let (engine, fake, account, _dir, id) = gmail_draft().await;
    trash(&engine, &id).await;
    let drafts = drafts_mailbox(&engine, &account).id;
    engine.handle(&Caller::User, Command::Move { message_ids: vec![id], mailbox_id: drafts }).await.unwrap();
    assert_eq!(in_list(&engine, Drafts).await, ["Half written"]);
    assert!(in_list(&engine, Trash).await.is_empty());
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    // Gmail refuses to be given its Drafts label, which the draft still has.
    let (add, remove) = fake.labels.lock().unwrap().last().unwrap().clone();
    assert!(add.is_empty(), "{add:?}");
    assert!(remove.contains(&"Trash".to_string()));
}

/// A Gmail conversation in the Inbox with a reply draft under `labels`:
/// the messages' ids, the draft's last.
async fn conversation_with_draft(labels: &[&str]) -> (Arc<Engine>, Arc<Fake>, String, tempfile::TempDir, Vec<String>) {
    let (engine, fake, account, dir) = setup_labels().await;
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    let labels: Vec<_> = labels.iter().map(|l| (l.to_string(), None)).collect();
    ctx.put_raw_message("reply", None, &raw("reply", "Me <me@x.test>", "Re: Kickoff", Some("m1")), Flags { draft: true, seen: true, ..Default::default() }, &labels, None).unwrap();
    let ids = ["r1", "r2", "reply"].iter().map(|r| engine.store().message_id_by_remote(&account, r).unwrap().unwrap()).collect();
    (engine, fake, account, dir, ids)
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_conversation_keeps_its_draft_that_is_already_in_trash() {
    let (engine, fake, _account, _dir, ids) = conversation_with_draft(&["Drafts", "Trash"]).await;
    let r = engine.handle(&Caller::User, Command::Trash { message_ids: ids.clone(), forever: false }).await.unwrap();
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    assert!(engine.store().message_row(&ids[2]).unwrap().is_some());
    assert!(!fake.applied.lock().unwrap().iter().any(|a| a == "expunge"));
    // Undo puts back only what the delete moved.
    engine.handle(&Caller::User, Command::Restore { placements: serde_json::from_value(r["undo"].clone()).unwrap() }).await.unwrap();
    assert!(in_list(&engine, Inbox).await.contains(&"Kickoff".to_string()));
    assert_eq!(in_list(&engine, Trash).await, ["Kickoff"]);
    // With all of it in Trash, deleting it there is for good.
    trash_all(&engine, &ids).await;
    erase_all(&engine, &ids).await;
    assert!(ids.iter().all(|id| engine.store().message_row(id).unwrap().is_none()));
}

/// What Delete does once the user has agreed to delete for good.
async fn erase_all(engine: &Arc<Engine>, ids: &[String]) -> Value {
    engine.handle(&Caller::User, Command::Trash { message_ids: ids.to_vec(), forever: true }).await.unwrap()
}

async fn trash_all(engine: &Arc<Engine>, ids: &[String]) {
    engine.handle(&Caller::User, Command::Trash { message_ids: ids.to_vec(), forever: false }).await.unwrap();
}

/// Gmail keeps Sent on your reply in Trash. It counts as in Trash, so the rest
/// of its conversation can still be deleted from there, as before.
#[tokio::test(flavor = "multi_thread")]
async fn received_mail_in_trash_is_deleted_forever_even_beside_your_reply() {
    let (engine, fake, account, _dir) = setup_labels().await;
    let ids = deliver_and_sync(&engine, &fake, &account, &[("t1", "Question", "Trash")]).await;
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    ctx.put_raw_message("t2", None, &raw("t2", "Me <me@x.test>", "Re: Question", Some("t1")), Flags::default(), &[("Sent".into(), None), ("Trash".into(), None)], None).unwrap();
    let reply = engine.store().message_id_by_remote(&account, "t2").unwrap().unwrap();
    let both = [ids[0].clone(), reply.clone()];
    let r = engine.handle(&Caller::User, Command::Trash { message_ids: both.to_vec(), forever: false }).await.unwrap();
    assert_eq!((&r["deletable"], &r["staying"]), (&json!(1), &json!(1)), "what to ask about");
    let r = erase_all(&engine, &both).await;
    assert_eq!((&r["undo"], &r["deleted"]), (&json!([]), &json!(1)), "nothing moved, one deleted");
    assert!(engine.store().message_row(&ids[0]).unwrap().is_none());
    assert!(engine.store().message_row(&reply).unwrap().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn emptying_spam_keeps_a_draft_that_was_in_a_spam_conversation() {
    let (engine, _fake, _account, _dir, ids) = conversation_with_draft(&["Drafts"]).await;
    engine.handle(&Caller::User, Command::MarkSpam { message_ids: ids.clone() }).await.unwrap();
    engine.handle(&Caller::User, Command::EmptyMailbox { mailbox_id: None, role: Some(Junk) }).await.unwrap();
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
    assert!(engine.store().message_row(&ids[2]).unwrap().is_some());
    assert_eq!(in_list(&engine, Drafts).await.len(), 1, "back in Drafts");
}
