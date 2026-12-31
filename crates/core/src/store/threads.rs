//! Threads: listing, filtering and recomputing.

use super::*;

impl Store {
    pub fn recompute_thread(&self, thread_id: &str) -> Result<()> {
        self.w(|c| {
            let mut s = c.prepare(
                "SELECT id, account_id, subject, date, seen, flagged, has_attachments, snippet, from_name, from_email, to_json, message_id_hdr, draft
                 FROM messages WHERE thread_id=? ORDER BY date",
            )?;
            struct M {
                id: String,
                account: String,
                subject: String,
                date: i64,
                seen: bool,
                flagged: bool,
                att: bool,
                snippet: String,
                from: Option<Address>,
                to: Vec<Address>,
                mid: Option<String>,
            }
            let rows: Vec<M> = s
                .query_map([thread_id], |r| {
                    let fe: Option<String> = r.get(9)?;
                    Ok(M {
                        id: r.get(0)?,
                        account: r.get(1)?,
                        subject: r.get(2)?,
                        date: r.get(3)?,
                        seen: r.get(4)?,
                        flagged: r.get(5)?,
                        att: r.get(6)?,
                        snippet: r.get(7)?,
                        from: fe.map(|e| Address { name: r.get(8).ok().flatten(), email: e }),
                        to: from_json(&r.get::<_, String>(10)?),
                        mid: r.get(11)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(s);
            if rows.is_empty() {
                c.execute("DELETE FROM threads WHERE id=?", [thread_id])?;
                return Ok(());
            }
            // Count copies of one message (the same Message-ID in several folders) once.
            let mut seen: HashMap<&str, Vec<&M>> = HashMap::new();
            let mut unique: Vec<&M> = vec![];
            for m in &rows {
                if let Some(mid) = m.mid.as_deref() {
                    let kept = seen.entry(mid).or_default();
                    let from = m.from.as_ref().map(|a| a.email.as_str());
                    if kept.iter().any(|k| super::message_reads::is_copy(k.from.as_ref().map(|a| a.email.as_str()), &k.snippet, from, &m.snippet)) {
                        continue;
                    }
                    kept.push(m);
                }
                unique.push(m);
            }
            let last = rows.last().unwrap();
            let first = &rows[0];
            let mut participants: Vec<Address> = vec![];
            for m in &unique {
                if let Some(f) = &m.from
                    && !participants.iter().any(|p| p.email.eq_ignore_ascii_case(&f.email)) {
                        participants.push(f.clone());
                    }
            }
            if participants.is_empty() {
                participants = first.to.clone();
            }
            let subject = if first.subject.is_empty() { last.subject.clone() } else { first.subject.clone() };
            c.execute(
                "INSERT INTO threads (id, account_id, subject, last_date, message_count, unread_count, flagged, has_attachments, snippet, latest_message_id, participants_json)
                 VALUES (?,?,?,?,?,?,?,?,?,?,?)
                 ON CONFLICT(id) DO UPDATE SET subject=excluded.subject, last_date=excluded.last_date, message_count=excluded.message_count,
                   unread_count=excluded.unread_count, flagged=excluded.flagged, has_attachments=excluded.has_attachments,
                   snippet=excluded.snippet, latest_message_id=excluded.latest_message_id, participants_json=excluded.participants_json",
                params![
                    thread_id,
                    last.account,
                    subject,
                    last.date,
                    unique.len() as i64,
                    unique.iter().filter(|m| !m.seen).count() as i64,
                    rows.iter().any(|m| m.flagged),
                    rows.iter().any(|m| m.att),
                    last.snippet,
                    last.id,
                    to_json(&participants)
                ],
            )?;
            Ok(())
        })
    }

    fn thread_row(r: &Row) -> rusqlite::Result<ThreadSummary> {
        Ok(ThreadSummary {
            thread_id: r.get("id")?,
            account_id: r.get("account_id")?,
            subject: r.get("subject")?,
            participants: from_json(&r.get::<_, String>("participants_json")?),
            last_date: ms_to_dt(r.get("last_date")?),
            message_count: r.get("message_count")?,
            unread_count: r.get("unread_count")?,
            flagged: r.get("flagged")?,
            has_attachments: r.get("has_attachments")?,
            snippet: r.get("snippet")?,
            mailbox_ids: vec![],
            latest_message_id: r.get("latest_message_id")?,
            favorite: false,
        })
    }

    /// What the threads table doesn't hold: the thread's mailboxes, and
    /// whether a favorite sender wrote any of it.
    fn fill_thread_extras(c: &Connection, t: &mut ThreadSummary) -> Result<()> {
        let mut ms = c.prepare_cached(
            "SELECT DISTINCT mm.mailbox_id FROM messages m JOIN message_mailboxes mm ON mm.message_id=m.id WHERE m.thread_id=?",
        )?;
        t.mailbox_ids = ms.query_map([&t.thread_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        let mut fav = c.prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM messages m JOIN favorite_senders fs ON fs.email=lower(m.from_email) WHERE m.thread_id=?)",
        )?;
        t.favorite = fav.query_row([&t.thread_id], |r| r.get(0))?;
        Ok(())
    }

    /// WHERE clause + params for a thread filter (excluding paging). `None`
    /// means the filter can match nothing.
    fn thread_where(c: &Connection, f: &ThreadFilter) -> Result<Option<(Vec<String>, Vec<rusqlite::types::Value>)>> {
        let mut where_: Vec<String> = vec![];
        let mut p: Vec<rusqlite::types::Value> = vec![];
        use rusqlite::types::Value as V;
        let mut msg_conds: Vec<String> = vec![];
        // Small mailboxes: drive from the membership index (avoids scanning
        // every thread). Large ones: walk threads newest-first and stop early.
        let total_threads: i64 = c.query_row("SELECT COUNT(*) FROM threads", [], |r| r.get(0))?;
        let size: i64 = match (&f.mailbox_id, f.role) {
            (Some(mb), _) => c.query_row("SELECT total FROM mailboxes WHERE id=?", [mb], |r| r.get(0)).unwrap_or(0),
            (None, Some(role)) => c.query_row("SELECT COALESCE(SUM(total),0) FROM mailboxes WHERE role=?", [role_str(role)], |r| r.get(0)).unwrap_or(0),
            _ => 0,
        };
        let sparse = size * 10 < total_threads;
        // Clauses (and their params) that precede the message-level EXISTS.
        let mut pre_where: Vec<String> = vec![];
        let mut pre_p: Vec<rusqlite::types::Value> = vec![];
        if let Some(mb) = &f.mailbox_id {
            if sparse {
                pre_where.push("t.id IN (SELECT m2.thread_id FROM message_mailboxes mm2 JOIN messages m2 ON m2.id=mm2.message_id WHERE mm2.mailbox_id=?)".into());
                pre_p.push(V::Text(mb.clone()));
            }
            // When Trash is left out, the message in the mailbox has to be the
            // one that isn't in Trash, not another in its conversation.
            if !sparse || f.exclude_trash_junk {
                msg_conds.push("EXISTS (SELECT 1 FROM message_mailboxes mm WHERE mm.message_id=m.id AND mm.mailbox_id=?)".into());
                p.push(V::Text(mb.clone()));
            }
        }
        if let Some(role) = f.role {
            if sparse {
                pre_where.push("t.id IN (SELECT m2.thread_id FROM message_mailboxes mm2 JOIN messages m2 ON m2.id=mm2.message_id WHERE mm2.mailbox_id IN (SELECT id FROM mailboxes WHERE role=?))".into());
                pre_p.push(V::Text(role_str(role).into()));
            }
            if !sparse || f.exclude_trash_junk {
                msg_conds.push("EXISTS (SELECT 1 FROM message_mailboxes mm JOIN mailboxes mb ON mb.id=mm.mailbox_id WHERE mm.message_id=m.id AND mb.role=?)".into());
                p.push(V::Text(role_str(role).into()));
            }
        }
        if f.exclude_trash_junk {
            msg_conds.push("NOT EXISTS (SELECT 1 FROM message_mailboxes mm JOIN mailboxes mb ON mb.id=mm.mailbox_id WHERE mm.message_id=m.id AND mb.role IN ('trash','junk'))".into());
        }
        if let Some(a) = &f.account_ids {
            // On the thread, not the message: inside the EXISTS, SQLite picks
            // the account index over messages_thread and scans the account's
            // whole mailbox once per thread (seconds on a real account).
            let ph = vec!["?"; a.len()].join(",");
            pre_where.push(format!("t.account_id IN ({ph})"));
            for x in a {
                pre_p.push(V::Text(x.clone()));
            }
        }
        if let Some(d) = f.after {
            msg_conds.push("m.date>=?".into());
            p.push(V::Integer(d.timestamp_millis()));
        }
        // Negated terms and `has_unread` are about the whole thread, but only
        // the messages this filter may show: nothing outside an agent's date
        // limit, and no copy in Trash when those are left out.
        let mut scope = String::new();
        let mut scope_p: Vec<V> = vec![];
        if f.exclude_trash_junk {
            scope.push_str(" AND NOT EXISTS (SELECT 1 FROM message_mailboxes mm JOIN mailboxes mb ON mb.id=mm.mailbox_id WHERE mm.message_id=m.id AND mb.role IN ('trash','junk'))");
        }
        if let Some(d) = f.after {
            scope.push_str(" AND m.date>=?");
            scope_p.push(V::Integer(d.timestamp_millis()));
        }
        let mut thread_where: Vec<String> = vec![];
        let mut thread_p: Vec<V> = vec![];
        if f.has_unread {
            thread_where.push(format!("EXISTS (SELECT 1 FROM messages m WHERE m.thread_id=t.id{scope} AND m.seen=0)"));
            thread_p.extend(scope_p.iter().cloned());
        }
        let mut probed = false;
        for cond in &f.conds {
            if cond.negate {
                thread_p.extend(scope_p.iter().cloned());
                let sql = Self::cond_sql(f, &cond.term, true, &mut thread_p);
                thread_where.push(format!("NOT EXISTS (SELECT 1 FROM messages m WHERE m.thread_id=t.id{scope} AND {sql})"));
                continue;
            }
            if let (MsgTerm::Text(q), false) = (&cond.term, probed) {
                // Selective text (few matches): start from the text index. Broad text:
                // walk threads newest-first and stop early. Either way the text and the
                // other filters must hold for the same message.
                probed = true;
                let probe: i64 = c.query_row(
                    "SELECT COUNT(*) FROM (SELECT rowid FROM message_fts WHERE message_fts MATCH ? LIMIT 5001)",
                    [q],
                    |r| r.get(0),
                )?;
                if probe == 0 {
                    return Ok(None);
                }
                if probe <= 5000 {
                    pre_where.push("t.id IN (SELECT m3.thread_id FROM messages m3 WHERE m3.rowid IN (SELECT rowid FROM message_fts WHERE message_fts MATCH ?))".into());
                    pre_p.push(V::Text(q.clone()));
                }
            }
            msg_conds.push(Self::cond_sql(f, &cond.term, false, &mut p));
        }
        if let Some(ids) = &f.message_ids {
            if ids.is_empty() {
                return Ok(None);
            }
            let ph = vec!["?"; ids.len()].join(",");
            msg_conds.push(format!("m.id IN ({ph})"));
            for x in ids {
                p.push(V::Text(x.clone()));
            }
        }
        if !msg_conds.is_empty() {
            where_.push(format!("EXISTS (SELECT 1 FROM messages m WHERE m.thread_id=t.id AND {})", msg_conds.join(" AND ")));
        }
        pre_where.append(&mut where_);
        pre_p.append(&mut p);
        pre_where.append(&mut thread_where);
        pre_p.append(&mut thread_p);
        Ok(Some((pre_where, pre_p)))
    }

    /// A search term's SQL, except that `is:unread` and `is:flagged` hold for
    /// the filter's kept threads whatever their state (the thread the user is
    /// reading stays in an unread view).
    fn cond_sql(f: &ThreadFilter, term: &MsgTerm, negate: bool, p: &mut Vec<rusqlite::types::Value>) -> String {
        let sql = Self::term_sql(term, p);
        if f.keep.is_empty() || !matches!(term, MsgTerm::Unread | MsgTerm::Flagged) {
            return sql;
        }
        let ph = vec!["?"; f.keep.len()].join(",");
        p.extend(f.keep.iter().map(|id| rusqlite::types::Value::Text(id.clone())));
        // A negated term is wrapped in NOT EXISTS, so a kept thread must never match it.
        if negate { format!("({sql} AND m.thread_id NOT IN ({ph}))") } else { format!("({sql} OR m.thread_id IN ({ph}))") }
    }

    /// List threads newest first. Paging is either keyset (`before` +
    /// `before_id`, stable when threads share a timestamp) or by `offset` (random
    /// access for the windowed list UI).
    pub fn list_threads(&self, f: &ThreadFilter) -> Result<Vec<ThreadSummary>> {
        use rusqlite::types::Value as V;
        self.r(|c| {
            let Some((mut where_, mut p)) = Self::thread_where(c, f)? else { return Ok(vec![]) };
            if let Some(b) = f.before {
                match &f.before_id {
                    Some(id) => {
                        where_.push("(t.last_date<? OR (t.last_date=? AND t.id<?))".into());
                        p.push(V::Integer(b.timestamp_millis()));
                        p.push(V::Integer(b.timestamp_millis()));
                        p.push(V::Text(id.clone()));
                    }
                    None => {
                        where_.push("t.last_date<?".into());
                        p.push(V::Integer(b.timestamp_millis()));
                    }
                }
            }
            let sql = format!(
                "SELECT t.* FROM threads t {} ORDER BY t.last_date DESC, t.id DESC LIMIT ? OFFSET ?",
                if where_.is_empty() { String::new() } else { format!("WHERE {}", where_.join(" AND ")) }
            );
            p.push(V::Integer(f.limit as i64));
            p.push(V::Integer(f.offset as i64));
            let mut s = c.prepare(&sql)?;
            let mut rows = s.query_map(params_from_iter(p.iter()), Self::thread_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
            for t in rows.iter_mut() {
                Self::fill_thread_extras(c, t)?;
            }
            Ok(rows)
        })
    }

    /// Number of threads a filter matches (ignores paging).
    pub fn count_threads(&self, f: &ThreadFilter) -> Result<u32> {
        self.r(|c| {
            let Some((where_, p)) = Self::thread_where(c, f)? else { return Ok(0) };
            let sql = format!(
                "SELECT COUNT(*) FROM threads t {}",
                if where_.is_empty() { String::new() } else { format!("WHERE {}", where_.join(" AND ")) }
            );
            Ok(c.query_row(&sql, params_from_iter(p.iter()), |r| r.get(0))?)
        })
    }

    /// Unread messages in every conversation the filter matches (ignores paging).
    pub fn unread_ids_in_threads(&self, f: &ThreadFilter) -> Result<Vec<String>> {
        self.r(|c| {
            let Some((where_, p)) = Self::thread_where(c, f)? else { return Ok(vec![]) };
            let sql = format!(
                "SELECT m.id FROM messages m WHERE m.seen=0 AND m.thread_id IN (SELECT t.id FROM threads t {})",
                if where_.is_empty() { String::new() } else { format!("WHERE {}", where_.join(" AND ")) }
            );
            let mut s = c.prepare(&sql)?;
            let rows = s.query_map(params_from_iter(p.iter()), |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            Ok(rows)
        })
    }

    /// Which of these threads have a draft in Trash.
    pub fn threads_with_trashed_drafts(&self, thread_ids: &[String]) -> Result<HashSet<String>> {
        self.r(|c| {
            let mut s = c.prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM messages m JOIN message_mailboxes mm ON mm.message_id=m.id JOIN mailboxes mb ON mb.id=mm.mailbox_id
                 WHERE m.thread_id=? AND m.draft=1 AND mb.role='trash')",
            )?;
            let mut out = HashSet::new();
            for t in thread_ids {
                if s.query_row([t], |r| r.get(0))? {
                    out.insert(t.clone());
                }
            }
            Ok(out)
        })
    }

    pub fn get_thread_summary(&self, id: &str) -> Result<Option<ThreadSummary>> {
        self.r(|c| {
            let Some(mut t) = c.query_row("SELECT * FROM threads WHERE id=?", [id], Self::thread_row).optional()? else { return Ok(None) };
            Self::fill_thread_extras(c, &mut t)?;
            Ok(Some(t))
        })
    }

    pub fn mirror_path(&self, thread_id: &str) -> Result<Option<String>> {
        self.r(|c| Ok(c.query_row("SELECT path FROM mirror_paths WHERE thread_id=?", [thread_id], |r| r.get(0)).optional()?))
    }

    pub fn set_mirror_path(&self, thread_id: &str, path: Option<&str>) -> Result<()> {
        self.w(|c| {
            match path {
                Some(p) => c.execute(
                    "INSERT INTO mirror_paths (thread_id, path) VALUES (?,?) ON CONFLICT(thread_id) DO UPDATE SET path=excluded.path",
                    params![thread_id, p],
                )?,
                None => c.execute("DELETE FROM mirror_paths WHERE thread_id=?", [thread_id])?,
            };
            Ok(())
        })
    }

    /// Every thread the AI folder says it has written, with its folder.
    pub fn mirror_paths(&self) -> Result<Vec<(String, String)>> {
        self.r(|c| {
            let mut s = c.prepare("SELECT thread_id, path FROM mirror_paths")?;
            let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Written threads with a message dated before `before_ms`: the AI
    /// folder's date limit has moved past part or all of them.
    pub fn mirrored_threads_before(&self, before_ms: i64) -> Result<Vec<String>> {
        self.r(|c| {
            let mut s = c.prepare("SELECT p.thread_id FROM mirror_paths p WHERE (SELECT min(m.date) FROM messages m WHERE m.thread_id=p.thread_id) < ?")?;
            let rows = s.query_map([before_ms], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Mirror entries whose thread no longer exists.
    pub fn orphan_mirror_paths(&self) -> Result<Vec<(String, String)>> {
        self.r(|c| {
            let mut s = c.prepare("SELECT thread_id, path FROM mirror_paths WHERE thread_id NOT IN (SELECT id FROM threads)")?;
            let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }
}
