// SPDX-License-Identifier: MIT OR Apache-2.0
//! Mail: mailboxes, messages, threads, drafts, warnings and sender rules.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailboxRole {
    Inbox,
    Sent,
    Drafts,
    Trash,
    Junk,
    Archive,
    All,
    Flagged,
    Important,
    /// A user folder or label.
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mailbox {
    pub id: Id,
    pub account_id: Id,
    pub name: String,
    /// Full provider path, e.g. "Projects/2026".
    pub path: String,
    pub role: MailboxRole,
    /// True for Gmail-style labels (a message can be in many).
    pub is_label: bool,
    pub unread: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub name: Option<String>,
    pub email: String,
}

impl Address {
    pub fn new(email: impl Into<String>) -> Self {
        Self { name: None, email: email.into() }
    }
    pub fn display(&self) -> String {
        match &self.name {
            Some(n) if !n.is_empty() => format!("{n} <{}>", self.email),
            _ => self.email.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flags {
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub draft: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageSummary {
    pub id: Id,
    pub account_id: Id,
    pub thread_id: Id,
    pub subject: String,
    pub from: Option<Address>,
    pub to: Vec<Address>,
    pub date: DateTime<Utc>,
    pub snippet: String,
    pub flags: Flags,
    pub mailbox_ids: Vec<Id>,
    pub has_attachments: bool,
}

/// Where a message is filed, so a move can be undone (`Command::Restore`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub message_id: Id,
    pub mailbox_ids: Vec<Id>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadSummary {
    pub thread_id: Id,
    pub account_id: Id,
    pub subject: String,
    pub participants: Vec<Address>,
    pub last_date: DateTime<Utc>,
    pub message_count: u32,
    pub unread_count: u32,
    pub flagged: bool,
    pub has_attachments: bool,
    pub snippet: String,
    pub mailbox_ids: Vec<Id>,
    pub latest_message_id: Id,
    /// A favorite sender wrote one of its messages (0053).
    #[serde(default)]
    pub favorite: bool,
}

/// Everything exchanged with one person, across all of their addresses.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersonSummary {
    /// The contact these addresses belong to, if any. Its other addresses are
    /// included in `addresses`.
    pub contact_id: Option<Id>,
    /// The contact's name, else the name they use most often.
    pub name: Option<String>,
    pub addresses: Vec<Address>,
    /// Messages from them.
    pub received: u32,
    /// Messages you sent them (To, Cc or Bcc).
    pub sent: u32,
    /// Conversations they are in (same as a `with:` search).
    pub threads: u32,
    /// Messages from them with attachments.
    pub attachments: u32,
    pub first_date: Option<DateTime<Utc>>,
    pub last_date: Option<DateTime<Utc>>,
    /// Events they organize or attend, newest first (empty when calendar access is off).
    pub events: Vec<PersonEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonEvent {
    pub event_id: Id,
    pub title: String,
    /// For a recurring event, when the series starts.
    pub start: DateTime<Utc>,
    pub recurring: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub filename: String,
    pub mime_type: String,
    pub size: u64,
    /// Part of the message as shown, not a file to list: a picture its HTML
    /// shows in place, or its AMP version. The one rule for
    /// what counts as an attachment (0093). What the sender marked "inline"
    /// doesn't decide it: Apple Mail marks documents that way.
    pub inline: bool,
    pub content_id: Option<String>,
    /// Executable or script-like content (HTML pages, programs, macro documents).
    #[serde(default)]
    pub risky: bool,
}

impl Attachment {
    /// Whether a forward carries it: every attachment, and the pictures the
    /// message shows in place, which a plain text forward can't (0093).
    /// One that keeps the original's layout shows those in place too (0094).
    pub fn forwarded(&self) -> bool {
        !self.inline || self.mime_type.starts_with("image/")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDetail {
    #[serde(flatten)]
    pub summary: MessageSummary,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub message_id_header: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub text_body: String,
    /// Sanitized HTML, safe to render in a sandboxed iframe. Remote images are
    /// rewritten to placeholders unless allowed for this sender.
    pub html_body: Option<String>,
    pub remote_images_blocked: bool,
    /// Whether the message may load remote content (allowed for its sender,
    /// or this once). When false the client must block it too, not rely on
    /// the sanitizer having found every remote reference.
    #[serde(default)]
    pub remote_images_allowed: bool,
    pub attachments: Vec<Attachment>,
    /// Body content is still being fetched.
    pub body_pending: bool,
    /// Calendar invitation carried by this message (iMIP), if any.
    #[serde(default)]
    pub invite: Option<Invite>,
    /// Signs this message may be phishing or unsafe, computed by the core.
    #[serde(default)]
    pub warnings: Vec<MessageWarning>,
    /// Links to ask about when clicked, because their text names another domain.
    #[serde(default)]
    pub deceptive_links: Vec<DeceptiveLink>,
    /// How to unsubscribe, from the List-Unsubscribe header.
    #[serde(default)]
    pub unsubscribe: Option<Unsubscribe>,
    /// List or machine-sent mail nobody expects a reply to: its headers say
    /// so, or replies would go to a no-reply or tokenized machine address —
    /// unless the body has a helpdesk "reply above this line" marker.
    #[serde(default)]
    pub bulk: bool,
    /// The user's standing verdict on the sender, if any.
    #[serde(default)]
    pub sender_verdict: Option<SenderVerdict>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningKind {
    /// SPF/DKIM/DMARC checks by the receiving server failed.
    AuthFailed,
    /// The display name matches someone you correspond with, but the address doesn't.
    Impersonation,
    /// Replies would go to a different domain than the sender's.
    ReplyTo,
    /// A link's text shows one domain but it goes to another.
    DeceptiveLink,
    RiskyAttachment,
    /// A calendar invitation from someone you've never written to.
    UnknownInviter,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageWarning {
    pub kind: WarningKind,
    pub message: String,
}

/// A link whose text shows one domain but which goes to another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeceptiveLink {
    /// The link's address, as a click on it reports it.
    pub url: String,
    /// The host its text shows.
    pub shown: String,
    /// The host it really goes to.
    pub actual: String,
}

/// Unsubscribe methods a message offers (RFC 2369 / RFC 8058).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsubscribe {
    /// https URL to open, or to POST to when `one_click`.
    pub url: Option<String>,
    /// Only set when it names exactly one valid address; `email` says what it sends.
    pub mailto: Option<String>,
    /// The sender supports RFC 8058 one-click unsubscribe at `url`.
    pub one_click: bool,
    /// The email `mailto` would send, so the user sees it before confirming.
    #[serde(default)]
    pub email: Option<UnsubscribeEmail>,
}

/// An unsubscribe request sent by email, exactly as it would be sent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsubscribeEmail {
    pub to: String,
    pub subject: String,
    pub body: String,
    /// `to` is on a different domain than the sender's From. List services
    /// do this legitimately, but it is worth showing.
    #[serde(default)]
    pub other_domain: bool,
}

/// A standing decision about every message from one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SenderVerdict {
    /// Always goes to Spam.
    Spam,
    /// Never goes to Spam.
    NotSpam,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SenderRule {
    pub email: String,
    pub verdict: SenderVerdict,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invite {
    pub uid: String,
    /// REQUEST, CANCEL, REPLY...
    pub method: String,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    pub location: String,
    pub organizer: Option<Address>,
    pub my_status: Option<PartStat>,
    /// The matching event in one of the user's calendars, if synced.
    pub event_id: Option<Id>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Thread {
    pub thread_id: Id,
    pub account_id: Id,
    pub subject: String,
    pub messages: Vec<MessageDetail>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ThreadQuery {
    /// Specific mailbox.
    pub mailbox_id: Option<Id>,
    /// Unified view across accounts by role (e.g. all inboxes).
    pub role: Option<MailboxRole>,
    pub account_id: Option<Id>,
    /// A smart folder: its saved search, narrowed by `search` if given.
    #[serde(default)]
    pub smart_folder_id: Option<Id>,
    /// Search query (supports from:, to:, with:, subject:, has:attachment,
    /// has:pdf (a kind such as presentation, or any extension), filename:,
    /// is:unread/read, is:flagged/unflagged, is:favorite, before:, after:,
    /// newer_than:7d, older_than:1y, in:, in:anywhere, account:). from:, to:,
    /// with:, in: and account: take a comma-separated list; a full address
    /// matches exactly. Every term must hold; a leading `-` leaves out threads
    /// with any message matching it.
    pub search: Option<String>,
    pub limit: Option<u32>,
    /// Keyset paging: threads older than this `last_date`...
    pub before: Option<DateTime<Utc>>,
    /// ...or at exactly that date with a smaller thread id (ties are common).
    #[serde(default)]
    pub before_id: Option<Id>,
    /// Offset paging (random access for windowed lists).
    #[serde(default)]
    pub offset: Option<u32>,
    /// Conversations to keep listed while the user has them open: `is:unread`
    /// and `is:flagged` still hold for them after they're read or unflagged,
    /// so reading a conversation in an unread view doesn't drop it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep_thread_ids: Vec<Id>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Draft {
    /// Local draft id; None for a new draft.
    pub id: Option<Id>,
    pub account_id: Id,
    /// The address to send from: the account's own or one of its send-as
    /// addresses (0072). None: the account's own.
    #[serde(default)]
    pub from: Option<Address>,
    pub to: Vec<Address>,
    #[serde(default)]
    pub cc: Vec<Address>,
    #[serde(default)]
    pub bcc: Vec<Address>,
    pub subject: String,
    pub body_text: String,
    #[serde(default)]
    pub body_html: Option<String>,
    /// Local message id this replies to (sets In-Reply-To/References).
    #[serde(default)]
    pub in_reply_to: Option<Id>,
    /// Local message id this forwards (attachments are carried over).
    #[serde(default)]
    pub forward_of: Option<Id>,
    /// Put the message this replies to or forwards below the text when it's
    /// sent, as it looks (0094). `body_text` then holds only what was typed.
    #[serde(default)]
    pub include_original: bool,
    /// Ids of the forwarded message's attachments to leave out.
    #[serde(default)]
    pub leave_out: Vec<Id>,
    #[serde(default)]
    pub attachments: Vec<OutgoingAttachment>,
}

/// The message a reply or forward passes on, to show in the composer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OriginalMessage {
    /// The line or header block above it, then the message itself, sanitized
    /// for display. None when it goes out as plain text.
    pub html: Option<String>,
    /// The same as quoted plain text, to edit instead.
    pub text: String,
    pub remote_images_allowed: bool,
    pub remote_images_blocked: bool,
    /// What a forward carries: its files, and pictures (`inline`) that are
    /// files only if the original goes out as plain text.
    pub attachments: Vec<Attachment>,
}

/// A message from Drafts, opened to finish it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditableDraft {
    #[serde(flatten)]
    pub draft: Draft,
    /// The message has formatting the composer can't edit, which `draft`
    /// leaves out, so saving it would lose them (0091).
    #[serde(default)]
    pub loses_formatting: bool,
    /// Names the draft as it's saved, for `Command::Send`.
    #[serde(default)]
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutgoingAttachment {
    pub filename: String,
    pub mime_type: String,
    /// Base64 content.
    pub data_base64: String,
    /// A picture `body_html` shows in place, as `cid:` and this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
}

/// A saved search shown under Mail in the sidebar. It searches every folder
/// of every account (Trash and Junk only with `in:anywhere`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SmartFolder {
    /// Empty when creating one.
    #[serde(default)]
    pub id: Id,
    pub name: String,
    /// A search in the search box's language (see [`ThreadQuery::search`]).
    pub query: String,
    #[serde(default)]
    pub badge: SmartBadge,
    /// The number the badge shows (filled in by `ListSmartFolders`).
    #[serde(default)]
    pub count: u32,
}

/// What a smart folder's sidebar badge counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartBadge {
    /// Conversations with unread mail.
    #[default]
    Unread,
    /// All matching conversations.
    Total,
    None,
}
