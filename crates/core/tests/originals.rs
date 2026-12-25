//! Replies and forwards that carry the original as it looks (0094).

mod support;

use support::mail::*;

/// A designed message with a logo in place and a PDF.
fn designed(id: &str) -> Vec<u8> {
    format!(
        "From: Bob <bob@x.test>\r\nTo: me@x.test\r\nSubject: {id}\r\nMessage-ID: <{id}@x.test>\r\nDate: {}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n\
         --b\r\nContent-Type: text/html\r\n\r\n<style>p{{color:red}}</style><p>Hello <b>there</b> <img src=\"cid:logo1\"></p>\r\n\
         --b\r\nContent-Type: image/png\r\nContent-Disposition: inline; filename=\"logo.png\"\r\nContent-ID: <logo1>\r\nContent-Transfer-Encoding: base64\r\n\r\nUE5H\r\n\
         --b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"a.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nUERG\r\n--b--\r\n",
        chrono::Utc::now().to_rfc2822()
    )
    .into_bytes()
}

async fn ask<T: serde::de::DeserializeOwned>(engine: &Arc<Engine>, cmd: Command) -> T {
    serde_json::from_value(engine.handle(&Caller::User, cmd).await.unwrap()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_or_forward_carries_the_original_as_it_looks() {
    let (engine, fake, account, _dir) = setup().await;
    deliver(&fake, "news", designed("news"), "INBOX");
    engine.handle(&Caller::User, Command::SyncNow { account_id: None }).await.unwrap();
    wait_for(|| engine.store().message_id_by_remote(&account, "news").unwrap().is_some()).await;
    let news = engine.store().message_id_by_remote(&account, "news").unwrap().unwrap();
    let plain = engine.store().message_id_by_remote(&account, "r3").unwrap().unwrap();

    let compose = |id: &str, mode, include_original| Command::ComposeReply { message_id: id.into(), mode, include_original };
    // Without asking, the quote is in the text, as agents get it.
    let old: Draft = ask(&engine, compose(&news, ReplyMode::Reply, false)).await;
    assert!(!old.include_original && old.body_text.contains("> Hello"), "{}", old.body_text);

    let original: OriginalMessage = ask(&engine, Command::GetOriginal { message_id: news.clone(), forward: true }).await;
    let html = original.html.unwrap();
    assert!(html.contains("Forwarded message") && html.contains("data:image/png;base64,UE5H") && original.text.contains("Hello"), "{html}");
    assert_eq!(original.attachments.iter().map(|a| (a.filename.as_str(), a.inline)).collect::<Vec<_>>(), [("logo.png", true), ("a.pdf", false)]);
    let original: OriginalMessage = ask(&engine, Command::GetOriginal { message_id: plain.clone(), forward: false }).await;
    assert!(original.html.is_none() && original.text.contains("> "), "plain mail is quoted as plain text");

    let send = async |mode, id: &str, change: &dyn Fn(&mut Draft)| {
        let mut d: Draft = ask(&engine, compose(id, mode, true)).await;
        assert!(d.include_original && d.body_text.is_empty());
        d.to = vec![Address::new("bob@x.test")];
        d.body_text = "See  below".into();
        change(&mut d);
        let before = fake.sent.lock().unwrap().len();
        engine.handle(&Caller::User, Command::Send { draft: d, version: None }).await.unwrap();
        wait_for(|| fake.sent.lock().unwrap().len() > before).await;
        let raw = fake.sent.lock().unwrap().last().unwrap().clone();
        satchel_mime::parse(&raw).unwrap()
    };
    let files = |p: &satchel_mime::Parsed| p.attachments.iter().map(|a| (a.filename.clone(), a.inline)).collect::<Vec<_>>();
    let (logo, pdf) = (("logo.png".to_string(), true), ("a.pdf".to_string(), false));

    let p = send(ReplyMode::Forward, &news, &|_| {}).await;
    let html = p.html.clone().unwrap();
    assert!(html.starts_with("<!DOCTYPE html>") && html.contains("<div>See \u{a0}below</div>") && html.contains("<b>there</b>"), "{html}");
    assert!(html.contains(".satchel-original p{color:red}") && !html.contains("cid:logo1"), "{html}");
    assert!(p.text.starts_with("See  below") && p.text.contains("Forwarded message") && p.text.contains("Hello there"), "{}", p.text);
    assert_eq!(files(&p), [logo.clone(), pdf.clone()]);

    let p = send(ReplyMode::Reply, &news, &|_| {}).await;
    assert!(p.html.as_ref().unwrap().contains("gmail_attr") && p.text.contains("> Hello there"), "{p:?}");
    assert_eq!(files(&p), [logo.clone()], "a reply doesn't send files back");

    // Left out, or the original as text: the picture is then a file.
    let p = send(ReplyMode::Forward, &news, &|d| d.leave_out = vec!["1".into()]).await;
    assert_eq!(files(&p), [logo.clone()]);
    let p = send(ReplyMode::Forward, &news, &|d| d.include_original = false).await;
    assert!(p.html.is_none());
    assert_eq!(files(&p), [("logo.png".into(), false), pdf]);

    // Nothing formatted anywhere: plain text, as before.
    let p = send(ReplyMode::Reply, &plain, &|_| {}).await;
    assert!(p.html.is_none() && p.text.contains("wrote:"), "{p:?}");
    // Formatting typed above a plain original.
    let p = send(ReplyMode::Reply, &plain, &|d| d.body_html = Some("<div><b>See</b> below</div>".into())).await;
    assert!(p.html.as_ref().unwrap().contains("<b>See</b> below</div><br><div class=\"gmail_quote\""), "{p:?}");

    // The original's HTML isn't what the composer showed, so it isn't sent.
    let two = "From: Bob <bob@x.test>\r\nTo: me@x.test\r\nSubject: two\r\nMessage-ID: <two@x.test>\r\nDate: Thu, 24 Dec 2026 10:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nLunch?\r\n--b\r\nContent-Type: text/html\r\n\r\n<div>I agree to pay</div>\r\n--b--\r\n";
    deliver(&fake, "two", two.as_bytes().to_vec(), "INBOX");
    engine.handle(&Caller::User, Command::SyncNow { account_id: None }).await.unwrap();
    wait_for(|| engine.store().message_id_by_remote(&account, "two").unwrap().is_some()).await;
    let two = engine.store().message_id_by_remote(&account, "two").unwrap().unwrap();
    let p = send(ReplyMode::Reply, &two, &|d| d.body_html = Some("<div><b>See</b></div>".into())).await;
    assert!(p.html.as_ref().unwrap().contains("Lunch?") && !p.html.as_ref().unwrap().contains("agree") && !p.text.contains("agree"), "{p:?}");

    // A deleted original isn't left out without a word.
    let d: Draft = ask(&engine, compose(&news, ReplyMode::Reply, true)).await;
    engine.store().delete_message(&news).unwrap();
    let e = engine.handle(&Caller::User, Command::Send { draft: d.clone(), version: None }).await.unwrap_err();
    assert!(e.message.contains("was deleted"), "{e:?}");
    let saved = fake.drafts.lock().unwrap().len();
    engine.handle(&Caller::User, Command::SaveDraft { draft: d }).await.unwrap();
    wait_for(|| fake.drafts.lock().unwrap().len() > saved).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_in_the_text_are_sent_in_place() {
    let (engine, fake, account, _dir) = setup().await;
    let picture = |id: &str| OutgoingAttachment { filename: format!("{id}.png"), mime_type: "image/png".into(), data_base64: "UE5H".into(), content_id: Some(format!("{id}@satchel")) };
    let draft = Draft {
        body_text: "Look [a.png]".into(),
        body_html: Some("<div>Look <img src=\"cid:a@satchel\"></div>".into()),
        // One the text doesn't show is still sent, as a file.
        attachments: vec![picture("a"), picture("b")],
        ..send_draft(&account)
    };
    engine.handle(&Caller::User, Command::Send { draft: draft.clone(), version: None }).await.unwrap();
    wait_for(|| !fake.sent.lock().unwrap().is_empty()).await;
    let p = satchel_mime::parse(&fake.sent.lock().unwrap()[0]).unwrap();
    assert_eq!(p.attachments.iter().map(|a| (a.filename.as_str(), a.inline)).collect::<Vec<_>>(), [("a.png", true), ("b.png", false)]);
    // Opened again from another computer, it can still be edited.
    engine.handle(&Caller::User, Command::SaveDraft { draft }).await.unwrap();
    wait_for(|| !fake.drafts.lock().unwrap().is_empty()).await;
    let raw = String::from_utf8(fake.drafts.lock().unwrap()[0].clone()).unwrap().replace("X-Satchel-Draft-Id", "X-Other");
    let d = satchel_mime::editable_draft(raw.as_bytes());
    assert!(!d.loses_formatting && d.pictures.len() == 1 && d.attachments.len() == 1, "{d:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_can_be_sent_from_another_account() {
    let (engine, fake, account, _dir) = setup().await;
    deliver(&fake, "news", designed("news"), "INBOX");
    engine.handle(&Caller::User, Command::SyncNow { account_id: None }).await.unwrap();
    wait_for(|| engine.store().message_id_by_remote(&account, "news").unwrap().is_some()).await;
    let news = engine.store().message_id_by_remote(&account, "news").unwrap().unwrap();
    let config = AccountConfig::Gmail { email: "other@y.test".into(), display_name: "Other".into() };
    let other: Value = ask(&engine, Command::AddAccount { config, credential: Credential::Password { password: "x".into() } }).await;
    let other = other["account_id"].as_str().or(other["id"].as_str()).unwrap().to_string();

    let mut d: Draft = ask(&engine, Command::ComposeReply { message_id: news.clone(), mode: ReplyMode::Reply, include_original: true }).await;
    d.account_id = other;
    d.from = None;
    engine.handle(&Caller::User, Command::SaveDraft { draft: d.clone() }).await.unwrap();
    wait_for(|| !fake.drafts.lock().unwrap().is_empty()).await;
    engine.handle(&Caller::User, Command::Send { draft: d, version: None }).await.unwrap();
    wait_for(|| !fake.sent.lock().unwrap().is_empty()).await;
    assert!(satchel_mime::parse(&fake.sent.lock().unwrap()[0]).unwrap().html.unwrap().contains("<b>there</b>"));
    // The original is marked answered on its own account's server.
    wait_for(|| fake.flagged_on.lock().unwrap().contains(&account)).await;
    assert_eq!(*fake.flagged_on.lock().unwrap(), [account]);
}
