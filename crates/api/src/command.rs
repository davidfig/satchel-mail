// SPDX-License-Identifier: MIT OR Apache-2.0
//! Commands: everything a client can ask the core to do.

use super::*;

/// Every request a client can make. Serialized as `{"cmd": "...", "args": {...}}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", content = "args", rename_all = "snake_case")]
pub enum Command {
    // accounts
    ListAccounts,
    TestAccount { config: AccountConfig, credential: Credential },
    AddAccount { config: AccountConfig, credential: Credential },
    RemoveAccount { account_id: Id },
    /// Change server settings (and optionally the credential) of an account.
    UpdateAccount { account_id: Id, config: AccountConfig, credential: Option<Credential> },
    /// Replace an account's send-as addresses (0072). `smtp_credentials`
    /// holds new passwords for their SMTP servers, keyed by address; an
    /// address left out keeps its saved one.
    SetSendAs {
        account_id: Id,
        send_as: Vec<SendAs>,
        #[serde(default)]
        smtp_credentials: std::collections::BTreeMap<String, Credential>,
    },
    /// Begin an OAuth flow; returns {auth_url}. The host completes it.
    StartOAuth { provider: ProviderKind },
    SyncNow { account_id: Option<Id> },

    // mail reads
    ListMailboxes { account_id: Option<Id> },
    // folders (user scope only)
    /// New folder (or label) in an account, at the top level or inside
    /// `parent_id` (one of its own folders). Returns the Mailbox.
    CreateMailbox { account_id: Id, name: String, parent_id: Option<Id> },
    /// Rename a folder and/or move it under another of the account's folders
    /// (`parent_id: null` = top level). Its subfolders come along.
    UpdateMailbox { mailbox_id: Id, name: String, parent_id: Option<Id> },
    /// Delete an empty-of-subfolders folder. Its messages move to Trash first
    /// (labels: the label just goes). Returns {moved_to_trash}.
    DeleteMailbox { mailbox_id: Id },
    /// Smart folders in sidebar order, with their badge counts.
    ListSmartFolders,
    // smart folders (user scope only)
    /// Create (no id) or update a smart folder. Returns the SmartFolder.
    SaveSmartFolder { folder: SmartFolder },
    /// Remove a smart folder. Its mail is untouched.
    DeleteSmartFolder { id: Id },
    /// Put the smart folders in this order.
    ReorderSmartFolders { ids: Vec<Id> },
    ListThreads { query: ThreadQuery },
    /// Total matching threads (for list sizing); ignores paging fields.
    CountThreads { query: ThreadQuery },
    GetThread { thread_id: Id },
    GetMessage { message_id: Id },
    /// Raw RFC 822 source.
    GetRawMessage { message_id: Id },
    /// Returns {filename, mime_type, data_base64} or for agents extracted text.
    GetAttachment { message_id: Id, attachment_id: String },
    LoadRemoteImages { message_id: Id, always_for_sender: bool },

    // mail writes (user scope only)
    SetFlags { message_ids: Vec<Id>, seen: Option<bool>, flagged: Option<bool> },
    /// Mark every unread message in one mailbox, in every mailbox with a
    /// role, or in the conversations a smart folder lists, as read. Returns
    /// {message_ids} (what changed, for undo).
    MarkAllRead {
        mailbox_id: Option<Id>,
        role: Option<MailboxRole>,
        #[serde(default)]
        smart_folder_id: Option<Id>,
    },
    /// Permanently delete everything in a Spam or Trash folder, or in every
    /// one with that role. Returns {deleted}.
    EmptyMailbox { mailbox_id: Option<Id>, role: Option<MailboxRole> },
    /// Move, Archive and Trash return {ok, undo}: where each message (and
    /// each of its copies) was before, to hand to `Restore`. If every message is
    /// in Trash already, Trash deletes them for good, but only with `forever`,
    /// which says the user agreed to that (0104). It also returns `deleted`,
    /// and `deletable` and `staying`: without `forever`, how many it would have
    /// deleted, and how many would stay in Trash as they have another label.
    Move { message_ids: Vec<Id>, mailbox_id: Id },
    Archive { message_ids: Vec<Id> },
    Trash {
        message_ids: Vec<Id>,
        #[serde(default)]
        forever: bool,
    },
    /// Move the drafts in these conversations to Trash, and nothing else in
    /// them: what Delete does in Drafts (0101). Returns {ok, undo}, as Trash does.
    TrashDrafts { thread_ids: Vec<Id> },
    /// Move just this draft to Trash: what Discard does to one the composer
    /// can't bring back (0102). Returns {ok, undo}; `undo` is empty if it was
    /// in Trash already, or gone.
    TrashDraft { message_id: Id },
    /// Put messages back where they were filed: undoes Move, Archive or
    /// Trash. Messages deleted for good since are skipped.
    Restore { placements: Vec<Placement> },
    SetLabels { message_ids: Vec<Id>, add: Vec<Id>, remove: Vec<Id> },
    /// Move to Spam and send all future mail from these senders there.
    MarkSpam { message_ids: Vec<Id> },
    /// Move back to the inbox and never send these senders to Spam again.
    MarkNotSpam { message_ids: Vec<Id> },
    ListSenderRules,
    /// Set or (with `verdict: null`) remove the rule for one address.
    SetSenderRule { email: String, verdict: Option<SenderVerdict> },
    /// Favorite sender addresses (lowercase), sorted (0053).
    ListFavoriteSenders,
    /// Add addresses to the favorites, or remove them: all of one person's
    /// addresses at once. Their conversations are highlighted and match
    /// `is:favorite`.
    SetFavoriteSenders { emails: Vec<String>, favorite: bool },
    /// Unsubscribe using the message's List-Unsubscribe header. Returns
    /// {via: "one_click" | "email" | "browser", url?}; "browser" means the
    /// client should open `url`.
    Unsubscribe { message_id: Id },
    /// Returns {draft_id, version}; `version` names what was saved, for `Send`.
    SaveDraft { draft: Draft },
    DeleteDraft { draft_id: Id },
    ListDrafts,
    /// A message in Drafts as an editable draft: Satchel's own draft, or (for
    /// one written in another client) a new local draft that replaces the
    /// server copy when saved or sent.
    EditDraft { message_id: Id },
    /// `version` is what the client last saved or opened. If the saved draft is
    /// no longer that, nothing is sent and it answers `Conflict` (0100).
    Send {
        draft: Draft,
        #[serde(default)]
        version: Option<String>,
    },
    /// Builds a reply/forward template for the composer.
    /// `include_original` asks for one that carries the original as it looks
    /// (`Draft::include_original`) instead of quoted in its text.
    ComposeReply {
        message_id: Id,
        mode: ReplyMode,
        #[serde(default)]
        include_original: bool,
    },
    /// The message a reply or forward passes on, as the composer shows it.
    GetOriginal { message_id: Id, forward: bool },
    /// Address autocomplete from known correspondents.
    SuggestAddresses { prefix: String },
    /// Summary of what you have exchanged with one person, given any of their
    /// addresses (a contact's other addresses are added). List their
    /// conversations with a `with:` search over the returned addresses.
    GetPerson { emails: Vec<String> },

    // calendar
    ListCalendars,
    SetCalendarVisible { calendar_id: Id, visible: bool },
    ListEvents { from: DateTime<Utc>, to: DateTime<Utc>, calendar_ids: Option<Vec<Id>> },
    /// With `recurrence_id`, that occurrence of a repeating event, at its
    /// own time and with the series' rule: the event to change in an
    /// `UpdateEvent` with an `occurrence`.
    GetEvent {
        event_id: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recurrence_id: Option<DateTime<Utc>>,
    },
    CreateEvent { event: Event },
    /// With `occurrence`, a change to one occurrence of a repeating event
    /// (or it and those after it); without, to the event as a whole.
    UpdateEvent {
        event: Event,
        #[serde(default)]
        occurrence: Option<OccurrenceEdit>,
    },
    DeleteEvent {
        event_id: Id,
        #[serde(default)]
        occurrence: Option<OccurrenceEdit>,
    },
    RespondToInvite { event_id: Id, response: PartStat },
    /// Respond to an invitation received by email (adds it to a calendar or emails a reply).
    RespondToEmailInvite { message_id: Id, response: PartStat },
    FindFreeTime {
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        duration_minutes: u32,
        /// Working hours in local time, e.g. 9..17.
        day_start_hour: Option<u32>,
        day_end_hour: Option<u32>,
        timezone: Option<String>,
    },
    /// Calendar alerts that have gone off and are still open, oldest first (0056).
    ListAlerts,
    /// Alerts that will go off by `until` (at most two weeks ahead), for a
    /// host to schedule with the OS (0057).
    ListUpcomingAlerts { until: DateTime<Utc> },
    /// Show an alert again at `until`. Works on an upcoming alert too.
    SnoozeAlert { alert_id: Id, until: DateTime<Utc> },
    /// Dismiss one alert, or (`alert_id: null`) every open one.
    DismissAlert { alert_id: Option<Id> },
    /// Places for an event's location: ones you've used, then (if the user
    /// turned on `look_up_places`) a lookup with the host's place service.
    SuggestLocations { query: String },

    // contacts
    /// Contacts sorted by name, optionally filtered by name, address or organization.
    ListContacts { search: Option<String>, limit: Option<u32> },
    GetContact { contact_id: Id },
    ListAddressBooks,
    /// Create (no id) or update a contact. `address_book_id` also saves it to
    /// that server address book (it is local-only otherwise).
    SaveContact { contact: Contact, address_book_id: Option<Id> },
    /// Delete a contact (from its server address books too). Automatic
    /// generation never brings it back.
    DeleteContact { contact_id: Id },
    /// Merge the other contacts into the first one.
    MergeContacts { contact_ids: Vec<Id> },

    // proposals
    ListProposals { status: Option<ProposalStatus> },
    GetProposal { proposal_id: Id },
    /// Agent scope: submit a proposal.
    CreateProposal { action: ProposalAction, rationale: String, source_thread_ids: Vec<Id> },
    /// Agent scope: a new proposal in place of one of the agent's own that
    /// is still waiting; the old one is withdrawn. Returns the new proposal.
    ReplaceProposal { proposal_id: Id, action: ProposalAction, rationale: String, source_thread_ids: Vec<Id> },
    /// Agent scope: take back one of the agent's own proposals that is
    /// still waiting.
    WithdrawProposal { proposal_id: Id },
    /// User scope. `edited` replaces the action before applying.
    ApproveProposal { proposal_id: Id, edited: Option<ProposalAction> },
    RejectProposal { proposal_id: Id, note: Option<String> },

    // agents
    ListAgents,
    /// Returns {agent, token}. The token is shown once.
    CreateAgent { name: String, policy: AgentPolicy },
    UpdateAgent { agent_id: Id, name: Option<String>, policy: Option<AgentPolicy> },
    RevokeAgent { agent_id: Id },
    /// Returns {agent, token}: a new token for an agent, e.g. one that came
    /// from another computer with none (0080). Earlier tokens stop working.
    NewAgentToken { agent_id: Id },

    // settings sync between computers (0080)
    /// Returns [`FolderSync`].
    GetSync,
    /// Start syncing through `folder` with a new key. Returns {code}, the sync
    /// code other computers join with (shown once). Refused if the folder
    /// already holds a sync: join it instead.
    EnableSync { folder: String },
    /// Join the sync in `folder` with the code from another computer.
    JoinSync { folder: String, code: String },
    /// Stop syncing on this computer. Its file is removed from the folder.
    DisableSync,
    /// Run a sync pass now. Returns [`FolderSync`].
    SyncSettingsNow,

    // misc
    GetSettings,
    UpdateSettings { settings: Settings },
    ListAudit { limit: Option<u32> },
    ListOutbox,
    RetryOutbox { id: Id },
    /// Returns basic info about the running core.
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyMode {
    Reply,
    ReplyAll,
    Forward,
}

impl Command {
    /// Commands an AI agent may issue. Everything else requires the user scope.
    pub fn allowed_for_agent(&self) -> bool {
        matches!(
            self,
            Command::ListAccounts
                | Command::ListMailboxes { .. }
                | Command::ListSmartFolders
                | Command::ListThreads { .. }
                | Command::CountThreads { .. }
                | Command::GetThread { .. }
                | Command::GetMessage { .. }
                | Command::GetAttachment { .. }
                | Command::ListCalendars
                | Command::ListEvents { .. }
                | Command::GetEvent { .. }
                | Command::FindFreeTime { .. }
                | Command::ListContacts { .. }
                | Command::GetContact { .. }
                | Command::ListAddressBooks
                | Command::CreateProposal { .. }
                | Command::ReplaceProposal { .. }
                | Command::WithdrawProposal { .. }
                | Command::GetProposal { .. }
                | Command::ListProposals { .. }
                | Command::Info
        )
    }
}
