//! Mail ops: flags, moves, labels, drafts and sending.

use super::*;

impl Engine {
    pub(crate) async fn run_op(&self, ctx: &SyncCtx, providers: &Providers, op: &OpRow) -> Result<()> {
        let p = &op.payload;
        let ids = |k: &str| -> Vec<String> { serde_json::from_value(p.get(k).cloned().unwrap_or(json!([]))).unwrap_or_default() };
        if op.kind.starts_with("cal_") {
            return self.run_cal_op(ctx, providers, op).await;
        }
        if op.kind.starts_with("contact_") {
            return self.run_contact_op(ctx, providers, op).await;
        }
        if op.kind.starts_with("mailbox_") {
            return self.run_mailbox_op(ctx, providers, op).await;
        }
        let mail = providers.mail.as_ref().ok_or_else(|| anyhow!("account has no mail provider"))?;
        let resolved = match op.kind.as_str() {
            "flags" => ResolvedOp::SetFlags {
                messages: self.current_refs(&ids("message_ids"))?,
                seen: p.get("seen").and_then(Value::as_bool),
                flagged: p.get("flagged").and_then(Value::as_bool),
                answered: p.get("answered").and_then(Value::as_bool),
            },
            "move" => ResolvedOp::Move {
                messages: self.refs_from(p, "refs")?,
                to_remote_mailbox: self.target_remote(p.get("to_mailbox"), &p["to_remote_mailbox"])?,
            },
            "labels" => {
                // Local ids where recorded: a folder created or renamed since
                // has a different remote id now.
                let lists = |local: &str, remote: &str| -> Result<Vec<String>> {
                    match p.get(local).and_then(Value::as_array) {
                        Some(ids) => ids.iter().map(|i| self.target_remote(Some(i), &Value::Null)).collect(),
                        None => Ok(serde_json::from_value(p[remote].clone())?),
                    }
                };
                ResolvedOp::Labels { messages: self.refs_from(p, "refs")?, add: lists("add_ids", "add")?, remove: lists("remove_ids", "remove")? }
            }
            "expunge" => ResolvedOp::Expunge { messages: self.refs_from(p, "refs")? },
            "save_draft" => {
                let draft_id = p["draft_id"].as_str().context("draft_id")?;
                let Some((draft, _)) = self.store.get_draft(draft_id)? else { return Ok(()) };
                // Without them the draft is still worth keeping on the server,
                // and other changes are waiting behind this one.
                if let Err(e) = self.fetch_original(&draft).await {
                    warn!(account = %ctx.account.email, "saving a draft without all of the message it answers or forwards: {e:#}");
                }
                // It may have been changed or discarded meanwhile.
                let Some((draft, _)) = self.store.get_draft(draft_id)? else { return Ok(()) };
                let raw = self.build_raw(&draft, true)?;
                // The previous server copy (if any) is replaced, not duplicated.
                let replaces = self.server_draft_ref(ctx, draft_id)?;
                let drafts_mb = self.store.mailbox_by_role(&ctx.account.id, MailboxRole::Drafts)?.and_then(|m| self.store.mailbox_remote_id(&m.id).ok().flatten());
                // If the answer never comes (dropped connection, quit), the
                // server may hold a copy whose id we don't know.
                let message_id = crate::mail::drafts::header_values(&raw, "Message-ID").into_iter().next().context("draft without a Message-ID")?;
                self.store.draft_upload_started(&ctx.account.id, &message_id, draft_id)?;
                let out = mail.apply(ctx, &ResolvedOp::SaveDraft { raw, replaces: replaces.clone(), drafts_remote_mailbox: drafts_mb }).await?;
                if let Some(old) = replaces.filter(|r| !r.id.is_empty()) {
                    self.store.delete_message(&old.id)?;
                }
                if let Some(rid) = out.stored_remote_id {
                    // The new copy shows up on next sync; remember its remote id.
                    self.store.set_cursor(&ctx.account.id, &format!("draft:{draft_id}"), &rid)?;
                    self.store.forget_draft_upload(&ctx.account.id, &message_id)?;
                }
                ctx.messages_changed();
                return Ok(());
            }
            "delete_draft" => {
                let draft_id = p.get("draft_id").and_then(Value::as_str);
                // Ops from 0.1.35 or before name the copy, and carry no time.
                let rid = p.get("remote_id").and_then(Value::as_str);
                let discarded_at = p.get("at").and_then(Value::as_i64).unwrap_or(0);
                if let Some(d) = draft_id
                    && self.store.get_draft(d)?.is_some()
                {
                    // Saved again since (this may be a retry): it's wanted.
                    return Ok(());
                }
                let msg = match (draft_id, rid) {
                    (Some(d), _) => self.server_draft_ref(ctx, d)?,
                    (None, Some(rid)) => Some(self.remote_draft_ref(ctx, rid)?),
                    (None, None) => None,
                };
                let Some(msg) = msg else { return Ok(()) };
                self.delete_server_draft(ctx, mail.as_ref(), &msg, discarded_at).await?;
                if let Some(d) = draft_id {
                    self.store.delete_cursor(&ctx.account.id, &format!("draft:{d}"))?;
                }
                return Ok(());
            }
            "send" => {
                let raw = base64::engine::general_purpose::STANDARD.decode(p["raw"].as_str().context("raw")?)?;
                let rcpts: Vec<String> = serde_json::from_value(p["rcpts"].clone())?;
                let from = p["from"].as_str().unwrap_or_default().to_string();
                let sent_mb = self.store.mailbox_by_role(&ctx.account.id, MailboxRole::Sent)?.and_then(|m| self.store.mailbox_remote_id(&m.id).ok().flatten());
                let draft_id = p.get("draft_id").and_then(Value::as_str).map(String::from);
                let server_draft = match &draft_id {
                    Some(d) => self.server_draft_ref(ctx, d)?,
                    None => None,
                };
                // A reply can go out from another account than the original's:
                // that one's ids mean nothing here.
                let original_account = match p.get("reply_to_message").and_then(Value::as_str) {
                    Some(m) => self.store.message_row(m)?.map(|m| m.summary.account_id),
                    None => None,
                };
                let same_account = original_account.as_ref() == Some(&ctx.account.id);
                let thread_remote_id = p
                    .get("reply_to_message")
                    .and_then(Value::as_str)
                    .filter(|_| same_account)
                    .and_then(|m| self.store.message_ref(m).ok().flatten())
                    .and_then(|r| r.remote_thread_id);
                let (send_as, smtp) = self.send_route(&ctx.account, &from)?;
                self.store.op_sending(&op.id)?;
                let out = mail
                    .apply(ctx, &ResolvedOp::Send { raw, from, rcpts, sent_remote_mailbox: sent_mb, replaces_draft: server_draft.clone(), thread_remote_id, send_as, smtp })
                    .await?;
                // Sent: record it before anything else can fail or be cut
                // off, so the op is never replayed. The rest is tidying up.
                self.store.op_done(&op.id)?;
                info!(account = %ctx.account.email, "message sent");
                if let Some(w) = out.warning {
                    warn!(account = %ctx.account.email, "{w}");
                    self.emit(CoreEvent::Notice { level: "warning".into(), message: w });
                }
                if let Err(e) = self.store.audit(&op.actor, "sent", &json!({ "account": ctx.account.email, "subject": p.get("subject"), "recipients": p.get("rcpts") })) {
                    warn!("message sent, but recording it in the audit log failed: {e:#}");
                }
                let tidy = async {
                    if let Some(d) = draft_id {
                        // Sends queued by older versions don't name one.
                        match p.get("draft_version").and_then(Value::as_str) {
                            Some(v) => self.store.delete_draft_version(&d, v)?,
                            None => self.store.delete_draft(&d)?,
                        }
                        self.store.delete_cursor(&ctx.account.id, &format!("draft:{d}"))?;
                        // Changed since it was sent: keep that version, and put it
                        // back on the server, whose copy went with the send.
                        if let Some((kept, _)) = self.store.get_draft(&d)? {
                            self.enqueue(&kept.account_id, "save_draft", json!({ "draft_id": d }), &op.actor)?;
                        }
                    }
                    if let Some(sd) = server_draft.filter(|r| !r.id.is_empty()) {
                        self.store.delete_message(&sd.id)?;
                    }
                    if let Some(orig) = p.get("reply_to_message").and_then(Value::as_str)
                        && let Some(r) = self.store.message_ref(orig)?
                    {
                        let mut f = r.flags.clone();
                        f.answered = true;
                        self.store.set_flags(orig, &f)?;
                        if same_account {
                            let _ = mail.apply(ctx, &ResolvedOp::SetFlags { messages: vec![r], seen: None, flagged: None, answered: Some(true) }).await;
                        } else if let Some(account) = original_account {
                            self.enqueue(&account, "flags", json!({ "message_ids": [orig], "answered": true }), &op.actor)?;
                        }
                    }
                    anyhow::Ok(())
                };
                if let Err(e) = tidy.await {
                    warn!("message sent, but tidying up after it failed: {e:#}");
                }
                ctx.messages_changed();
                return Ok(());
            }
            other => return Err(anyhow!("unknown op kind {other}")),
        };
        let outcome = mail.apply(ctx, &resolved).await?;
        for (local_id, new_remote, mbs) in outcome.rekeyed {
            let local_mbs: Vec<(String, Option<u32>)> = mbs
                .iter()
                .filter_map(|(r, uid)| ctx.mailbox_local_id(r).ok().flatten().map(|id| (id, *uid)))
                .collect();
            self.store.rekey_message(&op.id, &local_id, &new_remote, &local_mbs)?;
        }
        ctx.messages_changed();
        Ok(())
    }
    /// The server copy of a local draft, even if it hasn't synced down yet.
    pub(crate) fn server_draft_ref(&self, ctx: &SyncCtx, draft_id: &str) -> Result<Option<MessageRef>> {
        match self.store.cursor(&ctx.account.id, &format!("draft:{draft_id}"))? {
            Some(rid) => Ok(Some(self.remote_draft_ref(ctx, &rid)?)),
            None => Ok(None),
        }
    }

    /// A server draft by its remote id. Its local id is empty if it hasn't
    /// synced down yet.
    fn remote_draft_ref(&self, ctx: &SyncCtx, rid: &str) -> Result<MessageRef> {
        if let Some(id) = self.store.message_id_by_remote(&ctx.account.id, rid)?
            && let Some(r) = self.store.message_ref(&id)?
        {
            return Ok(r);
        }
        Ok(MessageRef {
            id: String::new(),
            account_id: ctx.account.id.clone(),
            remote_id: rid.to_string(),
            remote_thread_id: None,
            message_id_hdr: None,
            mailboxes: vec![],
            flags: Flags::default(),
            blob_hash: None,
            size: 0,
            version: 0,
        })
    }

    /// Delete a server copy of a draft, unless a draft opened from it since
    /// `since` (ms) means the user wants it after all (0099). Older ones don't
    /// count: opening a server draft and closing it again leaves one behind.
    async fn delete_server_draft(&self, ctx: &SyncCtx, mail: &dyn MailProvider, copy: &MessageRef, since: i64) -> Result<()> {
        let account = &ctx.account.id;
        if !self.store.drafts_of_copy(account, &copy.remote_id, since)?.is_empty() {
            return Ok(());
        }
        mail.apply(ctx, &ResolvedOp::DeleteDraft { message: copy.clone() }).await?;
        if !copy.id.is_empty() {
            self.store.delete_message(&copy.id)?;
        }
        // Opened while it was being deleted: put it back.
        for draft_id in self.store.drafts_of_copy(account, &copy.remote_id, since)? {
            self.enqueue(account, "save_draft", json!({ "draft_id": draft_id }), "user")?;
        }
        // Nothing else will tell the list or the Drafts count it's gone.
        ctx.messages_changed();
        Ok(())
    }

    /// Delete server copies whose upload was never confirmed and whose draft
    /// has since been deleted or sent. Runs after a sync, which is what shows
    /// that such a copy exists. Each is judged once, when it first shows up;
    /// any sign that the user wants it leaves it for good (0099).
    pub(crate) async fn delete_leftover_drafts(&self, ctx: &SyncCtx, mail: &dyn MailProvider) -> Result<()> {
        // By then the copy would have turned up.
        const GIVE_UP_AFTER_MS: i64 = 7 * 86_400_000;
        let account = &ctx.account.id;
        for noted in self.store.uploads_without_draft(account)? {
            // Again, as the one before it took a moment to delete.
            let Some(u) = self.store.uploads_without_draft(account)?.into_iter().find(|u| u.message_id_hdr == noted.message_id_hdr) else { continue };
            let mut settled = u.arrived;
            if let Some(rid) = &u.unwanted
                && let Err(e) = self.delete_server_draft(ctx, mail, &self.remote_draft_ref(ctx, rid)?, 0).await
            {
                warn!(account = %ctx.account.email, "couldn't delete a leftover copy of a draft: {e:#}");
                settled = false;
            }
            if settled || u.started_at < chrono::Utc::now().timestamp_millis() - GIVE_UP_AFTER_MS {
                self.store.forget_draft_upload(account, &u.message_id_hdr)?;
            }
        }
        Ok(())
    }

    /// Build RFC 822 bytes for a draft.
    pub(crate) fn build_raw(&self, d: &Draft, for_draft_folder: bool) -> Result<Vec<u8>> {
        let acc = self.store.get_account(&d.account_id)?.ok_or_else(|| crate::error::not_found("account"))?;
        let (irt, refs) = match &d.in_reply_to {
            Some(mid) => match self.store.message_row(mid)? {
                Some(m) => {
                    let mut refs = m.references.clone();
                    if let Some(h) = &m.message_id_hdr {
                        refs.push(h.clone());
                    }
                    (m.message_id_hdr.clone(), refs)
                }
                None => (None, vec![]),
            },
            None => (None, vec![]),
        };
        let body = self.outgoing_body(d, for_draft_folder)?;
        let from = crate::mail::send_as::sender(&acc, d.from.as_ref())?;
        let domain = from.email.split('@').nth(1).unwrap_or("satchel.local").to_string();
        let mut extra = vec![("X-Mailer".to_string(), "satchel.email".to_string())];
        if for_draft_folder
            && let Some(id) = &d.id {
                extra.push(("X-Satchel-Draft-Id".into(), id.clone()));
            }
        // Autosave can catch an address half typed, and Gmail refuses the whole
        // draft over it. The local draft keeps it; the server copy waits.
        let rcpts = |list: &[Address]| -> Vec<Address> {
            list.iter().filter(|a| !for_draft_folder || crate::mail::drafts::is_finished_address(&a.email)).cloned().collect()
        };
        let o = satchel_mime::Outgoing {
            from,
            to: rcpts(&d.to),
            cc: rcpts(&d.cc),
            bcc: rcpts(&d.bcc),
            subject: d.subject.clone(),
            text: body.text,
            html: body.html,
            pictures: body.pictures,
            in_reply_to: irt,
            references: refs,
            attachments: body.files,
            message_id: satchel_mime::new_message_id(&domain),
            date: chrono::Utc::now(),
            extra_headers: extra,
            // SMTP and JMAP deliver to an envelope, so the sent message must not
            // name Bcc recipients. Gmail and Graph send to the recipients named
            // in the headers (and strip Bcc from what others receive), so there
            // Bcc has to be in them.
            include_bcc_header: for_draft_folder || matches!(acc.config, AccountConfig::Gmail { .. } | AccountConfig::Graph { .. }),
        };
        Ok(satchel_mime::build(&o))
    }
}
