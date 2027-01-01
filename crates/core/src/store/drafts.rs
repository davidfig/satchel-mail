//! Local drafts.

use super::*;

/// Cursor key prefix for a draft upload the server hasn't confirmed, followed
/// by the uploaded copy's Message-ID.
const UPLOAD: &str = "draft-upload:";

/// Names a draft's saved contents, so any change to them shows.
pub fn draft_version(d: &Draft) -> String {
    version_of(&to_json(d))
}

fn version_of(json: &str) -> String {
    blake3::hash(json.as_bytes()).to_hex().to_string()
}

/// An unconfirmed upload whose draft is gone.
pub struct LeftoverUpload {
    pub message_id_hdr: String,
    pub started_at: i64,
    /// A sync has brought the copy down, so what to do with it can be decided.
    pub arrived: bool,
    /// The copy, if nothing suggests the user still wants it.
    pub unwanted: Option<String>,
}

impl Store {
    /// Note that a copy of a draft is on its way to the server, until
    /// [`Store::forget_draft_upload`].
    pub fn draft_upload_started(&self, account_id: &str, message_id_hdr: &str, draft_id: &str) -> Result<()> {
        self.set_cursor(account_id, &format!("{UPLOAD}{message_id_hdr}"), &serde_json::json!({ "draft_id": draft_id, "at": now_ms() }).to_string())
    }

    pub fn forget_draft_upload(&self, account_id: &str, message_id_hdr: &str) -> Result<()> {
        self.delete_cursor(account_id, &format!("{UPLOAD}{message_id_hdr}"))
    }

    /// The account's unconfirmed uploads whose draft was deleted or sent. A
    /// copy is recognized by the Message-ID made for that one upload. It's
    /// unwanted only while it's a draft, in Drafts and nowhere else (one
    /// filed in another folder was put there on purpose), and no draft was
    /// opened from it.
    pub fn uploads_without_draft(&self, account_id: &str) -> Result<Vec<LeftoverUpload>> {
        self.r(|c| {
            let mut s = c.prepare(
                "SELECT u.mid, u.at, EXISTS (SELECT 1 FROM messages m WHERE m.account_id=?1 AND m.message_id_hdr=u.mid),
                   (SELECT m.remote_id FROM messages m WHERE m.account_id=?1 AND m.message_id_hdr=u.mid AND m.draft=1
                      AND EXISTS (SELECT 1 FROM message_mailboxes mm WHERE mm.message_id=m.id
                                  AND mm.mailbox_id=(SELECT id FROM mailboxes WHERE account_id=?1 AND role='drafts' ORDER BY length(path) LIMIT 1))
                      AND NOT EXISTS (SELECT 1 FROM message_mailboxes mm JOIN mailboxes mb ON mb.id=mm.mailbox_id WHERE mm.message_id=m.id
                                      AND mb.role<>'all' AND mb.id<>(SELECT id FROM mailboxes WHERE account_id=?1 AND role='drafts' ORDER BY length(path) LIMIT 1))
                      AND NOT EXISTS (SELECT 1 FROM sync_cursors k JOIN drafts d ON k.key='draft:'||d.id WHERE k.account_id=?1 AND k.value=m.remote_id)
                    LIMIT 1)
                 FROM (SELECT substr(key, length(?2)+1) AS mid, json_extract(value, '$.at') AS at, json_extract(value, '$.draft_id') AS draft_id
                       FROM sync_cursors WHERE account_id=?1 AND substr(key, 1, length(?2))=?2) u
                 WHERE NOT EXISTS (SELECT 1 FROM drafts d WHERE d.id=u.draft_id)",
            )?;
            let rows = s
                .query_map([account_id, UPLOAD], |r| Ok(LeftoverUpload { message_id_hdr: r.get(0)?, started_at: r.get(1)?, arrived: r.get(2)?, unwanted: r.get(3)? }))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Local drafts tied to this server copy, opened or saved since `since` (ms).
    pub fn drafts_of_copy(&self, account_id: &str, remote_id: &str, since: i64) -> Result<Vec<String>> {
        self.r(|c| {
            let mut s = c.prepare("SELECT d.id FROM sync_cursors k JOIN drafts d ON k.key='draft:'||d.id WHERE k.account_id=? AND k.value=? AND d.updated_at>=?")?;
            let rows = s.query_map(params![account_id, remote_id, since], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Save a new local draft opened from a server copy, tied to that copy in
    /// the same commit, so deleting the copy can't miss that it's in use. The
    /// copy may have moved since it was read, which can change its remote id:
    /// `remote_id` is only for one that's gone.
    pub fn save_draft_of_copy(&self, d: &Draft, message_id: &str, remote_id: &str) -> Result<String> {
        let id = new_id();
        let mut d = d.clone();
        d.id = Some(id.clone());
        self.w(|c| {
            let tx = c.transaction()?;
            tx.execute("INSERT INTO drafts (id, account_id, draft_json, updated_at) VALUES (?,?,?,?)", params![id, d.account_id, to_json(&d), now_ms()])?;
            let now: Option<String> = tx.query_row("SELECT remote_id FROM messages WHERE id=?", [message_id], |r| r.get(0)).optional()?;
            let remote_id = now.as_deref().unwrap_or(remote_id);
            tx.execute("INSERT INTO sync_cursors (account_id, key, value) VALUES (?,?,?)", params![d.account_id, format!("draft:{id}"), remote_id])?;
            tx.commit()?;
            Ok(())
        })?;
        Ok(id)
    }

    pub fn save_draft(&self, d: &Draft) -> Result<String> {
        let id = d.id.clone().unwrap_or_else(new_id);
        let mut d = d.clone();
        d.id = Some(id.clone());
        self.w(|c| {
            c.execute(
                "INSERT INTO drafts (id, account_id, draft_json, updated_at) VALUES (?,?,?,?)
                 ON CONFLICT(id) DO UPDATE SET account_id=excluded.account_id, draft_json=excluded.draft_json, updated_at=excluded.updated_at",
                params![id, d.account_id, to_json(&d), now_ms()],
            )?;
            Ok(())
        })?;
        Ok(id)
    }

    /// The local id of an account's message with this Message-ID header.
    pub fn message_id_by_header(&self, account_id: &str, message_id_hdr: &str) -> Result<Option<String>> {
        self.r(|c| Ok(c.query_row("SELECT id FROM messages WHERE account_id=? AND message_id_hdr=? LIMIT 1", [account_id, message_id_hdr], |r| r.get(0)).optional()?))
    }

    pub fn get_draft(&self, id: &str) -> Result<Option<(Draft, Option<String>)>> {
        self.r(|c| {
            Ok(c.query_row("SELECT draft_json, server_message_id FROM drafts WHERE id=?", [id], |r| {
                let j: String = r.get(0)?;
                Ok((serde_json::from_str(&j).unwrap_or_default(), r.get(1)?))
            })
            .optional()?)
        })
    }

    /// A draft and what names it as it is now, from one read.
    pub fn draft_and_version(&self, id: &str) -> Result<Option<(Draft, String)>> {
        self.r(|c| {
            let json: Option<String> = c.query_row("SELECT draft_json FROM drafts WHERE id=?", [id], |r| r.get(0)).optional()?;
            Ok(json.map(|j| (from_json(&j), version_of(&j))))
        })
    }

    pub fn set_draft_server_message(&self, id: &str, message_id: Option<&str>) -> Result<()> {
        self.w(|c| {
            c.execute("UPDATE drafts SET server_message_id=? WHERE id=?", params![message_id, id])?;
            Ok(())
        })
    }

    pub fn delete_draft(&self, id: &str) -> Result<()> {
        self.w(|c| {
            c.execute("DELETE FROM drafts WHERE id=?", [id])?;
            Ok(())
        })
    }

    /// Deletes a draft if it's still this version.
    pub fn delete_draft_version(&self, id: &str, version: &str) -> Result<()> {
        self.w(|c| {
            let json: Option<String> = c.query_row("SELECT draft_json FROM drafts WHERE id=?", [id], |r| r.get(0)).optional()?;
            if let Some(j) = json.filter(|j| version_of(j) == version) {
                c.execute("DELETE FROM drafts WHERE id=? AND draft_json=?", [id, &j])?;
            }
            Ok(())
        })
    }

    pub fn list_drafts(&self) -> Result<Vec<Draft>> {
        self.r(|c| {
            let mut s = c.prepare("SELECT draft_json FROM drafts ORDER BY updated_at DESC")?;
            let rows = s
                .query_map([], |r| r.get::<_, String>(0))?
                .filter_map(|j| j.ok().and_then(|j| serde_json::from_str(&j).ok()))
                .collect();
            Ok(rows)
        })
    }
}
