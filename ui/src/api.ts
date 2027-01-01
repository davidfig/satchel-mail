// Typed wrappers over the command schema.

import { transport } from './transport';
import type {
  Account,
  Address,
  AccountConfig,
  AddressBook,
  Agent,
  AgentPolicy,
  AuditEntry,
  FolderSync,
  CalEvent,
  Calendar,
  CalendarAlert,
  Contact,
  Credential,
  Draft,
  EditableDraft,
  FreeSlot,
  Id,
  ISODate,
  Mailbox,
  MailboxRole,
  MessageDetail,
  Moved,
  Occurrence,
  OccurrenceEdit,
  OriginalMessage,
  OutboxItem,
  PartStat,
  Placement,
  PlaceSuggestion,
  PersonSummary,
  Proposal,
  ProposalAction,
  ProposalStatus,
  ProviderKind,
  ReplyMode,
  SendAs,
  SenderRule,
  SenderVerdict,
  Settings,
  SmartFolder,
  Thread,
  ThreadQuery,
  ThreadSummary,
} from './types';

const call = <T>(cmd: string, args?: unknown) => transport.invoke<T>(cmd, args);

export const api = {
  /** `places_service`: who looks up places when that's turned on ("Apple Maps"), or null. */
  info: () => call<{ version: string; mode: string; data_dir: string; mirror_root: string; places_service: string | null }>('info'),

  listAccounts: () => call<Account[]>('list_accounts'),
  testAccount: (config: AccountConfig, credential: Credential) => call<{ ok: boolean }>('test_account', { config, credential }),
  addAccount: (config: AccountConfig, credential: Credential) => call<Account>('add_account', { config, credential }),
  removeAccount: (account_id: Id) => call('remove_account', { account_id }),
  updateAccount: (account_id: Id, config: AccountConfig, credential: Credential | null) => call<Account>('update_account', { account_id, config, credential }),
  /** `smtp_credentials`: new SMTP passwords by address; others keep theirs. */
  setSendAs: (account_id: Id, send_as: SendAs[], smtp_credentials: Record<string, Credential>) =>
    call<Account>('set_send_as', { account_id, send_as, smtp_credentials }),
  startOAuth: (provider: ProviderKind) => call<{ auth_url: string }>('start_o_auth', { provider }),
  syncNow: (account_id: Id | null = null) => call('sync_now', { account_id }),

  listMailboxes: (account_id: Id | null = null) => call<Mailbox[]>('list_mailboxes', { account_id }),
  listSmartFolders: () => call<SmartFolder[]>('list_smart_folders'),
  saveSmartFolder: (folder: SmartFolder) => call<SmartFolder>('save_smart_folder', { folder }),
  deleteSmartFolder: (id: Id) => call('delete_smart_folder', { id }),
  reorderSmartFolders: (ids: Id[]) => call('reorder_smart_folders', { ids }),
  listThreads: (query: ThreadQuery) => call<ThreadSummary[]>('list_threads', { query }),
  countThreads: (query: ThreadQuery) => call<{ total: number }>('count_threads', { query }),
  getThread: (thread_id: Id) => call<Thread>('get_thread', { thread_id }),
  getMessage: (message_id: Id) => call<MessageDetail>('get_message', { message_id }),
  getRaw: (message_id: Id) => call<{ raw: string }>('get_raw_message', { message_id }),
  getAttachment: (message_id: Id, attachment_id: string) =>
    call<{ filename: string; mime_type: string; data_base64: string }>('get_attachment', { message_id, attachment_id }),
  loadRemoteImages: (message_id: Id, always_for_sender: boolean) => call<MessageDetail>('load_remote_images', { message_id, always_for_sender }),

  setFlags: (message_ids: Id[], seen: boolean | null, flagged: boolean | null) => call('set_flags', { message_ids, seen, flagged }),
  createMailbox: (account_id: Id, name: string, parent_id: Id | null) => call<Mailbox>('create_mailbox', { account_id, name, parent_id }),
  updateMailbox: (mailbox_id: Id, name: string, parent_id: Id | null) => call<Mailbox>('update_mailbox', { mailbox_id, name, parent_id }),
  deleteMailbox: (mailbox_id: Id) => call<{ moved_to_trash: number }>('delete_mailbox', { mailbox_id }),
  markAllRead: (mailbox_id: Id | null, role: MailboxRole | null, smart_folder_id: Id | null = null) =>
    call<{ message_ids: Id[] }>('mark_all_read', { mailbox_id, role, smart_folder_id }),
  emptyMailbox: (mailbox_id: Id | null, role: MailboxRole | null) => call<{ deleted: number }>('empty_mailbox', { mailbox_id, role }),
  move: (message_ids: Id[], mailbox_id: Id) => call<Moved>('move', { message_ids, mailbox_id }),
  archive: (message_ids: Id[]) => call<Moved>('archive', { message_ids }),
  /** Mail all in Trash already is deleted for good, but only with `forever`:
   *  the user agreed to it (0104). */
  trash: (message_ids: Id[], forever = false) => call<Moved>('trash', { message_ids, forever }),
  /** Moves only the drafts in these conversations to Trash (0101). */
  trashDrafts: (thread_ids: Id[]) => call<Moved>('trash_drafts', { thread_ids }),
  /** Moves one draft to Trash, leaving any copy it has (0102). */
  trashDraft: (message_id: Id) => call<Moved>('trash_draft', { message_id }),
  /** Puts messages back where a move, archive or delete found them. */
  restore: (placements: Placement[]) => call('restore', { placements }),
  setLabels: (message_ids: Id[], add: Id[], remove: Id[]) => call('set_labels', { message_ids, add, remove }),
  markSpam: (message_ids: Id[]) => call<{ senders: string[]; also_moved: number; invites_removed?: number }>('mark_spam', { message_ids }),
  markNotSpam: (message_ids: Id[]) => call<{ senders: string[]; also_moved: number }>('mark_not_spam', { message_ids }),
  listSenderRules: () => call<SenderRule[]>('list_sender_rules'),
  setSenderRule: (email: string, verdict: SenderVerdict | null) => call('set_sender_rule', { email, verdict }),
  listFavoriteSenders: () => call<string[]>('list_favorite_senders'),
  setFavoriteSenders: (emails: string[], favorite: boolean) => call('set_favorite_senders', { emails, favorite }),
  unsubscribe: (message_id: Id) => call<{ via: 'one_click' | 'email' | 'browser'; url?: string; to?: string }>('unsubscribe', { message_id }),
  saveDraft: (draft: Draft) => call<{ draft_id: Id; version: string }>('save_draft', { draft }),
  deleteDraft: (draft_id: Id) => call('delete_draft', { draft_id }),
  listDrafts: () => call<Draft[]>('list_drafts'),
  editDraft: (message_id: Id) => call<EditableDraft>('edit_draft', { message_id }),
  /** `version` is what was last saved or opened: if the saved draft isn't that any more, it answers `conflict` (0100). */
  send: (draft: Draft, version?: string) => call<{ op_id: Id }>('send', { draft, version }),
  composeReply: (message_id: Id, mode: ReplyMode) => call<Draft>('compose_reply', { message_id, mode, include_original: true }),
  getOriginal: (message_id: Id, forward: boolean) => call<OriginalMessage>('get_original', { message_id, forward }),
  suggestAddresses: (prefix: string) => call<Address[]>('suggest_addresses', { prefix }),
  getPerson: (emails: string[]) => call<PersonSummary>('get_person', { emails }),

  listCalendars: () => call<Calendar[]>('list_calendars'),
  setCalendarVisible: (calendar_id: Id, visible: boolean) => call('set_calendar_visible', { calendar_id, visible }),
  listEvents: (from: string, to: string, calendar_ids: Id[] | null = null) => call<Occurrence[]>('list_events', { from, to, calendar_ids }),
  /** With `recurrence_id`, that occurrence of a repeating event, at its own time. */
  getEvent: (event_id: Id, recurrence_id?: ISODate) => call<CalEvent>('get_event', { event_id, recurrence_id }),
  createEvent: (event: CalEvent) => call<CalEvent>('create_event', { event }),
  updateEvent: (event: CalEvent, occurrence?: OccurrenceEdit) => call<CalEvent>('update_event', { event, occurrence }),
  deleteEvent: (event_id: Id, occurrence?: OccurrenceEdit) => call('delete_event', { event_id, occurrence }),
  respondToInvite: (event_id: Id, response: PartStat) => call('respond_to_invite', { event_id, response }),
  listAlerts: () => call<CalendarAlert[]>('list_alerts'),
  snoozeAlert: (alert_id: Id, until: string) => call('snooze_alert', { alert_id, until }),
  /** `null` dismisses every open alert. */
  dismissAlert: (alert_id: Id | null) => call('dismiss_alert', { alert_id }),
  respondToEmailInvite: (message_id: Id, response: PartStat) => call<{ ok: boolean; via: string }>('respond_to_email_invite', { message_id, response }),
  suggestLocations: (query: string) => call<PlaceSuggestion[]>('suggest_locations', { query }),
  findFreeTime: (from: string, to: string, duration_minutes: number, timezone: string) =>
    call<FreeSlot[]>('find_free_time', { from, to, duration_minutes, day_start_hour: 9, day_end_hour: 17, timezone }),

  listContacts: (search: string | null = null, limit: number | null = null) => call<Contact[]>('list_contacts', { search, limit }),
  getContact: (contact_id: Id) => call<Contact>('get_contact', { contact_id }),
  listAddressBooks: () => call<AddressBook[]>('list_address_books'),
  saveContact: (contact: Contact, address_book_id: Id | null = null) => call<Contact>('save_contact', { contact, address_book_id }),
  deleteContact: (contact_id: Id) => call('delete_contact', { contact_id }),
  mergeContacts: (contact_ids: Id[]) => call<Contact>('merge_contacts', { contact_ids }),

  listProposals: (status: ProposalStatus | null = null) => call<Proposal[]>('list_proposals', { status }),
  approveProposal: (proposal_id: Id, edited: ProposalAction | null = null) =>
    call<{ ok: boolean; draft_id?: Id; version?: string; event_id?: Id; contact_id?: Id }>('approve_proposal', { proposal_id, edited }),
  rejectProposal: (proposal_id: Id, note: string | null) => call('reject_proposal', { proposal_id, note }),

  listAgents: () => call<Agent[]>('list_agents'),
  createAgent: (name: string, policy: AgentPolicy) => call<{ agent: Agent; token: string }>('create_agent', { name, policy }),
  updateAgent: (agent_id: Id, name: string | null, policy: AgentPolicy | null) => call<Agent>('update_agent', { agent_id, name, policy }),
  revokeAgent: (agent_id: Id) => call('revoke_agent', { agent_id }),
  newAgentToken: (agent_id: Id) => call<{ agent: Agent; token: string }>('new_agent_token', { agent_id }),

  getSync: () => call<FolderSync>('get_sync'),
  enableSync: (folder: string) => call<{ code: string }>('enable_sync', { folder }),
  joinSync: (folder: string, code: string) => call<FolderSync>('join_sync', { folder, code }),
  disableSync: () => call<FolderSync>('disable_sync'),
  syncSettingsNow: () => call<FolderSync>('sync_settings_now'),

  getSettings: () => call<Settings>('get_settings'),
  updateSettings: (settings: Settings) => call<Settings>('update_settings', { settings }),
  listAudit: (limit = 200) => call<AuditEntry[]>('list_audit', { limit }),
  listOutbox: () => call<OutboxItem[]>('list_outbox'),
  retryOutbox: (id: Id) => call('retry_outbox', { id }),
};
