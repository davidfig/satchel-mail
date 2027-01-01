//! Changing mail: flags, moves, labels, trash.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use satchel_api::*;
use serde_json::json;

use crate::engine::Engine;
use crate::error::{forbidden, invalid, not_found};
use crate::store::{LocalChange, MessageRef};

/// Whether a message is in one of `folders` and nowhere else, not counting
/// `drafts` if given: Gmail never takes that label off a draft, so one in
/// Trash would never be only there, and emptying Trash would put it back.
fn only_in(r: &MessageRef, folders: &[String], drafts: Option<&String>) -> bool {
    let here = |m: &String| folders.contains(m);
    r.mailboxes.iter().any(|(m, _, _)| here(m)) && r.mailboxes.iter().all(|(m, _, _)| here(m) || Some(m) == drafts)
}

impl Engine {
    pub(crate) fn group_by_account(&self, ids: &[String]) -> Result<HashMap<String, Vec<MessageRef>>> {
        let mut out: HashMap<String, Vec<MessageRef>> = HashMap::new();
        for id in ids {
            let r = self.store.message_ref(id)?.ok_or_else(|| not_found("message"))?;
            out.entry(r.account_id.clone()).or_default().push(r);
        }
        Ok(out)
    }

    /// The messages plus their other copies (see `Store::message_copies`):
    /// the user acts on the one copy the reader shows, and means all of them.
    pub(crate) fn with_copies(&self, ids: &[String]) -> Result<Vec<String>> {
        let mut out = ids.to_vec();
        for id in ids {
            for c in self.store.message_copies(id)? {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
        Ok(out)
    }

    pub(crate) fn uses_labels(&self, account_id: &str) -> bool {
        self.providers_for(account_id).ok().and_then(|p| p.mail.as_ref().map(|m| m.uses_labels())).unwrap_or(false)
    }

    pub(crate) fn set_flags(&self, ids: &[String], seen: Option<bool>, flagged: Option<bool>, actor: &str) -> Result<()> {
        for (account, refs) in self.group_by_account(&self.with_copies(ids)?)? {
            let mut changes = vec![];
            for r in &refs {
                let mut f = r.flags.clone();
                if let Some(s) = seen {
                    f.seen = s;
                }
                if let Some(fl) = flagged {
                    f.flagged = fl;
                }
                if f != r.flags {
                    changes.push((r.id.clone(), f));
                }
            }
            if !changes.is_empty() {
                let changed: Vec<&String> = changes.iter().map(|(id, _)| id).collect();
                self.enqueue_change(&account, "flags", json!({ "message_ids": changed, "seen": seen, "flagged": flagged }), actor, LocalChange::Flags(&changes))?;
                self.store.recount_mailboxes(&account)?;
                self.emit(CoreEvent::MessagesChanged { account_id: account });
            }
        }
        Ok(())
    }

    pub(crate) fn move_messages(&self, ids: &[String], mailbox_id: &str, actor: &str) -> Result<()> {
        let target = self.store.get_mailbox(mailbox_id)?.ok_or_else(|| not_found("mailbox"))?;
        let target_remote = self.store.mailbox_remote_id(mailbox_id)?.ok_or_else(|| not_found("mailbox"))?;
        for (account, refs) in self.group_by_account(ids)? {
            if account != target.account_id {
                return Err(invalid("cannot move messages between accounts"));
            }
            if self.uses_labels(&account) {
                // Moving takes it out of the Inbox, and out of Trash and Spam
                // too: left there, Gmail would still delete it after 30 days.
                let mut remove = vec![];
                for role in [MailboxRole::Inbox, MailboxRole::Trash, MailboxRole::Junk] {
                    remove.extend(self.store.mailbox_by_role(&account, role)?.map(|m| m.id).filter(|id| id != mailbox_id));
                }
                // Only where it's missing: a draft in Trash still has the Drafts
                // label, and Gmail refuses to add that one.
                let (there, missing): (Vec<MessageRef>, Vec<MessageRef>) = refs.into_iter().partition(|r| r.mailboxes.iter().any(|(m, _, _)| m == mailbox_id));
                if !there.is_empty() {
                    self.labels_inner(&account, there, &[], &remove, actor)?;
                }
                if !missing.is_empty() {
                    self.labels_inner(&account, missing, &[mailbox_id.to_string()], &remove, actor)?;
                }
                continue;
            }
            let refs: Vec<MessageRef> = refs.into_iter().filter(|r| !r.mailboxes.iter().any(|(m, _, _)| m == mailbox_id)).collect();
            if refs.is_empty() {
                continue;
            }
            let change: Vec<_> = refs.iter().map(|r| (r.id.clone(), vec![(mailbox_id.to_string(), None)])).collect();
            self.enqueue_change(&account, "move", json!({ "refs": refs, "to_remote_mailbox": target_remote, "to_mailbox": mailbox_id }), actor, LocalChange::Memberships(&change))?;
            self.store.recount_mailboxes(&account)?;
            self.emit(CoreEvent::MessagesChanged { account_id: account });
        }
        Ok(())
    }

    pub(crate) fn labels_inner(&self, account: &str, refs: Vec<MessageRef>, add: &[String], remove: &[String], actor: &str) -> Result<()> {
        // Every mailbox must be the messages' account's own.
        let to_remote = |ids: &[String]| -> Result<Vec<String>> {
            ids.iter()
                .map(|i| {
                    let mb = self.store.get_mailbox(i)?.ok_or_else(|| not_found("mailbox"))?;
                    if mb.account_id != account {
                        return Err(invalid("cannot label messages with another account's mailbox"));
                    }
                    self.store.mailbox_remote_id(i)?.ok_or_else(|| not_found("mailbox"))
                })
                .collect()
        };
        let add_r = to_remote(add)?;
        let remove_r = to_remote(remove)?;
        let mut change = vec![];
        for r in &refs {
            let mut mbs: Vec<(String, Option<u32>)> = r.mailboxes.iter().filter(|(m, _, _)| !remove.contains(m)).map(|(m, _, u)| (m.clone(), *u)).collect();
            for a in add {
                if !mbs.iter().any(|(m, _)| m == a) {
                    mbs.push((a.clone(), None));
                }
            }
            change.push((r.id.clone(), mbs));
        }
        self.enqueue_change(account, "labels", json!({ "refs": refs, "add": add_r, "remove": remove_r, "add_ids": add, "remove_ids": remove }), actor, LocalChange::Memberships(&change))?;
        self.store.recount_mailboxes(account)?;
        self.emit(CoreEvent::MessagesChanged { account_id: account.to_string() });
        Ok(())
    }

    pub(crate) fn set_labels(&self, ids: &[String], add: &[String], remove: &[String], actor: &str) -> Result<()> {
        for (account, refs) in self.group_by_account(ids)? {
            if !self.uses_labels(&account) {
                if remove.is_empty() && add.len() == 1 {
                    // Folder accounts: "label" = move.
                    return self.move_messages(ids, &add[0], actor);
                }
                return Err(invalid("this account uses folders; move messages instead"));
            }
            self.labels_inner(&account, refs, add, remove, actor)?;
        }
        Ok(())
    }

    pub(crate) fn archive(&self, ids: &[String], actor: &str) -> Result<()> {
        // Copies in the Inbox are archived too; a copy in Sent stays there.
        let mut all = ids.to_vec();
        for c in self.with_copies(ids)?.split_off(ids.len()) {
            if self.in_inbox(&c)? {
                all.push(c);
            }
        }
        for (account, refs) in self.group_by_account(&all)? {
            if self.uses_labels(&account) {
                let inbox = self.store.mailbox_by_role(&account, MailboxRole::Inbox)?.ok_or_else(|| not_found("inbox"))?;
                self.labels_inner(&account, refs, &[], &[inbox.id], actor)?;
                continue;
            }
            let archive = self
                .store
                .mailbox_by_role(&account, MailboxRole::Archive)?
                .or(self.store.list_mailboxes(Some(&account))?.into_iter().find(|m| m.name.eq_ignore_ascii_case("archive")))
                .ok_or_else(|| invalid("this account has no Archive folder"))?;
            let ids: Vec<String> = refs.iter().map(|r| r.id.clone()).collect();
            self.move_messages(&ids, &archive.id, actor)?;
        }
        Ok(())
    }

    /// Drafts, on an account with labels: a draft there keeps that label in Trash.
    fn label_kept_in_trash(&self, account: &str) -> Result<Option<String>> {
        if !self.uses_labels(account) {
            return Ok(None);
        }
        Ok(self.store.mailbox_by_role(account, MailboxRole::Drafts)?.map(|m| m.id))
    }

    fn in_inbox(&self, id: &str) -> Result<bool> {
        let Some(r) = self.store.message_ref(id)? else { return Ok(false) };
        let inbox = self.store.mailbox_by_role(&r.account_id, MailboxRole::Inbox)?;
        Ok(inbox.is_some_and(|i| r.mailboxes.iter().any(|(m, _, _)| *m == i.id)))
    }

    /// Move messages to Trash. Only if every one of them is there already, and
    /// with `forever`, are they deleted for good (0104): a reply to a deleted
    /// conversation mustn't take the rest with it. One that also has another
    /// label stays, and so does a draft beside it. Returns how many would have
    /// been deleted for good if `forever` had been given.
    pub(crate) fn trash(&self, ids: &[String], forever: bool, actor: &str) -> Result<usize> {
        self.trash_only(&self.with_copies(ids)?, forever, actor)
    }

    /// The conversations' messages in Drafts, as its list has them: not the
    /// ones in Trash or Spam too, which would be deleted for good.
    pub(crate) fn drafts_in(&self, thread_ids: &[String]) -> Result<Vec<String>> {
        let roles: HashMap<String, MailboxRole> = self.store.list_mailboxes(None)?.into_iter().map(|m| (m.id, m.role)).collect();
        let mut out = vec![];
        for t in thread_ids {
            for id in self.store.thread_message_ids(t)? {
                let Some(r) = self.store.message_ref(&id)? else { continue };
                let filed = |role: MailboxRole| r.mailboxes.iter().any(|(m, _, _)| roles.get(m) == Some(&role));
                if filed(MailboxRole::Drafts) && !filed(MailboxRole::Trash) && !filed(MailboxRole::Junk) && !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        Ok(out)
    }

    /// This message, unless it's in Trash (whatever else it's in) or gone.
    pub(crate) fn not_in_trash(&self, id: String) -> Result<Vec<String>> {
        let Some(r) = self.store.message_ref(&id)? else { return Ok(vec![]) };
        let trash = self.store.mailbox_by_role(&r.account_id, MailboxRole::Trash)?;
        let in_trash = trash.is_some_and(|t| r.mailboxes.iter().any(|(m, _, _)| *m == t.id));
        Ok(if in_trash { vec![] } else { vec![id] })
    }

    /// [`Self::trash`] for just these messages, leaving their copies alone: a
    /// draft that was sent can still have the sent message as its copy.
    pub(crate) fn trash_only(&self, ids: &[String], forever: bool, actor: &str) -> Result<usize> {
        let mut groups = vec![];
        let mut all_only_in_trash = true;
        let mut all_in_trash = true;
        for (account, refs) in self.group_by_account(ids)? {
            let trash = self.store.mailbox_by_role(&account, MailboxRole::Trash)?.ok_or_else(|| invalid("this account has no Trash folder"))?;
            let drafts = self.label_kept_in_trash(&account)?;
            let folder = std::slice::from_ref(&trash.id);
            // Gmail can have one in Trash and the Inbox: that one is still to go.
            let mut out_of_trash = vec![];
            for role in [MailboxRole::Inbox, MailboxRole::Junk].into_iter().filter(|_| self.uses_labels(&account)) {
                out_of_trash.extend(self.store.mailbox_by_role(&account, role)?.map(|m| m.id));
            }
            let is_in = |r: &MessageRef, m: &String| r.mailboxes.iter().any(|(x, _, _)| x == m);
            all_in_trash &= refs.iter().all(|r| is_in(r, &trash.id) && !out_of_trash.iter().any(|m| is_in(r, m)));
            let (in_trash, rest): (Vec<MessageRef>, Vec<MessageRef>) = refs.into_iter().partition(|r| !r.flags.draft && only_in(r, folder, None));
            let (trashed_drafts, elsewhere): (Vec<MessageRef>, Vec<MessageRef>) = rest.into_iter().partition(|r| only_in(r, folder, drafts.as_ref()));
            all_only_in_trash &= elsewhere.is_empty();
            groups.push((account, trash, in_trash, trashed_drafts, elsewhere));
        }
        let mut unasked = 0;
        for (account, trash, in_trash, trashed_drafts, elsewhere) in groups {
            // A message is deleted for good only once every copy is in Trash;
            // until then its Trash copy stays and the others join it.
            let elsewhere_hdrs: HashSet<String> = elsewhere.iter().filter_map(|r| r.message_id_hdr.clone()).collect();
            let mut in_trash: Vec<MessageRef> = in_trash.into_iter().filter(|r| r.message_id_hdr.as_ref().is_none_or(|h| !elsewhere_hdrs.contains(h))).collect();
            if all_only_in_trash {
                in_trash.extend(trashed_drafts);
            }
            if all_in_trash && !forever {
                unasked += in_trash.len();
            } else if all_in_trash && !in_trash.is_empty() {
                if actor != "user" {
                    return Err(forbidden("permanent deletion requires the user"));
                }
                let ids: Vec<String> = in_trash.iter().map(|r| r.id.clone()).collect();
                self.enqueue_change(&account, "expunge", json!({ "refs": in_trash }), actor, LocalChange::Delete(&ids))?;
            }
            if !elsewhere.is_empty() {
                if self.uses_labels(&account) {
                    // Out of Spam as well as the Inbox: Trash is where it is now.
                    // And out of All Mail, as the next sync would have it, or
                    // until then it wouldn't count as only in Trash.
                    let remove: Vec<String> = self.store.list_mailboxes(Some(&account))?.into_iter().filter(|m| matches!(m.role, MailboxRole::Inbox | MailboxRole::Junk | MailboxRole::All)).map(|m| m.id).collect();
                    self.labels_inner(&account, elsewhere, std::slice::from_ref(&trash.id), &remove, actor)?;
                } else {
                    let ids: Vec<String> = elsewhere.iter().map(|r| r.id.clone()).collect();
                    self.move_messages(&ids, &trash.id, actor)?;
                }
            }
            self.store.recount_mailboxes(&account)?;
            self.emit(CoreEvent::MessagesChanged { account_id: account });
        }
        Ok(unasked)
    }

    /// Mark everything unread in a mailbox (or every mailbox with a role) read.
    pub(crate) fn mark_all_read(&self, mailbox_id: Option<&str>, role: Option<MailboxRole>, actor: &str) -> Result<Vec<String>> {
        if mailbox_id.is_none() && role.is_none() {
            return Err(invalid("give a mailbox_id or a role"));
        }
        let ids = self.store.unread_ids(mailbox_id, role)?;
        self.set_flags(&ids, Some(true), None, actor)?;
        Ok(ids)
    }

    /// Permanently delete everything in a Spam or Trash folder (or in every
    /// one, by role). Mail also filed somewhere else just leaves this folder
    /// (labels) or stays (folders), so emptying never loses it. Returns how
    /// many messages were deleted.
    pub(crate) fn empty_mailbox(&self, mailbox_id: Option<&str>, role: Option<MailboxRole>, actor: &str) -> Result<usize> {
        if actor != "user" {
            return Err(forbidden("permanent deletion requires the user"));
        }
        let folders: Vec<Mailbox> = match (mailbox_id, role) {
            (Some(id), _) => vec![self.store.get_mailbox(id)?.ok_or_else(|| not_found("folder"))?],
            (None, Some(r)) => self.store.list_mailboxes(None)?.into_iter().filter(|m| m.role == r).collect(),
            (None, None) => return Err(invalid("give a mailbox_id or a role")),
        };
        if let Some(m) = folders.iter().find(|m| !matches!(m.role, MailboxRole::Junk | MailboxRole::Trash)) {
            return Err(invalid(format!("only Spam and Trash can be emptied, not {}", m.name)));
        }
        let ids: HashSet<String> = folders.iter().map(|m| self.store.mailbox_message_ids(&m.id)).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect();
        let ids: Vec<String> = ids.into_iter().collect();
        let mut deleted = 0;
        for (account, refs) in self.group_by_account(&ids)? {
            let here: Vec<String> = folders.iter().filter(|m| m.account_id == account).map(|m| m.id.clone()).collect();
            // Only for Trash: a draft in Spam came with its conversation, and
            // goes back to Drafts.
            let trash = folders.iter().any(|m| m.account_id == account && m.role == MailboxRole::Trash);
            let drafts = if trash { self.label_kept_in_trash(&account)? } else { None };
            let (only_here, elsewhere): (Vec<MessageRef>, Vec<MessageRef>) = refs.into_iter().partition(|r| only_in(r, &here, drafts.as_ref()));
            if !only_here.is_empty() {
                let ids: Vec<String> = only_here.iter().map(|r| r.id.clone()).collect();
                deleted += ids.len();
                self.enqueue_change(&account, "expunge", json!({ "refs": only_here }), actor, LocalChange::Delete(&ids))?;
            }
            if !elsewhere.is_empty() && self.uses_labels(&account) {
                self.labels_inner(&account, elsewhere, &[], &here, actor)?;
            }
            self.store.recount_mailboxes(&account)?;
            self.emit(CoreEvent::MessagesChanged { account_id: account });
        }
        Ok(deleted)
    }
}
