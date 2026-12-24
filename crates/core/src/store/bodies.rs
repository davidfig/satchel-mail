//! Stored message copies: which messages have one, how much disk they take,
//! and freeing the oldest when an account is over its storage limit.

use super::*;

/// A stored copy of a message, as written by [`Store::set_blob`].
pub struct StoredBlob<'a> {
    pub hash: &'a str,
    /// Bytes on disk.
    pub size: u64,
    /// Leaves out attachment contents.
    pub partial: bool,
    pub snippet: &'a str,
    /// From the full message, so sizes are right even when `partial`.
    pub attachments: &'a [Attachment],
}

/// (message id, authserv-id if read yet, blob hash).
pub type AuthServRow = (String, Option<String>, Option<String>);

impl Store {
    pub fn set_blob(&self, message_id: &str, b: &StoredBlob) -> Result<()> {
        self.w(|c| {
            c.execute(
                "UPDATE messages SET blob_hash=?, partial=?, blob_size=?, snippet=CASE WHEN ?='' THEN snippet ELSE ? END,
                   attachments_json=?, has_attachments=?, indexed=0, mirrored=0 WHERE id=?",
                params![b.hash, b.partial, b.size as i64, b.snippet, b.snippet, to_json(&b.attachments), b.attachments.iter().any(|a| !a.inline), message_id],
            )?;
            Ok(())
        })?;
        if let Some(t) = self.thread_of(message_id)? {
            self.recompute_thread(&t)?;
        }
        Ok(())
    }

    /// Messages whose snippet may hold a literal HTML character reference
    /// (those with a stored copy) or HTML markup, as (id, snippet, blob hash).
    pub fn snippets_to_repair(&self) -> Result<Vec<(String, String, Option<String>)>> {
        self.r(|c| {
            let rows = c
                .prepare("SELECT id, snippet, blob_hash FROM messages WHERE (blob_hash IS NOT NULL AND snippet LIKE '%&%;%') OR ltrim(snippet) LIKE '<%'")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    pub fn set_snippet(&self, message_id: &str, snippet: &str) -> Result<()> {
        self.w(|c| {
            c.execute("UPDATE messages SET snippet=?, version=version+1, mirrored=0 WHERE id=?", params![snippet, message_id])?;
            Ok(())
        })?;
        if let Some(t) = self.thread_of(message_id)? {
            self.recompute_thread(&t)?;
        }
        Ok(())
    }

    /// Messages with a stored copy whose id sorts after `after`, in id
    /// order, as (id, blob hash, snippet).
    pub fn messages_with_body(&self, after: &str, limit: u32) -> Result<Vec<(String, String, String)>> {
        self.r(|c| {
            let mut s = c.prepare("SELECT id, blob_hash, snippet FROM messages WHERE id>? AND blob_hash IS NOT NULL ORDER BY id LIMIT ?")?;
            let rows = s.query_map(params![after, limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// A message's stored copy now reads differently: set its snippet (if
    /// there is one), and index it and write it to the AI folder again.
    pub fn body_reread(&self, message_id: &str, snippet: Option<&str>) -> Result<()> {
        self.w(|c| {
            c.execute(
                "UPDATE messages SET snippet=COALESCE(?, snippet), version=version+1, indexed=0, mirrored=0 WHERE id=?",
                params![snippet, message_id],
            )?;
            Ok(())
        })?;
        if let Some(t) = self.thread_of(message_id)? {
            self.recompute_thread(&t)?;
        }
        Ok(())
    }

    /// Messages with a stored copy and an inline part whose id sorts after
    /// `after`, in id order, as (id, blob hash, attachments).
    pub fn messages_with_inline(&self, after: &str, limit: u32) -> Result<Vec<(String, String, Vec<Attachment>)>> {
        self.r(|c| {
            let mut s = c.prepare("SELECT id, blob_hash, attachments_json FROM messages WHERE id>? AND blob_hash IS NOT NULL AND attachments_json LIKE '%\"inline\":true%' ORDER BY id LIMIT ?")?;
            let rows = s
                .query_map(params![after, limit], |r| Ok((r.get(0)?, r.get(1)?, from_json(&r.get::<_, String>(2)?))))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Correct a message's attachment list, and write it to the AI folder again.
    pub fn set_attachments(&self, message_id: &str, attachments: &[Attachment]) -> Result<()> {
        self.w(|c| {
            c.execute(
                "UPDATE messages SET attachments_json=?, has_attachments=?, version=version+1, mirrored=0 WHERE id=?",
                params![to_json(&attachments), attachments.iter().any(|a| !a.inline), message_id],
            )?;
            Ok(())
        })?;
        if let Some(t) = self.thread_of(message_id)? {
            self.recompute_thread(&t)?;
        }
        Ok(())
    }

    /// How many messages have no stored copy (dated from `since`, if given).
    pub fn count_without_body(&self, account_id: &str, since: Option<DateTime<Utc>>) -> Result<u64> {
        self.r(|c| {
            let n: i64 = c.query_row(
                "SELECT COUNT(*) FROM messages WHERE account_id=? AND blob_hash IS NULL AND date>=?",
                params![account_id, since.map_or(i64::MIN, |d| d.timestamp_millis())],
                |r| r.get(0),
            )?;
            Ok(n.max(0) as u64)
        })
    }

    /// Messages with no stored copy, newest first, as (id, date, server size).
    pub fn messages_without_body(&self, account_id: &str, since: Option<DateTime<Utc>>, limit: u32) -> Result<Vec<(String, DateTime<Utc>, u64)>> {
        self.r(|c| {
            let mut s = c.prepare("SELECT id, date, size FROM messages WHERE account_id=? AND blob_hash IS NULL AND date>=? ORDER BY date DESC LIMIT ?")?;
            let rows = s
                .query_map(params![account_id, since.map_or(i64::MIN, |d| d.timestamp_millis()), limit], |r| {
                    Ok((r.get(0)?, Utc.timestamp_millis_opt(r.get(1)?).single().unwrap_or_default(), r.get::<_, i64>(2)?.max(0) as u64))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Bytes an account's stored copies take on disk.
    pub fn stored_bytes(&self, account_id: &str) -> Result<u64> {
        self.r(|c| {
            let n: i64 = c.query_row(
                "SELECT COALESCE(SUM(CASE WHEN blob_size>0 THEN blob_size ELSE size END), 0) FROM messages WHERE account_id=? AND blob_hash IS NOT NULL",
                [account_id],
                |r| r.get(0),
            )?;
            Ok(n.max(0) as u64)
        })
    }

    /// Record new on-disk sizes for stored copies, as (hash, bytes), for
    /// every message that uses each one.
    pub fn set_blob_sizes(&self, sizes: &[(String, u64)]) -> Result<()> {
        self.w(|c| {
            let tx = c.transaction()?;
            {
                let mut s = tx.prepare("UPDATE messages SET blob_size=? WHERE blob_hash=?")?;
                for (hash, size) in sizes {
                    s.execute(params![*size as i64, hash])?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// The account's oldest message with a stored copy, dated before
    /// `before` if given, as (id, blob hash, bytes).
    pub fn oldest_with_body(&self, account_id: &str, before: Option<DateTime<Utc>>) -> Result<Option<(String, String, u64)>> {
        self.r(|c| {
            Ok(c.query_row(
                "SELECT id, blob_hash, CASE WHEN blob_size>0 THEN blob_size ELSE size END FROM messages
                 WHERE account_id=? AND blob_hash IS NOT NULL AND date<? ORDER BY date LIMIT 1",
                params![account_id, before.map_or(i64::MAX, |d| d.timestamp_millis())],
                |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)?.max(0) as u64)),
            )
            .optional()?)
        })
    }

    /// Forget a message's stored copy. Its search index entry and AI folder
    /// file stay as they are; opening it fetches it again.
    pub fn drop_blob(&self, message_id: &str) -> Result<()> {
        self.w(|c| {
            c.execute("UPDATE messages SET blob_hash=NULL, partial=0, blob_size=0 WHERE id=?", [message_id])?;
            Ok(())
        })
    }

    /// Whether any message still uses this stored copy.
    pub fn blob_in_use(&self, hash: &str) -> Result<bool> {
        self.r(|c| Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE blob_hash=?)", [hash], |r| r.get(0))?))
    }

    /// Every stored copy some message uses.
    pub fn blobs_in_use(&self) -> Result<HashSet<String>> {
        self.r(|c| {
            let mut s = c.prepare("SELECT DISTINCT blob_hash FROM messages WHERE blob_hash IS NOT NULL")?;
            let rows = s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<HashSet<String>>>()?;
            Ok(rows)
        })
    }

    /// Note stored copies that may have lost their last message; the engine
    /// deletes the ones no message uses (see [`Self::take_freed_blobs`]).
    pub fn blobs_freed(&self, hashes: impl IntoIterator<Item = String>) {
        if let Ok(mut f) = self.freed_blobs.lock() {
            f.extend(hashes);
        }
    }

    pub fn take_freed_blobs(&self) -> Vec<String> {
        self.freed_blobs.lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or_default()
    }

    /// Blob hashes of the given messages, read inside a write transaction
    /// just before they are deleted.
    pub(super) fn blob_hashes_tx(tx: &rusqlite::Transaction, sql_where: &str, p: impl rusqlite::Params) -> Result<Vec<String>> {
        let mut s = tx.prepare(&format!("SELECT DISTINCT blob_hash FROM messages WHERE blob_hash IS NOT NULL AND {sql_where}"))?;
        let rows = s.query_map(p, |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(rows)
    }

    /// An account's latest `limit` messages from other people (no drafts,
    /// nothing from `own_email`), newest first, as (id, authserv-id if read
    /// yet, blob hash), for learning which server's Authentication-Results
    /// to trust.
    pub fn recent_auth_servs(&self, account_id: &str, own_email: &str, limit: u32) -> Result<Vec<AuthServRow>> {
        self.r(|c| {
            let mut s = c.prepare(
                "SELECT id, auth_serv, blob_hash FROM messages
                 WHERE account_id=? AND draft=0 AND COALESCE(from_email,'')<>? COLLATE NOCASE ORDER BY date DESC LIMIT ?",
            )?;
            let rows = s.query_map(params![account_id, own_email, limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Record a message's authserv-id ('' for none or unusable).
    pub fn set_auth_serv(&self, message_id: &str, id: &str) -> Result<()> {
        self.w(|c| {
            c.execute("UPDATE messages SET auth_serv=? WHERE id=?", params![id, message_id])?;
            Ok(())
        })
    }

    /// The domains whose DKIM signatures Satchel verified on a message;
    /// None if it hasn't been checked.
    pub fn dkim_pass(&self, message_id: &str) -> Result<Option<Vec<String>>> {
        self.r(|c| {
            let v: Option<Option<String>> = c.query_row("SELECT dkim_pass FROM messages WHERE id=?", [message_id], |r| r.get(0)).optional()?;
            Ok(v.flatten().map(|s| s.split_whitespace().map(String::from).collect()))
        })
    }

    /// Record the domains whose DKIM signatures verified (empty for none).
    pub fn set_dkim_pass(&self, message_id: &str, domains: &[String]) -> Result<()> {
        self.w(|c| {
            c.execute("UPDATE messages SET dkim_pass=? WHERE id=?", params![domains.join(" "), message_id])?;
            Ok(())
        })
    }
}
