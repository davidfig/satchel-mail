//! What a caller with a date limit may see of a thread: its messages inside
//! the limit, and a summary built from only those, so no listing counts,
//! names or previews an older message. Used for agents' thread lists and for
//! the AI folder's indexes.

use std::collections::HashSet;

use anyhow::Result;
use chrono::{DateTime, Utc};
use satchel_api::*;

use crate::store::{Store, StoredMessage};

/// The thread's messages dated `cutoff` or later (all of them without one),
/// oldest first.
pub(crate) fn visible_messages(store: &Store, thread_id: &str, cutoff: Option<DateTime<Utc>>) -> Result<Vec<StoredMessage>> {
    let mut msgs = vec![];
    for id in store.thread_message_ids(thread_id)? {
        if let Some(m) = store.message_row(&id)?.filter(|m| cutoff.is_none_or(|c| m.summary.date >= c)) {
            msgs.push(m);
        }
    }
    Ok(msgs)
}

/// `msgs` with copies of one message, stored in several folders, counted once,
/// as the store counts them. A draft gives way to the sent message, though it's
/// older, or that would look unsent; and one in Trash to one that isn't.
pub(crate) fn one_of_each(store: &Store, msgs: Vec<StoredMessage>) -> Result<Vec<StoredMessage>> {
    let trash = trash_ids(store)?;
    let rank = |m: &StoredMessage| if m.summary.flags.draft { 1 + in_any(m, &trash) as u8 } else { 0 };
    let mut kept: HashSet<String> = HashSet::new();
    for m in &msgs {
        let copies = store.message_copies(&m.summary.id)?;
        let better = |o: &StoredMessage| rank(o) < rank(m) && copies.contains(&o.summary.id);
        if !copies.iter().any(|c| kept.contains(c)) && !msgs.iter().any(better) {
            kept.insert(m.summary.id.clone());
        }
    }
    Ok(msgs.into_iter().filter(|m| kept.contains(&m.summary.id)).collect())
}

fn trash_ids(store: &Store) -> Result<HashSet<String>> {
    Ok(store.list_mailboxes(None)?.into_iter().filter(|m| m.role == MailboxRole::Trash).map(|m| m.id).collect())
}

fn in_any(m: &StoredMessage, mailboxes: &HashSet<String>) -> bool {
    m.summary.mailbox_ids.iter().any(|id| mailboxes.contains(id))
}

/// `t` as the user's lists show it: drafts in Trash aren't counted, named or
/// previewed, unless there's nothing else in it (0101). It keeps its folders,
/// which say what deleting it does, and its date, which it's sorted by.
pub(crate) fn without_trashed_drafts(store: &Store, t: ThreadSummary) -> Result<ThreadSummary> {
    let trash = trash_ids(store)?;
    let shows = |m: &StoredMessage| !(m.summary.flags.draft && in_any(m, &trash));
    let all = visible_messages(store, &t.thread_id, None)?;
    // A star or file on either copy of a message counts, as in the store.
    let flagged = all.iter().any(|m| shows(m) && m.summary.flags.flagged);
    let has_attachments = all.iter().any(|m| shows(m) && m.summary.has_attachments);
    let mut msgs = one_of_each(store, all)?;
    msgs.retain(shows);
    // Copies are out already. Different messages can share a Message-ID, and
    // `summarize` would take them for copies.
    for m in &mut msgs {
        m.message_id_hdr = None;
    }
    let Some(shown) = summarize(t.clone(), &msgs) else { return Ok(t) };
    Ok(ThreadSummary { last_date: t.last_date, mailbox_ids: t.mailbox_ids, flagged, has_attachments, ..shown })
}

/// `t` as a caller with this date limit may see it: unchanged without one,
/// else rebuilt from its messages inside the limit, or None if there are none.
pub(crate) fn visible_summary(store: &Store, t: ThreadSummary, cutoff: Option<DateTime<Utc>>) -> Result<Option<ThreadSummary>> {
    if cutoff.is_none() {
        return Ok(Some(t));
    }
    let msgs = visible_messages(store, &t.thread_id, cutoff)?;
    Ok(summarize(t, &msgs))
}

/// `t` rebuilt from `msgs` (oldest first) the way the store builds it from
/// all of them: copies of one message count once, the subject is the first
/// message's, the preview the last one's. None if `msgs` is empty.
pub(crate) fn summarize(t: ThreadSummary, msgs: &[StoredMessage]) -> Option<ThreadSummary> {
    let (first, last) = (msgs.first()?, msgs.last()?);
    let mut seen = HashSet::new();
    let unique: Vec<&StoredMessage> = msgs.iter().filter(|m| m.message_id_hdr.as_ref().is_none_or(|h| seen.insert(h.clone()))).collect();
    let mut participants: Vec<Address> = vec![];
    for a in unique.iter().filter_map(|m| m.summary.from.as_ref()) {
        if !participants.iter().any(|p| p.email.eq_ignore_ascii_case(&a.email)) {
            participants.push(a.clone());
        }
    }
    if participants.is_empty() {
        participants = first.summary.to.clone();
    }
    let mut mailbox_ids: Vec<Id> = vec![];
    for id in msgs.iter().flat_map(|m| m.summary.mailbox_ids.iter()) {
        if !mailbox_ids.contains(id) {
            mailbox_ids.push(id.clone());
        }
    }
    Some(ThreadSummary {
        subject: if first.summary.subject.is_empty() { last.summary.subject.clone() } else { first.summary.subject.clone() },
        participants,
        last_date: last.summary.date,
        message_count: unique.len() as u32,
        unread_count: unique.iter().filter(|m| !m.summary.flags.seen).count() as u32,
        flagged: msgs.iter().any(|m| m.summary.flags.flagged),
        has_attachments: msgs.iter().any(|m| m.summary.has_attachments),
        snippet: last.summary.snippet.clone(),
        mailbox_ids,
        latest_message_id: last.summary.id.clone(),
        ..t
    })
}
