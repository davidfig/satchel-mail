//! [`SyncCtx`]: how providers write what they find, through the core.

use super::*;

/// Everything a provider needs to persist sync results.
#[derive(Clone)]
pub struct SyncCtx {
    pub account: Account,
    pub store: Arc<Store>,
    pub blobs: Arc<dyn BlobStore>,
    pub settings: Settings,
    pub(crate) events: tokio::sync::broadcast::Sender<CoreEvent>,
    /// New inbox mail stored since the last `messages_changed`.
    pub(crate) arrivals: Arc<std::sync::Mutex<Vec<NewMail>>>,
    /// Set by [`Self::more_to_sync`].
    pub(crate) more: Arc<std::sync::atomic::AtomicBool>,
}

impl SyncCtx {
    pub fn account_id(&self) -> &str {
        &self.account.id
    }

    pub fn progress(&self, detail: impl Into<String>) {
        let st = SyncStatus { state: SyncState::Syncing, last_success: self.account.sync.last_success, error: None, detail: Some(detail.into()) };
        let _ = self.store.set_sync_status(&self.account.id, &st);
        let _ = self.events.send(CoreEvent::SyncStatus { account_id: self.account.id.clone(), status: st });
    }

    /// Older mail is still to come. Providers sync recent mail first and
    /// older mail in batches; this has the account loop run the next pass
    /// right away instead of waiting for changes (0039).
    pub fn more_to_sync(&self) {
        self.more.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn has_more(&self) -> bool {
        self.more.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn cursor(&self, key: &str) -> Result<Option<String>> {
        self.store.cursor(&self.account.id, key)
    }

    pub fn set_cursor(&self, key: &str, value: &str) -> Result<()> {
        self.store.set_cursor(&self.account.id, key, value)
    }

    /// Record the full mailbox list; prunes ones that disappeared. Returns
    /// (remote id -> local id).
    pub fn set_mailboxes(&self, mbs: &[RemoteMailbox]) -> Result<std::collections::HashMap<String, String>> {
        let mut map = std::collections::HashMap::new();
        for m in mbs {
            let id = self.store.upsert_mailbox(&self.account.id, &m.remote_id, &m.name, &m.path, m.role, m.is_label)?;
            map.insert(m.remote_id.clone(), id);
        }
        let keep: Vec<String> = mbs.iter().map(|m| m.remote_id.clone()).collect();
        self.store.prune_mailboxes(&self.account.id, &keep)?;
        let _ = self.events.send(CoreEvent::MailboxesChanged { account_id: self.account.id.clone() });
        Ok(map)
    }

    pub fn mailbox_local_id(&self, remote_id: &str) -> Result<Option<String>> {
        Ok(self.store.mailbox_by_remote(&self.account.id, remote_id)?.map(|m| m.id))
    }

    /// Whether stored copies keep attachments: the AI folder copies .eml
    /// files. Its attachments are downloaded for the folder alone, only for
    /// recent mail, and don't keep stored copies whole (0078).
    pub fn keeps_attachments(&self) -> bool {
        let m = &self.settings.mirror;
        m.enabled && m.include_eml
    }

    /// Store a message's raw bytes, leaving out attachment contents unless
    /// `full` or [`Self::keeps_attachments`]. Returns (hash, bytes on disk,
    /// whether attachments were left out).
    pub fn put_blob(&self, raw: &[u8], full: bool) -> Result<(String, u64, bool)> {
        let slim = if full || self.keeps_attachments() { None } else { satchel_mime::strip_attachments(raw) };
        let stored = self.blobs.put(slim.as_deref().unwrap_or(raw))?;
        Ok((stored.hash, stored.size, slim.is_some()))
    }

    /// Store a downloaded message's copy. Returns (hash, bytes stored,
    /// whether attachments were left out, the message parsed with the full
    /// message's attachment list).
    pub fn put_download(&self, d: &Download) -> Result<(String, u64, bool, satchel_mime::Parsed)> {
        Ok(match d {
            Download::Full(raw) => {
                let (hash, size, partial) = self.put_blob(raw, false)?;
                (hash, size, partial, satchel_mime::parse(raw).unwrap_or_default())
            }
            Download::Slim(s) => {
                let mut parsed = satchel_mime::parse(&s.raw).unwrap_or_default();
                parsed.attachments = s.attachments.clone();
                let stored = self.blobs.put(&s.raw)?;
                (stored.hash, stored.size, true, parsed)
            }
        })
    }

    /// Store a message from raw RFC 822 bytes. `mailboxes` are remote mailbox ids with optional UIDs.
    pub fn put_raw_message(
        &self,
        remote_id: &str,
        remote_thread_id: Option<&str>,
        raw: &[u8],
        flags: Flags,
        mailboxes: &[(String, Option<u32>)],
        internal_date: Option<DateTime<Utc>>,
    ) -> Result<String> {
        let parsed = satchel_mime::parse(raw).unwrap_or_default();
        let (hash, blob_size, partial) = self.put_blob(raw, false)?;
        let rec = Self::record_from(remote_id, remote_thread_id, parsed, flags, internal_date, raw.len() as u64);
        self.put_record(MessageRecord { blob_hash: Some(hash), partial, blob_size, ..rec }, mailboxes)
    }

    /// Store a message rebuilt without attachment contents; `size` is the
    /// full message's size on the server.
    pub fn put_slim_message(
        &self,
        remote_id: &str,
        slim: &satchel_mime::Slim,
        size: u64,
        flags: Flags,
        mailboxes: &[(String, Option<u32>)],
        internal_date: Option<DateTime<Utc>>,
    ) -> Result<String> {
        let (hash, blob_size, partial, parsed) = self.put_download(&Download::Slim(slim.clone()))?;
        let rec = Self::record_from(remote_id, None, parsed, flags, internal_date, size);
        self.put_record(MessageRecord { blob_hash: Some(hash), partial, blob_size, ..rec }, mailboxes)
    }

    fn record_from(remote_id: &str, remote_thread_id: Option<&str>, parsed: satchel_mime::Parsed, flags: Flags, internal_date: Option<DateTime<Utc>>, size: u64) -> MessageRecord {
        MessageRecord {
            remote_id: remote_id.to_string(),
            remote_thread_id: remote_thread_id.map(|s| s.to_string()),
            message_id_hdr: parsed.message_id,
            in_reply_to: parsed.in_reply_to,
            references: parsed.references,
            subject: parsed.subject,
            from: parsed.from,
            to: parsed.to,
            cc: parsed.cc,
            bcc: parsed.bcc,
            reply_to: parsed.reply_to,
            date: parsed.date.or(internal_date).unwrap_or_else(Utc::now),
            snippet: parsed.snippet,
            flags,
            attachments: parsed.attachments,
            size,
            ..Default::default()
        }
    }

    /// Store a message from metadata only (body fetched later). Returns its
    /// local id, or "" if this message can't be stored (see
    /// [`crate::store::is_data_error`]): it is logged and skipped, so one
    /// bad message can't stop the rest of the mailbox syncing.
    pub fn put_record(&self, rec: MessageRecord, mailboxes: &[(String, Option<u32>)]) -> Result<String> {
        let local: Vec<(String, Option<u32>)> = mailboxes
            .iter()
            .filter_map(|(r, uid)| self.mailbox_local_id(r).ok().flatten().map(|id| (id, *uid)))
            .collect();
        let (id, inserted) = match self.store.upsert_message(&self.account.id, &rec, &local) {
            Ok(r) => r,
            Err(e) if crate::store::is_data_error(&e) => {
                tracing::warn!(account = %self.account.email, remote_id = %rec.remote_id, "skipping a message that can't be stored: {e:#}");
                self.store.blobs_freed(rec.blob_hash);
                return Ok(String::new());
            }
            Err(e) => return Err(e),
        };
        if inserted && self.is_arrival(&rec, &local) {
            let thread_id = self.store.message_row(&id)?.map(|m| m.summary.thread_id).unwrap_or_default();
            self.arrivals.lock().unwrap().push(NewMail {
                message_id: id.clone(),
                thread_id,
                from: rec.from.clone(),
                subject: rec.subject.clone(),
                snippet: rec.snippet.clone(),
            });
        }
        if id.is_empty() {
            // Being deleted: the server hasn't caught up yet.
            self.store.blobs_freed(rec.blob_hash);
        }
        Ok(id)
    }

    /// Whether a newly stored message deserves a notification: unread, in an
    /// inbox, recent, and not the first sync, a backfill, our own mail, or a
    /// sender the user marked as spam.
    fn is_arrival(&self, rec: &MessageRecord, local: &[(String, Option<u32>)]) -> bool {
        // No notifications until the account has synced once.
        let Some(last) = self.account.sync.last_success else { return false };
        if !self.settings.notify_new_mail || rec.flags.seen || rec.flags.draft || rec.date < last - chrono::Duration::days(1) {
            return false;
        }
        let from = rec.from.as_ref().map(|a| a.email.to_lowercase()).unwrap_or_default();
        if from == self.account.email.to_lowercase() || self.store.sender_rule(&from).ok().flatten() == Some(SenderVerdict::Spam) {
            return false;
        }
        local.iter().any(|(id, _)| self.store.get_mailbox(id).ok().flatten().is_some_and(|m| m.role == MailboxRole::Inbox))
    }

    pub fn message_by_remote(&self, remote_id: &str) -> Result<Option<String>> {
        self.store.message_id_by_remote(&self.account.id, remote_id)
    }

    pub fn set_flags_remote(&self, remote_id: &str, flags: Flags) -> Result<()> {
        if let Some(id) = self.message_by_remote(remote_id)? {
            self.store.sync_flags(&self.account.id, &id, Some(remote_id), &flags)?;
        }
        Ok(())
    }

    pub fn set_memberships_remote(&self, remote_id: &str, mailboxes: &[(String, Option<u32>)]) -> Result<()> {
        if let Some(id) = self.message_by_remote(remote_id)? {
            let local: Vec<(String, Option<u32>)> = mailboxes
                .iter()
                .filter_map(|(r, uid)| self.mailbox_local_id(r).ok().flatten().map(|mid| (mid, *uid)))
                .collect();
            if !local.is_empty() {
                self.store.sync_memberships(&self.account.id, &id, Some(remote_id), &local)?;
            } else if !self.store.change_pending(&self.account.id, Some(&id), Some(remote_id))? {
                self.store.delete_message(&id)?;
            }
        }
        Ok(())
    }

    pub fn delete_remote(&self, remote_id: &str) -> Result<()> {
        if let Some(id) = self.message_by_remote(remote_id)? {
            self.store.delete_message(&id)?;
        }
        Ok(())
    }

    pub fn messages_changed(&self) {
        let _ = self.store.recount_mailboxes(&self.account.id);
        let _ = self.events.send(CoreEvent::MessagesChanged { account_id: self.account.id.clone() });
        let messages = std::mem::take(&mut *self.arrivals.lock().unwrap());
        if !messages.is_empty() {
            let _ = self.events.send(CoreEvent::NewMail { account_id: self.account.id.clone(), messages });
        }
    }

    // calendars

    pub fn set_calendars(&self, cals: &[RemoteCalendar]) -> Result<std::collections::HashMap<String, String>> {
        let mut map = std::collections::HashMap::new();
        for c in cals {
            let id = self.store.upsert_calendar(&self.account.id, &c.remote_id, &c.name, c.color.as_deref(), c.read_only)?;
            map.insert(c.remote_id.clone(), id);
        }
        let keep: Vec<String> = cals.iter().map(|c| c.remote_id.clone()).collect();
        self.store.prune_calendars(&self.account.id, &keep)?;
        Ok(map)
    }

    /// Store an event's iCalendar object (all components for one UID/resource).
    pub fn put_event(&self, calendar_id: &str, remote_id: &str, etag: Option<&str>, ics: &str) -> Result<()> {
        let parsed = satchel_ical::parse(ics);
        let Some(master) = parsed.events.iter().find(|e| e.recurrence_id.is_none()).or(parsed.events.first()) else {
            return Ok(());
        };
        let (start, end) = crate::calendar::series_range(&parsed.events);
        self.store.upsert_event(
            calendar_id,
            &self.account.id,
            remote_id,
            etag,
            &master.uid,
            ics,
            &master.summary,
            master.location.trim(),
            (start, end),
            master.rrule.is_some(),
            false,
        )?;
        Ok(())
    }

    /// The alerts showing on this device for this account's events, for a
    /// provider that has to ask its server whether they were dismissed or
    /// snoozed elsewhere (0086).
    pub fn showing_alerts(&self) -> Result<Vec<crate::calendar::ShowingAlert>> {
        crate::calendar::showing_alerts(&self.store, &self.account.id, chrono::Utc::now())
    }

    /// Record that an event's alarm was dismissed or snoozed on another
    /// device (0086). Returns whether that was news.
    pub fn learn_alarm_state(&self, event_id: &str, minutes_before: i32, state: satchel_ical::AlarmState) -> Result<bool> {
        crate::calendar::learn_alarm_state(&self.store, event_id, minutes_before, state)
    }

    pub fn delete_event_remote(&self, calendar_id: &str, remote_id: &str) -> Result<()> {
        self.store.delete_event_by_remote(calendar_id, remote_id)
    }

    pub fn calendar_changed(&self) {
        let _ = self.events.send(CoreEvent::CalendarChanged { account_id: self.account.id.clone() });
    }

    // contacts

    /// Record the account's address books; drops ones that disappeared, and
    /// contacts that only lived in them. Returns (remote id -> local id).
    pub fn set_address_books(&self, books: &[RemoteAddressBook]) -> Result<std::collections::HashMap<String, String>> {
        let mut map = std::collections::HashMap::new();
        for b in books {
            map.insert(b.remote_id.clone(), self.store.upsert_address_book(&self.account.id, &b.remote_id, &b.name, b.read_only)?);
        }
        let keep: Vec<String> = books.iter().map(|b| b.remote_id.clone()).collect();
        self.store.prune_address_books(&self.account.id, &keep)?;
        self.store.prune_orphan_remote_contacts()?;
        Ok(map)
    }

    /// Store a card the server reported (new or changed). Server changes are
    /// merged field by field with local edits; local edits win.
    pub fn put_card(&self, address_book_id: &str, remote_id: &str, etag: Option<&str>, vcard: &str) -> Result<()> {
        crate::contacts::absorb_card(&self.store, &self.account.id, address_book_id, remote_id, etag, vcard)?;
        Ok(())
    }

    /// The server no longer has this card.
    pub fn delete_card_remote(&self, address_book_id: &str, remote_id: &str) -> Result<()> {
        crate::contacts::card_gone(&self.store, address_book_id, remote_id)
    }

    pub fn contacts_changed(&self) {
        let _ = self.events.send(CoreEvent::ContactsChanged);
    }
}
