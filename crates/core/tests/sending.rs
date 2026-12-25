//! Sending: at most once, Bcc where the provider needs it, and addresses that could inject headers.

mod support;

use support::mail::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_send_goes_out_once_with_bcc_for_header_based_providers() {
    let (engine, fake, account, _dir) = setup().await;
    engine.handle(&Caller::User, Command::Send { draft: send_draft(&account), version: None }).await.unwrap();
    wait_for(|| engine.store().list_outbox().unwrap().is_empty() && !fake.sent.lock().unwrap().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let sent = fake.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1, "sent exactly once");
    // The fake account is Gmail, which sends to the recipients in the headers.
    let text = String::from_utf8_lossy(&sent[0]);
    assert!(text.contains("Bcc: <secret@x.test>") || text.contains("Bcc: secret@x.test"), "Bcc header present: {text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unconfirmed_send_is_never_retried() {
    let (engine, fake, account, _dir) = setup().await;
    fake.sends_unconfirmed.store(true, std::sync::atomic::Ordering::Relaxed);
    engine.handle(&Caller::User, Command::Send { draft: send_draft(&account), version: None }).await.unwrap();
    wait_for(|| engine.store().list_outbox().unwrap().iter().any(|o| o.status == "failed")).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(fake.sent.lock().unwrap().len(), 1, "no automatic retry");
    let item = engine.store().list_outbox().unwrap().remove(0);
    assert!(item.last_error.unwrap().contains("check Sent"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_cut_off_mid_flight_fails_instead_of_resending() {
    let (engine, fake, account, _dir) = setup().await;
    // As if Satchel quit while the send was in flight.
    let op = engine.store().enqueue_op(&account, "send", &json!({ "raw": "", "rcpts": ["bob@x.test"], "from": "me@x.test" }), "user").unwrap();
    engine.store().op_sending(&op).unwrap();
    engine.handle(&Caller::User, Command::SyncNow { account_id: Some(account.clone()) }).await.unwrap();
    wait_for(|| engine.store().list_outbox().unwrap().iter().any(|o| o.id == op && o.status == "failed")).await;
    assert!(fake.sent.lock().unwrap().is_empty());
}


#[tokio::test(flavor = "multi_thread")]
async fn addresses_that_could_inject_headers_are_refused() {
    let (engine, _fake, account, _dir) = setup().await;
    let a = agent(&engine, AgentPolicy::default()).await;
    let evil = Draft { account_id: account.clone(), to: vec![Address::new("bob@x.test")], cc: vec![Address::new("bob@x.test>\r\nBcc: evil@e.test\r\nX: <y")], subject: "Hi".into(), ..Default::default() };
    let err = engine.handle(&a, Command::CreateProposal { action: ProposalAction::Draft { draft: evil.clone() }, rationale: "r".into(), source_thread_ids: vec![] }).await.unwrap_err();
    assert!(err.message.contains("invalid address"), "{err:?}");
    assert!(engine.handle(&Caller::User, Command::Send { draft: evil, version: None }).await.is_err());
    // A half-typed address is fine in a saved draft, but not in a send.
    let typing = Draft { account_id: account.clone(), to: vec![Address::new("bo")], ..Default::default() };
    engine.handle(&Caller::User, Command::SaveDraft { draft: typing.clone() }).await.unwrap();
    assert!(engine.handle(&Caller::User, Command::Send { draft: typing, version: None }).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_half_typed_address_stays_out_of_the_servers_draft() {
    let (engine, fake, account, _dir) = setup().await;
    let half = ["bo", "bo@", "bo@x", "bo@x.", "bo smith@x.test", "a@b@x.test"];
    let draft = Draft {
        account_id: account.clone(),
        to: half.iter().map(|a| Address::new(*a)).chain([Address::new("carol@x.test")]).collect(),
        cc: vec![Address::new("da")],
        subject: "Typing".into(),
        ..Default::default()
    };
    let saved = engine.handle(&Caller::User, Command::SaveDraft { draft }).await.unwrap();
    wait_for(|| !fake.drafts.lock().unwrap().is_empty()).await;
    let p = satchel_mime::parse(&fake.drafts.lock().unwrap()[0]).unwrap();
    assert_eq!(p.to.iter().map(|a| a.email.as_str()).collect::<Vec<_>>(), ["carol@x.test"]);
    assert!(p.cc.is_empty());
    assert_eq!(p.subject, "Typing");
    // What was typed is still in the draft.
    let (local, _) = engine.store().get_draft(saved["draft_id"].as_str().unwrap()).unwrap().unwrap();
    assert_eq!(local.to.len(), half.len() + 1);
    assert_eq!(local.cc[0].email, "da");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_with_formatting_says_opening_it_loses_some() {
    let (engine, fake, account, _dir) = setup().await;
    let raw = |id: &str, html: &str| {
        format!("From: me@x.test\r\nTo: bob@x.test\r\nSubject: {id}\r\nMessage-ID: <{id}@x.test>\r\nDate: Mon, 21 Dec 2026 10:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nSee you at five\r\n--b\r\nContent-Type: text/html\r\n\r\n{html}\r\n--b--\r\n").into_bytes()
    };
    deliver(&fake, "plain", raw("plain", "<div dir=\"ltr\">See you at five</div>"), "INBOX");
    deliver(&fake, "bold", raw("bold", "<div dir=\"ltr\">See you at <b>five</b></div>"), "INBOX");
    deliver(&fake, "red", raw("red", "<div dir=\"ltr\">See you at <font color=\"red\">five</font></div>"), "INBOX");
    deliver(&fake, "class", raw("class", "<style>.b{font-weight:bold}</style><div>See you at <span class=\"b\">five</span></div>"), "INBOX");
    deliver(&fake, "reset", raw("reset", "<style>p{margin:0} .b{font-weight:bold}</style><p>See you at five</p>"), "INBOX");
    engine.handle(&Caller::User, Command::SyncNow { account_id: Some(account.clone()) }).await.unwrap();
    wait_for(|| engine.store().message_id_by_remote(&account, "reset").unwrap().is_some()).await;
    for (rid, loses) in [("plain", false), ("bold", false), ("red", true), ("class", true), ("reset", false)] {
        let message_id = engine.store().message_id_by_remote(&account, rid).unwrap().unwrap();
        let d: EditableDraft = serde_json::from_value(engine.handle(&Caller::User, Command::EditDraft { message_id }).await.unwrap()).unwrap();
        assert_eq!(d.loses_formatting, loses, "{rid}");
        assert_eq!(d.draft.body_text.trim(), "See you at five");
        assert_eq!(d.draft.body_html.is_some(), rid == "bold", "bold can be edited (0095)");
    }
}
