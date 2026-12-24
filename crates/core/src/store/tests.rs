use super::*;

#[test]
fn schema_is_versioned() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("satchel.db");
    drop(Store::open(&path).unwrap());
    let c = Connection::open(&path).unwrap();
    let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(v, SCHEMA_VERSION);
    // Reopening is a no-op; a database from a newer Satchel is refused.
    drop(Store::open(&path).unwrap());
    c.pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
    drop(c);
    assert!(Store::open(&path).err().unwrap().to_string().contains("newer version"));
}

#[test]
fn a_database_from_before_versioning_counts_as_version_1() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("satchel.db");
    let c = Connection::open(&path).unwrap();
    c.execute_batch(include_str!("schema.sql")).unwrap();
    // Back to the version 1 shape, so the migrations since run on it.
    c.execute_batch("ALTER TABLE messages DROP COLUMN partial; ALTER TABLE messages DROP COLUMN blob_size; ALTER TABLE proposals DROP COLUMN processed_file; ALTER TABLE messages DROP COLUMN auth_serv; ALTER TABLE messages DROP COLUMN dkim_pass; ALTER TABLE events DROP COLUMN location; DROP TABLE smart_folders; ALTER TABLE accounts DROP COLUMN send_as_json; ALTER TABLE messages DROP COLUMN ai_attachments; DROP INDEX messages_blob;").unwrap();
    // An event from then gets its location read out of its iCalendar.
    c.pragma_update(None, "foreign_keys", false).unwrap();
    let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:u1\r\nDTSTART:20261105T160000Z\r\nSUMMARY:Lunch\r\nLOCATION:Rose Cafe\\, Main St\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    c.execute("INSERT INTO events (id, calendar_id, account_id, remote_id, uid, ics, title, range_start, range_end) VALUES ('e1', 'c', 'a', 'r', 'u1', ?, 'Lunch', 0, 0)", [ics]).unwrap();
    drop(c);
    drop(Store::open(&path).unwrap());
    let c = Connection::open(&path).unwrap();
    let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(v, SCHEMA_VERSION);
    c.query_row("SELECT partial, blob_size FROM messages", [], |_| Ok(())).optional().unwrap();
    c.query_row("SELECT processed_file FROM proposals", [], |_| Ok(())).optional().unwrap();
    c.query_row("SELECT auth_serv FROM messages", [], |_| Ok(())).optional().unwrap();
    c.query_row("SELECT dkim_pass FROM messages", [], |_| Ok(())).optional().unwrap();
    let location: String = c.query_row("SELECT location FROM events WHERE id='e1'", [], |r| r.get(0)).unwrap();
    assert_eq!(location, "Rose Cafe, Main St");
    c.query_row("SELECT id, name, query, badge, position FROM smart_folders", [], |_| Ok(())).optional().unwrap();
    c.query_row("SELECT send_as_json FROM accounts", [], |_| Ok(())).optional().unwrap();
    c.query_row("SELECT ai_attachments FROM messages", [], |_| Ok(())).optional().unwrap();
    let blob_index: i64 = c.query_row("SELECT count(*) FROM sqlite_master WHERE name='messages_blob'", [], |r| r.get(0)).unwrap();
    assert_eq!(blob_index, 1);
}

#[test]
fn files_older_versions_took_for_inline_become_attachments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("satchel.db");
    drop(Store::open(&path).unwrap());
    let c = Connection::open(&path).unwrap();
    c.pragma_update(None, "foreign_keys", false).unwrap();
    let att = |id: &str, mime: &str, inline: bool, cid: Option<&str>| Attachment { id: id.into(), filename: format!("{id}.x"), mime_type: mime.into(), size: 7, inline, content_id: cid.map(String::from), risky: false };
    let cases = [
        // (message, as stored, paperclip then, inline now, paperclip now)
        ("pdf", vec![att("0", "application/pdf", true, Some("p")), att("1", "image/png", true, Some("logo")), att("2", "image/png", true, None)], false, vec![false, true, false], true),
        ("logo", vec![att("0", "image/png", true, Some("logo"))], false, vec![true], false),
        ("amp", vec![att("0", "text/x-amp-html", false, None)], true, vec![true], false),
        ("file", vec![att("0", "application/pdf", false, None)], true, vec![false], true),
        ("none", vec![], false, vec![], false),
    ];
    for (id, atts, clip, ..) in &cases {
        c.execute("INSERT INTO messages (id, account_id, remote_id, thread_id, date, has_attachments, attachments_json) VALUES (?1, 'a', ?1, ?1, 0, ?2, ?3)", params![id, clip, to_json(atts)]).unwrap();
        c.execute("INSERT INTO threads (id, account_id, subject, last_date, message_count, unread_count, flagged, has_attachments, snippet, latest_message_id, participants_json) VALUES (?1, 'a', '', 0, 1, 0, 0, ?2, '', ?1, '[]')", params![id, clip]).unwrap();
    }
    // A damaged list doesn't stop the database opening.
    for (id, json) in [("empty", ""), ("cut", "[{\"id\":")] {
        c.execute("INSERT INTO messages (id, account_id, remote_id, thread_id, date, has_attachments, attachments_json) VALUES (?1, 'a', ?1, ?1, 0, 0, ?2)", params![id, json]).unwrap();
    }
    c.pragma_update(None, "user_version", 11).unwrap();
    drop(c);
    drop(Store::open(&path).unwrap());
    let c = Connection::open(&path).unwrap();
    for (id, before, _, inline, clip) in &cases {
        let (json, m, t, version): (String, bool, bool, i64) = c
            .query_row("SELECT m.attachments_json, m.has_attachments, t.has_attachments, m.version FROM messages m JOIN threads t ON t.id=m.thread_id WHERE m.id=?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap();
        let after: Vec<Attachment> = serde_json::from_str(&json).unwrap();
        assert_eq!(after.iter().map(|a| a.inline).collect::<Vec<_>>(), *inline, "{id}");
        assert_eq!(after.iter().map(|a| (&a.id, a.size)).collect::<Vec<_>>(), before.iter().map(|a| (&a.id, a.size)).collect::<Vec<_>>(), "{id}");
        assert_eq!((m, t), (*clip, *clip), "{id}");
        assert_eq!(version > 1, matches!(*id, "pdf" | "amp"), "{id}: only changed messages get a new version");
    }
}

#[test]
fn background_reads_skip_the_users_connection() {
    let s = Store::open_in_memory().unwrap();
    // A slow user read holds its connection; background reads and the
    // data-version poll still go ahead.
    let _held = s.read.lock().unwrap();
    background(|| s.list_accounts()).unwrap();
    s.data_version().unwrap();
    // The flag ends with the closure.
    assert!(!BACKGROUND.with(Cell::get));
}

fn rec(remote: &str, mid: &str, irt: Option<&str>, subject: &str, mins: i64) -> MessageRecord {
    MessageRecord {
        remote_id: remote.into(),
        message_id_hdr: Some(mid.into()),
        in_reply_to: irt.map(|s| s.into()),
        references: irt.map(|s| vec![s.to_string()]).unwrap_or_default(),
        subject: subject.into(),
        from: Some(Address::new("bob@x.test")),
        date: Utc::now() + chrono::Duration::minutes(mins),
        snippet: subject.into(),
        ..Default::default()
    }
}

#[test]
fn threading_out_of_order() {
    let s = Store::open_in_memory().unwrap();
    let acc = s
        .insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() })
        .unwrap();
    let mb = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    // Child arrives first, then an unrelated message, then the parent.
    let (c, _) = s.upsert_message(&acc.id, &rec("2", "m2", Some("m1"), "Re: hi", 1), &[(mb.clone(), Some(2))]).unwrap();
    let (u, _) = s.upsert_message(&acc.id, &rec("3", "m3", None, "other", 2), &[(mb.clone(), Some(3))]).unwrap();
    let (p, _) = s.upsert_message(&acc.id, &rec("1", "m1", None, "hi", 0), &[(mb.clone(), Some(1))]).unwrap();
    let tc = s.thread_of(&c).unwrap().unwrap();
    assert_eq!(s.thread_of(&p).unwrap().unwrap(), tc);
    assert_ne!(s.thread_of(&u).unwrap().unwrap(), tc);
    let t = s.get_thread_summary(&tc).unwrap().unwrap();
    assert_eq!(t.message_count, 2);
    assert_eq!(t.unread_count, 2);
    assert_eq!(t.subject, "hi");

    let list = s.list_threads(&ThreadFilter { mailbox_id: Some(mb.clone()), limit: 10, ..Default::default() }).unwrap();
    assert_eq!(list.len(), 2);
    // Newest first: the unrelated message is the most recent.
    assert_eq!(list[0].thread_id, s.thread_of(&u).unwrap().unwrap());
    assert_eq!(list[1].thread_id, tc);
}

#[test]
fn favorite_senders_mark_and_filter_threads() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let mb = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let (from_bob, _) = s.upsert_message(&acc.id, &rec("1", "m1", None, "hi", 0), &[(mb.clone(), Some(1))]).unwrap();
    let mut r = rec("2", "m2", None, "other", 1);
    r.from = Some(Address::new("carol@x.test"));
    s.upsert_message(&acc.id, &r, &[(mb.clone(), Some(2))]).unwrap();
    let bob = s.thread_of(&from_bob).unwrap().unwrap();

    // Stored lowercase, so the address's case doesn't matter.
    assert_eq!(s.set_favorite_senders(&["Bob@X.test".into()], true).unwrap(), 1);
    assert_eq!(s.set_favorite_senders(&["bob@x.test".into()], true).unwrap(), 0);
    assert_eq!(s.list_favorite_senders().unwrap(), vec!["bob@x.test".to_string()]);
    let all = s.list_threads(&ThreadFilter { mailbox_id: Some(mb.clone()), limit: 10, ..Default::default() }).unwrap();
    assert_eq!(all.iter().filter(|t| t.favorite).map(|t| t.thread_id.clone()).collect::<Vec<_>>(), vec![bob.clone()]);
    assert!(s.get_thread_summary(&bob).unwrap().unwrap().favorite);
    let fav = ThreadFilter { conds: vec![MsgCond::new(MsgTerm::Favorite)], limit: 10, ..Default::default() };
    assert_eq!(s.list_threads(&fav).unwrap().len(), 1);
    assert_eq!(s.count_threads(&fav).unwrap(), 1);

    s.set_favorite_senders(&["bob@x.test".into()], false).unwrap();
    assert!(s.list_favorite_senders().unwrap().is_empty());
    assert_eq!(s.count_threads(&fav).unwrap(), 0);
}

#[test]
fn renaming_a_folder_rekeys_only_its_messages() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let mb = s.upsert_mailbox(&acc.id, "Old", "Old", "Old", MailboxRole::Custom, false).unwrap();
    let (a, _) = s.upsert_message(&acc.id, &rec("7:1:Old", "m1", None, "a", 0), &[(mb.clone(), Some(1))]).unwrap();
    let (b, _) = s.upsert_message(&acc.id, &rec("7:2:Parent/Old", "m2", None, "b", 0), &[(mb.clone(), Some(2))]).unwrap();
    assert_eq!(s.rekey_mailbox_messages(&acc.id, "Old", "New").unwrap(), 1);
    assert_eq!(s.message_ref(&a).unwrap().unwrap().remote_id, "7:1:New");
    assert_eq!(s.message_ref(&b).unwrap().unwrap().remote_id, "7:2:Parent/Old");
}

#[test]
fn paging_with_identical_timestamps() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let mb = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let when = Utc::now();
    for i in 0..7 {
        let mut r = rec(&format!("r{i}"), &format!("m{i}"), None, &format!("s{i}"), 0);
        r.date = when;
        s.upsert_message(&acc.id, &r, &[(mb.clone(), None)]).unwrap();
    }
    // Keyset: page size 2 must still visit all 7 threads exactly once.
    let mut seen = vec![];
    let mut f = ThreadFilter { mailbox_id: Some(mb.clone()), limit: 2, ..Default::default() };
    loop {
        let page = s.list_threads(&f).unwrap();
        if page.is_empty() {
            break;
        }
        let last = page.last().unwrap();
        f.before = Some(last.last_date);
        f.before_id = Some(last.thread_id.clone());
        seen.extend(page.into_iter().map(|t| t.thread_id));
    }
    let mut uniq = seen.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(seen.len(), 7);
    assert_eq!(uniq.len(), 7);
    // Offset paging agrees with the total order and the count.
    let all = s.list_threads(&ThreadFilter { mailbox_id: Some(mb.clone()), limit: 100, ..Default::default() }).unwrap();
    let third = s.list_threads(&ThreadFilter { mailbox_id: Some(mb.clone()), limit: 2, offset: 4, ..Default::default() }).unwrap();
    assert_eq!(third[0].thread_id, all[4].thread_id);
    assert_eq!(s.count_threads(&ThreadFilter { mailbox_id: Some(mb), ..Default::default() }).unwrap(), 7);
}

#[test]
fn unread_ids_by_mailbox_or_role() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let inbox = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let work = s.upsert_mailbox(&acc.id, "Work", "Work", "Work", MailboxRole::Custom, false).unwrap();
    let mut read = rec("3", "m3", None, "read", 2);
    read.flags.seen = true;
    let (a, _) = s.upsert_message(&acc.id, &rec("1", "m1", None, "a", 0), &[(inbox.clone(), None)]).unwrap();
    let (b, _) = s.upsert_message(&acc.id, &rec("2", "m2", None, "b", 1), &[(work.clone(), None)]).unwrap();
    s.upsert_message(&acc.id, &read, &[(inbox.clone(), None)]).unwrap();
    assert_eq!(s.unread_ids(Some(&inbox), None).unwrap(), vec![a]);
    assert_eq!(s.unread_ids(None, Some(MailboxRole::Custom)).unwrap(), vec![b]);
    assert!(s.unread_ids(None, Some(MailboxRole::Trash)).unwrap().is_empty());
}

#[test]
fn kept_threads_stay_in_unread_and_flagged_searches() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let inbox = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let mut read = rec("1", "m1", None, "read", 0);
    read.flags.seen = true;
    s.upsert_message(&acc.id, &read, &[(inbox.clone(), None)]).unwrap();
    s.upsert_message(&acc.id, &rec("2", "m2", None, "unread", 1), &[(inbox.clone(), None)]).unwrap();
    let read_thread = s.list_threads(&ThreadFilter { limit: 10, ..Default::default() }).unwrap().into_iter().find(|t| t.subject == "read").unwrap().thread_id;
    let count = |term: MsgTerm, negate: bool, keep: Vec<String>| s.count_threads(&ThreadFilter { conds: vec![MsgCond { term, negate }], keep, ..Default::default() }).unwrap();
    assert_eq!(count(MsgTerm::Unread, false, vec![]), 1);
    // Just read while open: still listed under is:unread, and not under -is:unread.
    assert_eq!(count(MsgTerm::Unread, false, vec![read_thread.clone()]), 2);
    assert_eq!(count(MsgTerm::Unread, true, vec![]), 1);
    assert_eq!(count(MsgTerm::Unread, true, vec![read_thread.clone()]), 1);
    assert_eq!(count(MsgTerm::Flagged, false, vec![read_thread.clone()]), 1);
    // Other terms still apply to a kept thread.
    let conds = vec![MsgCond::new(MsgTerm::Unread), MsgCond::new(MsgTerm::Subject("nothing".into()))];
    assert_eq!(s.count_threads(&ThreadFilter { conds, keep: vec![read_thread], ..Default::default() }).unwrap(), 0);
}

#[test]
fn with_search_and_person_summary() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let mb = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let mut from_bob = rec("1", "m1", None, "from bob", 0);
    from_bob.from = Some(Address { name: Some("Bob Smith".into()), email: "Bob@X.test".into() });
    from_bob.attachments = vec![Attachment { id: "1".into(), filename: "a.pdf".into(), mime_type: "application/pdf".into(), size: 1, inline: false, content_id: None, risky: false }];
    let mut to_bob = rec("2", "m2", None, "to bob at work", 1);
    to_bob.from = Some(Address::new("a@x.test"));
    to_bob.cc = vec![Address::new("bob@work.test")];
    // A look-alike address must not match exactly.
    let mut other = rec("3", "m3", None, "jimbob", 2);
    other.from = Some(Address::new("jimbob@x.test"));
    other.to = vec![Address::new("xbob@work.test")];
    let sent = s.upsert_mailbox(&acc.id, "Sent", "Sent", "Sent", MailboxRole::Sent, false).unwrap();
    for (r, m) in [(&from_bob, &mb), (&to_bob, &sent), (&other, &mb)] {
        s.upsert_message(&acc.id, r, &[(m.clone(), None)]).unwrap();
    }
    let count = |term: MsgTerm, negate: bool| s.count_threads(&ThreadFilter { conds: vec![MsgCond { term, negate }], ..Default::default() }).unwrap();
    let list = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(count(MsgTerm::With(list(&["bob@x.test"])), false), 1);
    assert_eq!(count(MsgTerm::With(list(&["bob@x.test", "bob@work.test"])), false), 2);
    assert_eq!(count(MsgTerm::With(list(&["bob"])), false), 3);
    assert_eq!(count(MsgTerm::From(list(&["bob@x.test"])), false), 1);
    assert_eq!(count(MsgTerm::From(list(&["bob@x.test"])), true), 2);
    assert_eq!(count(MsgTerm::From(vec![]), false), 3);

    let p = s.person_summary(&["bob@x.test".into(), "BOB@work.test".into()]).unwrap();
    assert_eq!((p.received, p.sent, p.attachments), (1, 1, 1));
    assert_eq!(p.name.as_deref(), Some("Bob Smith"));
    assert_eq!(p.addresses[1].email, "bob@work.test");
    assert!(p.first_date.unwrap() < p.last_date.unwrap());
}

#[test]
fn a_huge_references_header_is_cut_down_and_still_threads() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let mb = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let (parent, _) = s.upsert_message(&acc.id, &rec("1", "m1", None, "hi", 0), &[(mb.clone(), Some(1))]).unwrap();
    // 40,000 ids (over SQLite's bound-variable limit), the parent last.
    let mut r = rec("2", "m2", Some("m1"), "Re: hi", 1);
    r.references = (0..40_000).map(|i| format!("junk{i}@x.test")).chain(["m1".to_string()]).collect();
    let (child, _) = s.upsert_message(&acc.id, &r, &[(mb.clone(), Some(2))]).unwrap();
    assert_eq!(s.thread_of(&child).unwrap(), s.thread_of(&parent).unwrap());
    let stored = s.message_row(&child).unwrap().unwrap().references;
    assert_eq!(stored.len(), messages::MAX_REFERENCES);
    assert_eq!(stored.last().map(String::as_str), Some("m1"));
    let refs: i64 = s.r(|c| Ok(c.query_row("SELECT COUNT(*) FROM message_refs WHERE message_id=?", [&child], |r| r.get(0))?)).unwrap();
    assert_eq!(refs, messages::MAX_REFERENCES as i64);
}

#[test]
fn a_message_naming_two_threads_joins_one_and_merges_neither() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let mb = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let (a, _) = s.upsert_message(&acc.id, &rec("1", "m1", None, "bank", 0), &[(mb.clone(), Some(1))]).unwrap();
    let (b, _) = s.upsert_message(&acc.id, &rec("2", "m2", None, "boss", 1), &[(mb.clone(), Some(2))]).unwrap();
    let mut r = rec("3", "m3", Some("m1"), "Re: both", 2);
    r.references = vec!["m1".into(), "m2".into()];
    let (c, _) = s.upsert_message(&acc.id, &r, &[(mb.clone(), Some(3))]).unwrap();
    let (ta, tb) = (s.thread_of(&a).unwrap().unwrap(), s.thread_of(&b).unwrap().unwrap());
    assert_ne!(ta, tb);
    // The most recent of the messages it names.
    assert_eq!(s.thread_of(&c).unwrap().unwrap(), tb);
    assert_eq!(s.get_thread_summary(&ta).unwrap().unwrap().message_count, 1);

    // Replies that arrived before their parent are still brought together.
    let (r1, _) = s.upsert_message(&acc.id, &rec("4", "m5", Some("m4"), "Re: plan", 4), &[(mb.clone(), Some(4))]).unwrap();
    let (r2, _) = s.upsert_message(&acc.id, &rec("5", "m6", Some("m4"), "Re: plan", 5), &[(mb.clone(), Some(5))]).unwrap();
    let (p, _) = s.upsert_message(&acc.id, &rec("6", "m4", None, "plan", 3), &[(mb.clone(), Some(6))]).unwrap();
    let t = s.thread_of(&p).unwrap();
    assert!(t == s.thread_of(&r1).unwrap() && t == s.thread_of(&r2).unwrap());
}

#[test]
fn a_reused_message_id_from_someone_else_is_not_a_copy() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let inbox = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let trash = s.upsert_mailbox(&acc.id, "Trash", "Trash", "Trash", MailboxRole::Trash, false).unwrap();
    let (real, _) = s.upsert_message(&acc.id, &rec("1", "m1", None, "invoice", 0), &[(inbox.clone(), Some(1))]).unwrap();
    // The server's own copy elsewhere.
    let (copy, _) = s.upsert_message(&acc.id, &rec("2", "m1", None, "invoice", 0), &[(trash, Some(1))]).unwrap();
    // A forgery reusing the Message-ID, from another sender or with other text.
    let mut forged = rec("3", "m1", None, "invoice", 1);
    forged.from = Some(Address::new("mallory@evil.test"));
    let (f1, _) = s.upsert_message(&acc.id, &forged, &[(inbox.clone(), Some(2))]).unwrap();
    let mut forged = rec("4", "m1", None, "pay here instead", 1);
    forged.from = Some(Address::new("BOB@x.test"));
    let (f2, _) = s.upsert_message(&acc.id, &forged, &[(inbox, Some(3))]).unwrap();
    assert_eq!(s.message_copies(&real).unwrap(), vec![copy.clone()]);
    assert!(s.message_copies(&f1).unwrap().is_empty() && s.message_copies(&f2).unwrap().is_empty());
    let t = s.get_thread_summary(&s.thread_of(&real).unwrap().unwrap()).unwrap().unwrap();
    assert_eq!(t.message_count, 3, "the real message once, and each forgery");
}

#[test]
fn only_sent_folder_mail_makes_correspondents() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "me@x.test".into(), display_name: "Me".into() }).unwrap();
    let sent = s.upsert_mailbox(&acc.id, "Sent", "Sent", "Sent", MailboxRole::Sent, false).unwrap();
    let junk = s.upsert_mailbox(&acc.id, "Junk", "Junk", "Junk", MailboxRole::Junk, false).unwrap();
    let inbox = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let mine = |rid: &str, to: &str| {
        let mut r = rec(rid, rid, None, "hello", 0);
        r.from = Some(Address::new("Me@x.test"));
        r.to = vec![Address::new(to)];
        r
    };
    s.upsert_message(&acc.id, &mine("1", "bob@x.test"), &[(sent, Some(1))]).unwrap();
    // Forged From: me, landing in Junk or the inbox.
    s.upsert_message(&acc.id, &mine("2", "mallory@evil.test"), &[(junk, Some(1))]).unwrap();
    s.upsert_message(&acc.id, &mine("3", "eve@evil.test"), &[(inbox, Some(1))]).unwrap();
    let evidence: Vec<String> = s.correspondence_evidence().unwrap().into_iter().map(|e| e.0).collect();
    let known: Vec<String> = s.correspondents().unwrap().into_iter().map(|e| e.0).collect();
    for list in [&evidence, &known] {
        assert!(list.contains(&"bob@x.test".to_string()));
        assert!(!list.iter().any(|e| e.ends_with("@evil.test")), "{list:?}");
    }
    assert_eq!(s.person_summary(&["mallory@evil.test".into()]).unwrap().sent, 0);
}

#[test]
fn deleted_messages_free_their_stored_copies() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let mb = s.upsert_mailbox(&acc.id, "INBOX", "Inbox", "INBOX", MailboxRole::Inbox, false).unwrap();
    let other = s.upsert_mailbox(&acc.id, "Other", "Other", "Other", MailboxRole::Custom, false).unwrap();
    let with_blob = |rid: &str, mid: &str| MessageRecord { blob_hash: Some(format!("h{rid}")), ..rec(rid, mid, None, "x", 0) };
    let (a, _) = s.upsert_message(&acc.id, &with_blob("1", "m1"), &[(mb.clone(), Some(1))]).unwrap();
    let (b, _) = s.upsert_message(&acc.id, &with_blob("2", "m2"), &[(mb.clone(), Some(2)), (other.clone(), Some(1))]).unwrap();
    s.upsert_message(&acc.id, &with_blob("3", "m3"), &[(other.clone(), Some(2))]).unwrap();
    s.upsert_message(&acc.id, &with_blob("4", "m4"), &[(mb.clone(), Some(3))]).unwrap();
    s.delete_message(&a).unwrap();
    assert_eq!(s.take_freed_blobs(), vec!["h1"]);
    // Still in another mailbox: kept.
    s.remove_from_mailbox(&b, &mb).unwrap();
    assert!(s.take_freed_blobs().is_empty());
    s.remove_from_mailbox(&b, &other).unwrap();
    assert_eq!(s.take_freed_blobs(), vec!["h2"]);
    s.remove_mailboxes(&acc.id, std::slice::from_ref(&other)).unwrap();
    assert_eq!(s.take_freed_blobs(), vec!["h3"]);
    s.delete_account(&acc.id).unwrap();
    assert_eq!(s.take_freed_blobs(), vec!["h4"]);
    assert!(!s.blob_in_use("h4").unwrap());
}

#[test]
fn data_errors_are_told_apart_from_database_failures() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE t (x TEXT UNIQUE)").unwrap();
    c.execute("INSERT INTO t VALUES ('a')", []).unwrap();
    let dup = anyhow::Error::from(c.execute("INSERT INTO t VALUES ('a')", []).unwrap_err());
    assert!(is_data_error(&dup));
    let many = vec!["?"; 40_000].join(",");
    let too_many = anyhow::Error::from(c.prepare(&format!("SELECT 1 WHERE 1 IN ({many})")).unwrap_err());
    assert!(is_data_error(&too_many), "{too_many}");
    let busy = anyhow::Error::from(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY), None)).context("upsert");
    assert!(!is_data_error(&busy));
    assert!(!is_data_error(&anyhow!("store poisoned")));
}

#[test]
fn sync_leaves_messages_with_queued_changes_alone() {
    let s = Store::open_in_memory().unwrap();
    let acc = s.insert_account(&AccountConfig::Gmail { email: "a@x.test".into(), display_name: "A".into() }).unwrap();
    let junk = s.upsert_mailbox(&acc.id, "SPAM", "Spam", "SPAM", MailboxRole::Junk, false).unwrap();
    let trash = s.upsert_mailbox(&acc.id, "TRASH", "Trash", "TRASH", MailboxRole::Trash, false).unwrap();
    let (a, _) = s.upsert_message(&acc.id, &rec("1", "m1", None, "spam", 0), &[(junk.clone(), None)]).unwrap();
    // Deleted locally; the move hasn't reached the server.
    s.set_memberships(&a, &[(trash.clone(), None)]).unwrap();
    let r = s.message_ref(&a).unwrap().unwrap();
    let op = s.enqueue_op(&acc.id, "labels", &serde_json::json!({ "refs": [r] }), "user").unwrap();
    // A sync that read the server before the move doesn't put it back in Spam.
    let mut stale = rec("1", "m1", None, "spam", 0);
    stale.flags.flagged = true;
    s.upsert_message(&acc.id, &stale, &[(junk.clone(), None)]).unwrap();
    assert_eq!(s.memberships(&a).unwrap(), vec![(trash.clone(), None)]);
    assert!(!s.message_ref(&a).unwrap().unwrap().flags.flagged);
    // Once the server has it, sync is in charge again.
    s.op_done(&op).unwrap();
    s.upsert_message(&acc.id, &stale, &[(junk.clone(), None)]).unwrap();
    assert_eq!(s.memberships(&a).unwrap(), vec![(junk, None)]);
    // A message being deleted for good isn't stored again meanwhile.
    let r = s.message_ref(&a).unwrap().unwrap();
    s.delete_message(&a).unwrap();
    s.enqueue_op(&acc.id, "expunge", &serde_json::json!({ "refs": [r] }), "user").unwrap();
    assert_eq!(s.upsert_message(&acc.id, &stale, &[(trash, None)]).unwrap(), (String::new(), false));
    assert!(s.message_id_by_remote(&acc.id, "1").unwrap().is_none());
}
