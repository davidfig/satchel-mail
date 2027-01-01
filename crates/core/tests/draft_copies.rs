//! The server's copy of a draft goes when the draft is deleted or sent,
//! wherever its upload has got to, and nothing else goes with it.

mod support;

use std::sync::atomic::Ordering::Relaxed;

use support::mail::*;

fn note(account: &str, text: &str) -> Draft {
    Draft { subject: text.into(), ..send_draft(account) }
}

async fn save(engine: &Arc<Engine>, draft: &Draft) -> String {
    let v = engine.handle(&Caller::User, Command::SaveDraft { draft: draft.clone() }).await.unwrap();
    v["draft_id"].as_str().unwrap().to_string()
}

async fn delete(engine: &Arc<Engine>, id: &str) {
    engine.handle(&Caller::User, Command::DeleteDraft { draft_id: id.into() }).await.unwrap();
}

async fn sync(engine: &Arc<Engine>, account: &str) {
    engine.handle(&Caller::User, Command::SyncNow { account_id: Some(account.into()) }).await.unwrap();
}

/// Subjects of the drafts on the server.
fn on_server(fake: &Fake) -> Vec<String> {
    fake.server_drafts.lock().unwrap().values().map(|raw| satchel_mime::parse(raw).unwrap().subject).collect()
}

async fn uploads(fake: &Fake, n: usize) {
    wait_for(|| fake.drafts.lock().unwrap().len() >= n).await;
}

async fn settled(engine: &Arc<Engine>) {
    wait_for(|| engine.store().list_outbox().unwrap().is_empty()).await;
}

/// Quit and open again, on the same data.
fn restart(engine: &Arc<Engine>, fake: &Arc<Fake>, dir: &tempfile::TempDir) -> Arc<Engine> {
    engine.shutdown();
    Engine::with_parts(
        engine.store().clone(),
        Arc::new(satchel_core::blobs::MemBlobStore::default()),
        satchel_core::EngineOptions {
            data_dir: dir.path().to_path_buf(),
            mode: satchel_core::Mode::Full,
            secrets: Arc::new(satchel_core::secrets::MemSecretStore::default()),
            factory: Arc::new(FakeFactory(fake.clone())),
            start_workers: true,
        },
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_deleted_while_it_uploads_leaves_no_copy() {
    let (engine, fake, account, _dir) = setup().await;
    save(&engine, &note(&account, "Keep")).await;
    settled(&engine).await;
    fake.hold_draft_replies.store(true, Relaxed);
    let id = save(&engine, &note(&account, "Gone")).await;
    uploads(&fake, 2).await;
    delete(&engine, &id).await;
    fake.hold_draft_replies.store(false, Relaxed);
    settled(&engine).await;
    assert_eq!(on_server(&fake), ["Keep"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_deleted_before_its_copy_syncs_down_leaves_no_copy() {
    let (engine, fake, account, _dir) = setup().await;
    let id = save(&engine, &note(&account, "Gone")).await;
    uploads(&fake, 1).await;
    settled(&engine).await;
    delete(&engine, &id).await;
    settled(&engine).await;
    assert!(on_server(&fake).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_deleted_during_a_later_save_leaves_no_copy() {
    let (engine, fake, account, _dir) = setup().await;
    let mut d = note(&account, "One");
    d.id = Some(save(&engine, &d).await);
    settled(&engine).await;
    fake.hold_draft_replies.store(true, Relaxed);
    for s in ["Two", "Three", "Four"] {
        d.subject = s.into();
        save(&engine, &d).await;
    }
    uploads(&fake, 2).await;
    delete(&engine, d.id.as_ref().unwrap()).await;
    fake.hold_draft_replies.store(false, Relaxed);
    settled(&engine).await;
    assert!(on_server(&fake).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_deleted_before_its_upload_starts_is_never_uploaded() {
    let (engine, fake, account, _dir) = setup().await;
    // An earlier change is slow to go out, so the save waits behind it.
    let r1 = engine.store().message_id_by_remote(&account, "r1").unwrap().unwrap();
    fake.hold_ops.store(true, Relaxed);
    engine.handle(&Caller::User, Command::SetFlags { message_ids: vec![r1], seen: Some(true), flagged: None }).await.unwrap();
    let id = save(&engine, &note(&account, "Gone")).await;
    delete(&engine, &id).await;
    fake.hold_ops.store(false, Relaxed);
    settled(&engine).await;
    assert!(fake.drafts.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_whose_upload_was_never_confirmed_leaves_no_copy() {
    let (engine, fake, account, _dir) = setup().await;
    save(&engine, &note(&account, "Keep")).await;
    settled(&engine).await;
    // The server got it, but the connection dropped before it said so.
    fake.lose_draft_reply.store(true, Relaxed);
    let id = save(&engine, &note(&account, "Gone")).await;
    uploads(&fake, 2).await;
    delete(&engine, &id).await;
    settled(&engine).await;
    fake.sync_drafts.store(true, Relaxed);
    sync(&engine, &account).await;
    wait_for(|| on_server(&fake) == ["Keep"]).await;
    settled(&engine).await;
    assert_eq!(on_server(&fake), ["Keep"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unconfirmed_copy_stays_while_its_draft_does_and_goes_when_it_is_deleted() {
    let (engine, fake, account, _dir) = setup().await;
    fake.sync_drafts.store(true, Relaxed);
    fake.lose_draft_reply.store(true, Relaxed);
    let id = save(&engine, &note(&account, "Gone")).await;
    // The retry uploads a second copy.
    uploads(&fake, 2).await;
    settled(&engine).await;
    sync(&engine, &account).await;
    wait_for(|| engine.store().message_id_by_remote(&account, "draft-1").unwrap().is_some()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(on_server(&fake).len(), 2);
    delete(&engine, &id).await;
    wait_for(|| on_server(&fake).is_empty()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_deleted_as_satchel_quits_mid_upload_leaves_no_copy() {
    let (engine, fake, account, dir) = setup().await;
    fake.hold_draft_replies.store(true, Relaxed);
    let id = save(&engine, &note(&account, "Gone")).await;
    uploads(&fake, 1).await;
    delete(&engine, &id).await;
    fake.sync_drafts.store(true, Relaxed);
    let engine = restart(&engine, &fake, &dir);
    fake.hold_draft_replies.store(false, Relaxed);
    wait_for(|| on_server(&fake).is_empty()).await;
    settled(&engine).await;
    assert_eq!(fake.drafts.lock().unwrap().len(), 1, "not uploaded again");
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_sent_while_it_uploads_leaves_no_copy() {
    let (engine, fake, account, _dir) = setup().await;
    fake.hold_draft_replies.store(true, Relaxed);
    let mut d = note(&account, "Sent");
    d.id = Some(save(&engine, &d).await);
    uploads(&fake, 1).await;
    engine.handle(&Caller::User, Command::Send { draft: d, version: None }).await.unwrap();
    fake.hold_draft_replies.store(false, Relaxed);
    settled(&engine).await;
    assert_eq!(fake.sent.lock().unwrap().len(), 1);
    assert!(on_server(&fake).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_sent_after_an_unconfirmed_upload_leaves_no_copy() {
    let (engine, fake, account, _dir) = setup().await;
    fake.lose_draft_reply.store(true, Relaxed);
    let mut d = note(&account, "Sent");
    d.id = Some(save(&engine, &d).await);
    uploads(&fake, 1).await;
    // Sends don't wait for the save to be retried.
    engine.handle(&Caller::User, Command::Send { draft: d, version: None }).await.unwrap();
    settled(&engine).await;
    fake.sync_drafts.store(true, Relaxed);
    sync(&engine, &account).await;
    wait_for(|| on_server(&fake).is_empty()).await;
    assert_eq!(fake.sent.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unconfirmed_copy_that_is_no_longer_a_draft_is_left_alone() {
    let (engine, fake, account, _dir) = setup().await;
    fake.lose_draft_reply.store(true, Relaxed);
    let id = save(&engine, &note(&account, "Sent from my phone")).await;
    uploads(&fake, 1).await;
    delete(&engine, &id).await;
    settled(&engine).await;
    let raw = fake.drafts.lock().unwrap()[0].clone();
    deliver(&fake, "phone", raw, "Sent");
    sync(&engine, &account).await;
    wait_for(|| engine.store().message_id_by_remote(&account, "phone").unwrap().is_some()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    settled(&engine).await;
    assert!(!fake.applied.lock().unwrap().iter().any(|a| a == "delete_draft"));
    assert!(engine.store().message_id_by_remote(&account, "phone").unwrap().is_some());
}

/// Bring one of the server's drafts down into a folder, as a sync would.
fn bring_down(engine: &Engine, fake: &Fake, account: &str, rid: &str, folder: &str) -> String {
    let ctx = fake.ctx.lock().unwrap().clone().unwrap();
    let raw = fake.server_drafts.lock().unwrap()[rid].clone();
    ctx.put_raw_message(rid, None, &raw, Flags { draft: true, seen: true, ..Default::default() }, &[(folder.into(), None)], None).unwrap();
    engine.store().message_id_by_remote(account, rid).unwrap().unwrap()
}

async fn open(engine: &Arc<Engine>, message_id: &str) -> Draft {
    let v = engine.handle(&Caller::User, Command::EditDraft { message_id: message_id.into() }).await.unwrap();
    serde_json::from_value::<EditableDraft>(v).unwrap().draft
}

/// A draft discarded while the server's answer to its upload was lost.
async fn leftover(engine: &Arc<Engine>, fake: &Fake, account: &str, subject: &str) {
    fake.lose_draft_reply.store(true, Relaxed);
    let id = save(engine, &note(account, subject)).await;
    uploads(fake, 1).await;
    delete(engine, &id).await;
    settled(engine).await;
}

/// Several more sync passes.
async fn sync_more(engine: &Arc<Engine>, account: &str) {
    for _ in 0..3 {
        sync(engine, account).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    settled(engine).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_leftover_copy_opened_again_is_kept() {
    let (engine, fake, account, _dir) = setup().await;
    leftover(&engine, &fake, &account, "Wanted").await;
    // It's listed, and opened, before the pass that brought it down ends.
    let m = bring_down(&engine, &fake, &account, "draft-1", "Drafts");
    let reopened = open(&engine, &m).await;
    sync_more(&engine, &account).await;
    assert_eq!(on_server(&fake), ["Wanted"]);
    // Discarding what was opened does delete it.
    delete(&engine, reopened.id.as_ref().unwrap()).await;
    settled(&engine).await;
    assert!(on_server(&fake).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_leftover_copy_filed_in_another_folder_is_kept() {
    for folder in ["Archive", "Trash"] {
        let (engine, fake, account, _dir) = setup().await;
        leftover(&engine, &fake, &account, "Template").await;
        bring_down(&engine, &fake, &account, "draft-1", folder);
        sync_more(&engine, &account).await;
        assert_eq!(on_server(&fake), ["Template"], "{folder}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_opened_again_before_its_delete_runs_is_kept() {
    let (engine, fake, account, _dir) = setup().await;
    let id = save(&engine, &note(&account, "Wanted")).await;
    settled(&engine).await;
    let m = bring_down(&engine, &fake, &account, "draft-1", "Drafts");
    // An earlier change is slow to go out, so the delete waits behind it.
    let r1 = engine.store().message_id_by_remote(&account, "r1").unwrap().unwrap();
    fake.hold_ops.store(true, Relaxed);
    engine.handle(&Caller::User, Command::SetFlags { message_ids: vec![r1], seen: Some(true), flagged: None }).await.unwrap();
    delete(&engine, &id).await;
    open(&engine, &m).await;
    fake.hold_ops.store(false, Relaxed);
    settled(&engine).await;
    assert_eq!(on_server(&fake), ["Wanted"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_opened_again_as_it_is_deleted_goes_back_to_the_server() {
    let (engine, fake, account, _dir) = setup().await;
    let id = save(&engine, &note(&account, "Wanted")).await;
    settled(&engine).await;
    let m = bring_down(&engine, &fake, &account, "draft-1", "Drafts");
    fake.hold_draft_deletes.store(true, Relaxed);
    delete(&engine, &id).await;
    wait_for(|| fake.applied.lock().unwrap().iter().any(|a| a == "delete_draft")).await;
    open(&engine, &m).await;
    fake.hold_draft_deletes.store(false, Relaxed);
    uploads(&fake, 2).await;
    settled(&engine).await;
    assert_eq!(on_server(&fake), ["Wanted"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_draft_opened_twice_is_still_deleted_when_discarded() {
    let (engine, fake, account, _dir) = setup().await;
    let raw = raw("other-app", "Me <me@x.test>", "From my phone", None);
    fake.server_drafts.lock().unwrap().insert("phone".into(), raw.clone());
    fake.originals.lock().unwrap().insert("phone".into(), raw);
    let m = bring_down(&engine, &fake, &account, "phone", "Drafts");
    // Opened and closed, then opened again: each makes a local draft.
    let first = open(&engine, &m).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    let second = open(&engine, &m).await;
    assert_ne!(first.id, second.id);
    delete(&engine, second.id.as_ref().unwrap()).await;
    settled(&engine).await;
    assert!(on_server(&fake).is_empty());
}

/// Undo opens the draft again before its move back has reached the server,
/// which then gives the copy another id, as IMAP does (0102).
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_opened_while_its_copy_moves_still_replaces_it() {
    for then in ["save", "discard", "send"] {
        let (engine, fake, account, _dir) = setup().await;
        fake.rekey_moves.store(true, Relaxed);
        let raw = raw("other-app", "Me <me@x.test>", "From my phone", None);
        fake.server_drafts.lock().unwrap().insert("phone".into(), raw.clone());
        fake.originals.lock().unwrap().insert("phone".into(), raw);
        let m = bring_down(&engine, &fake, &account, "phone", "Drafts");
        open(&engine, &m).await;

        fake.hold_ops.store(true, Relaxed);
        let r = engine.handle(&Caller::User, Command::TrashDraft { message_id: m.clone() }).await.unwrap();
        let placements = serde_json::from_value(r["undo"].clone()).unwrap();
        engine.handle(&Caller::User, Command::Restore { placements }).await.unwrap();
        let mut d = open(&engine, &m).await;
        fake.hold_ops.store(false, Relaxed);
        settled(&engine).await;
        assert_eq!(fake.moves.lock().unwrap().len(), 2);

        match then {
            "save" => {
                d.subject = "Changed".into();
                save(&engine, &d).await;
            }
            "discard" => delete(&engine, d.id.as_ref().unwrap()).await,
            _ => {
                d.to = send_draft(&account).to;
                engine.handle(&Caller::User, Command::Send { draft: d, version: None }).await.unwrap();
            }
        }
        settled(&engine).await;
        let left: &[&str] = if then == "save" { &["Changed"] } else { &[] };
        assert_eq!(on_server(&fake), left, "{then}");
    }
}

/// It was filed somewhere on purpose after the discard failed.
#[tokio::test(flavor = "multi_thread")]
async fn retrying_a_failed_discard_leaves_a_copy_moved_since() {
    let (engine, fake, account, _dir) = setup().await;
    fake.rekey_moves.store(true, Relaxed);
    let id = save(&engine, &note(&account, "Filed")).await;
    settled(&engine).await;
    let m = bring_down(&engine, &fake, &account, "draft-1", "Drafts");
    fake.refuse_draft_deletes.store(true, Relaxed);
    delete(&engine, &id).await;
    wait_for(|| engine.store().list_outbox().unwrap().iter().any(|o| o.status == "failed")).await;
    fake.refuse_draft_deletes.store(false, Relaxed);
    engine.handle(&Caller::User, Command::TrashDraft { message_id: m }).await.unwrap();
    wait_for(|| fake.moves.lock().unwrap().len() == 1 && engine.store().list_outbox().unwrap().len() == 1).await;
    let failed = engine.store().list_outbox().unwrap().remove(0).id;
    engine.handle(&Caller::User, Command::RetryOutbox { id: failed }).await.unwrap();
    settled(&engine).await;
    assert_eq!(on_server(&fake), ["Filed"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn retrying_a_failed_discard_leaves_a_draft_saved_again_alone() {
    let (engine, fake, account, _dir) = setup().await;
    let mut d = note(&account, "Wanted");
    d.id = Some(save(&engine, &d).await);
    settled(&engine).await;
    fake.refuse_draft_deletes.store(true, Relaxed);
    delete(&engine, d.id.as_ref().unwrap()).await;
    wait_for(|| engine.store().list_outbox().unwrap().iter().any(|o| o.status == "failed")).await;
    fake.refuse_draft_deletes.store(false, Relaxed);
    save(&engine, &d).await;
    uploads(&fake, 2).await;
    wait_for(|| engine.store().list_outbox().unwrap().len() == 1).await;
    let failed = engine.store().list_outbox().unwrap().remove(0).id;
    engine.handle(&Caller::User, Command::RetryOutbox { id: failed }).await.unwrap();
    settled(&engine).await;
    assert_eq!(on_server(&fake), ["Wanted"]);
}

/// The delete does nothing while its draft exists, so it must never run
/// between being queued and the draft going.
#[tokio::test(flavor = "multi_thread")]
async fn a_discard_is_never_mistaken_for_a_draft_saved_again() {
    let (engine, fake, account, _dir) = setup().await;
    let mut ids = vec![];
    for i in 0..60 {
        ids.push(save(&engine, &note(&account, &format!("Gone {i}"))).await);
    }
    settled(&engine).await;
    for id in &ids {
        delete(&engine, id).await;
        tokio::time::sleep(Duration::from_millis(3)).await;
    }
    settled(&engine).await;
    assert!(on_server(&fake).is_empty());
}

/// Sends a draft that was last seen as `version`.
async fn send(engine: &Arc<Engine>, draft: &Draft, version: &str) -> anyhow::Result<(), ApiError> {
    engine.handle(&Caller::User, Command::Send { draft: draft.clone(), version: Some(version.into()) }).await.map(|_| ())
}

async fn save_version(engine: &Arc<Engine>, draft: &mut Draft) -> String {
    let v = engine.handle(&Caller::User, Command::SaveDraft { draft: draft.clone() }).await.unwrap();
    draft.id = Some(v["draft_id"].as_str().unwrap().into());
    v["version"].as_str().unwrap().into()
}

fn stored(engine: &Engine, draft: &Draft) -> Option<String> {
    engine.store().get_draft(draft.id.as_ref().unwrap()).unwrap().map(|(d, _)| d.subject)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_changed_or_deleted_since_it_was_last_seen_is_not_sent() {
    let (engine, fake, account, _dir) = setup().await;
    let mut draft = note(&account, "Mine");
    let seen = save_version(&engine, &mut draft).await;

    // At once: a clock couldn't tell the two saves apart.
    let theirs = Draft { subject: "Theirs".into(), ..draft.clone() };
    save(&engine, &theirs).await;
    assert_eq!(send(&engine, &draft, &seen).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(stored(&engine, &draft).as_deref(), Some("Theirs"));

    delete(&engine, draft.id.as_ref().unwrap()).await;
    assert_eq!(send(&engine, &draft, &seen).await.unwrap_err().code, ErrorCode::Conflict);
    settled(&engine).await;
    assert!(fake.sent.lock().unwrap().is_empty());

    // The same contents again is the same version, and goes out.
    save(&engine, &draft).await;
    send(&engine, &draft, &seen).await.unwrap();
    settled(&engine).await;
    assert_eq!(fake.sent.lock().unwrap().len(), 1);
    assert_eq!(stored(&engine, &draft), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_opened_draft_can_be_sent_as_it_is() {
    let (engine, fake, account, _dir) = setup().await;
    save(&engine, &note(&account, "Ours")).await;
    settled(&engine).await;
    let foreign = b"From: me@x.test\r\nTo: bob@x.test\r\nSubject: Foreign\r\nMessage-ID: <foreign@x.test>\r\nDate: Mon, 21 Dec 2026 10:00:00 +0000\r\n\r\nHi\r\n";
    fake.server_drafts.lock().unwrap().insert("foreign".into(), foreign.to_vec());
    for rid in ["draft-1", "foreign"] {
        let message_id = bring_down(&engine, &fake, &account, rid, "Drafts");
        let v = engine.handle(&Caller::User, Command::EditDraft { message_id }).await.unwrap();
        let opened: EditableDraft = serde_json::from_value(v).unwrap();
        send(&engine, &opened.draft, &opened.version).await.unwrap();
        settled(&engine).await;
        assert_eq!(stored(&engine, &opened.draft), None);
    }
    assert_eq!(fake.sent.lock().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_changed_after_it_was_sent_is_kept_until_discarded() {
    for lose_reply in [false, true] {
        let (engine, fake, account, _dir) = setup().await;
        let mut draft = note(&account, "Sent");
        let seen = save_version(&engine, &mut draft).await;
        settled(&engine).await;

        // The send waits (offline, say) while the draft is still there to edit.
        fake.hold_ops.store(true, Relaxed);
        send(&engine, &draft, &seen).await.unwrap();
        save(&engine, &Draft { subject: "Newer".into(), ..draft.clone() }).await;
        fake.lose_draft_reply.store(lose_reply, Relaxed);
        fake.hold_ops.store(false, Relaxed);
        wait_for(|| fake.sent.lock().unwrap().len() == 1).await;
        settled(&engine).await;
        assert_eq!(stored(&engine, &draft).as_deref(), Some("Newer"));
        // On the server too, or it wouldn't show in Drafts.
        assert!(on_server(&fake).contains(&"Newer".to_string()));

        fake.sync_drafts.store(true, Relaxed);
        delete(&engine, draft.id.as_ref().unwrap()).await;
        wait_for(|| on_server(&fake).is_empty()).await;
        settled(&engine).await;
        assert_eq!(stored(&engine, &draft), None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_draft_uploaded_while_its_send_waits_to_retry_stays_on_the_server() {
    let (engine, fake, account, _dir) = setup().await;
    let mut draft = note(&account, "Sent");
    let seen = save_version(&engine, &mut draft).await;
    settled(&engine).await;

    fake.drop_send.store(true, Relaxed);
    send(&engine, &draft, &seen).await.unwrap();
    wait_for(|| engine.store().list_outbox().unwrap().iter().any(|o| o.last_error.is_some())).await;
    save(&engine, &Draft { subject: "Newer".into(), ..draft.clone() }).await;
    wait_for(|| on_server(&fake) == ["Newer"]).await;
    assert!(fake.sent.lock().unwrap().is_empty());

    // The send takes the server's copy of its draft with it, which is now the newer one.
    let id = engine.store().list_outbox().unwrap()[0].id.clone();
    engine.handle(&Caller::User, Command::RetryOutbox { id }).await.unwrap();
    wait_for(|| fake.sent.lock().unwrap().len() == 1).await;
    settled(&engine).await;
    assert_eq!(on_server(&fake), ["Newer"]);
    assert_eq!(stored(&engine, &draft).as_deref(), Some("Newer"));
}
