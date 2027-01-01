import type { PartStat } from './calendar';
import type { Address, Id, ISODate } from './common';

export type MailboxRole = 'inbox' | 'sent' | 'drafts' | 'trash' | 'junk' | 'archive' | 'all' | 'flagged' | 'important' | 'custom';

export interface Mailbox {
  id: Id;
  account_id: Id;
  name: string;
  path: string;
  role: MailboxRole;
  is_label: boolean;
  unread: number;
  total: number;
}

export interface Flags {
  seen: boolean;
  flagged: boolean;
  answered: boolean;
  draft: boolean;
}

/** Where a message is filed, so a move can be undone (`restore`). */
export interface Placement {
  message_id: Id;
  mailbox_ids: Id[];
}

/** What move, archive and trash return: where things were, for undo. */
export interface Moved {
  ok: true;
  undo: Placement[];
  /** Trash only (0104): how many were deleted for good; or, as the user
   *  hadn't agreed to that, how many would be and how many would stay. */
  deleted?: number;
  deletable?: number;
  staying?: number;
}

export interface ThreadSummary {
  thread_id: Id;
  account_id: Id;
  subject: string;
  participants: Address[];
  last_date: ISODate;
  message_count: number;
  unread_count: number;
  flagged: boolean;
  has_attachments: boolean;
  snippet: string;
  mailbox_ids: Id[];
  latest_message_id: Id;
  /** A favorite sender wrote one of its messages (0053). */
  favorite: boolean;
}

export interface Attachment {
  id: string;
  filename: string;
  mime_type: string;
  size: number;
  /** Shown as part of the message, so not listed as a file (0093). */
  inline: boolean;
  content_id: string | null;
  /** Can run code or imitate a sign-in page. */
  risky?: boolean;
}

export type WarningKind = 'auth_failed' | 'impersonation' | 'reply_to' | 'deceptive_link' | 'risky_attachment' | 'unknown_inviter';

export interface MessageWarning {
  kind: WarningKind;
  message: string;
}

/** A link whose text shows one domain but which goes to another. */
export interface DeceptiveLink {
  /** The link's address, as a click on it reports it. */
  url: string;
  /** The host its text shows. */
  shown: string;
  /** The host it really goes to. */
  actual: string;
}

export interface Unsubscribe {
  url: string | null;
  /** Only set when it names exactly one valid address. */
  mailto: string | null;
  one_click: boolean;
  /** What `mailto` sends, to show before confirming. */
  email?: UnsubscribeEmail | null;
}

/** An unsubscribe email exactly as it would be sent. */
export interface UnsubscribeEmail {
  to: string;
  subject: string;
  body: string;
  /** `to` is on another domain than the sender's From. */
  other_domain: boolean;
}

export type SenderVerdict = 'spam' | 'not_spam';

export interface SenderRule {
  email: string;
  verdict: SenderVerdict;
  created_at: ISODate;
}

export interface MessageDetail {
  id: Id;
  account_id: Id;
  thread_id: Id;
  subject: string;
  from: Address | null;
  to: Address[];
  date: ISODate;
  snippet: string;
  flags: Flags;
  mailbox_ids: Id[];
  has_attachments: boolean;
  cc: Address[];
  bcc: Address[];
  reply_to: Address[];
  message_id_header: string | null;
  in_reply_to: string | null;
  references: string[];
  text_body: string;
  html_body: string | null;
  remote_images_blocked: boolean;
  /** May load remote content; when false the frame blocks it too. */
  remote_images_allowed: boolean;
  attachments: Attachment[];
  body_pending: boolean;
  invite?: Invite | null;
  warnings?: MessageWarning[];
  /** Links to ask about when clicked, because their text names another domain. */
  deceptive_links?: DeceptiveLink[];
  unsubscribe?: Unsubscribe | null;
  /** List or machine-sent mail nobody expects a reply to (headers or a no-reply/tokenized reply address), unless it has a helpdesk "reply above this line" marker. */
  bulk?: boolean;
  sender_verdict?: SenderVerdict | null;
}

export interface Invite {
  uid: string;
  method: string;
  title: string;
  start: ISODate;
  end: ISODate;
  all_day: boolean;
  location: string;
  organizer: Address | null;
  my_status: PartStat | null;
  event_id: Id | null;
}

export interface Thread {
  thread_id: Id;
  account_id: Id;
  subject: string;
  messages: MessageDetail[];
}

export interface ThreadQuery {
  mailbox_id?: Id | null;
  role?: MailboxRole | null;
  account_id?: Id | null;
  /** A smart folder: its saved search, narrowed by `search` if given. */
  smart_folder_id?: Id | null;
  search?: string | null;
  limit?: number | null;
  before?: ISODate | null;
  before_id?: Id | null;
  offset?: number | null;
  /** Conversations open in this visit: `is:unread` and `is:flagged` still
   *  hold for them after they're read or unflagged. */
  keep_thread_ids?: Id[];
}

export interface OutgoingAttachment {
  filename: string;
  mime_type: string;
  data_base64: string;
  /** A picture `body_html` shows in place, as `cid:` and this. */
  content_id?: string | null;
}

export interface Draft {
  id?: Id | null;
  account_id: Id;
  /** The account's own address or one of its send-as addresses; null: its own. */
  from?: Address | null;
  to: Address[];
  cc: Address[];
  bcc: Address[];
  subject: string;
  body_text: string;
  body_html?: string | null;
  in_reply_to?: Id | null;
  forward_of?: Id | null;
  /** The message this replies to or forwards goes below the text as it looks
   *  (0094); `body_text` holds only what was typed. */
  include_original?: boolean;
  /** Ids of the forwarded message's attachments to leave out. */
  leave_out?: Id[];
  attachments: OutgoingAttachment[];
}

/** The message a reply or forward passes on, as the composer shows it. */
export interface OriginalMessage {
  /** Sanitized; null when it goes out as plain text. */
  html: string | null;
  /** The same as quoted plain text, to edit instead. */
  text: string;
  remote_images_allowed: boolean;
  remote_images_blocked: boolean;
  /** What a forward carries. Pictures (`inline`) are files only when the original goes out as text. */
  attachments: Attachment[];
}

/** A message from Drafts, opened to finish it. */
export interface EditableDraft extends Draft {
  /** It has formatting the composer can't edit, which saving would lose (0091). */
  loses_formatting: boolean;
  /** Names the draft as it's saved, for `send`. */
  version: string;
}

export type ReplyMode = 'reply' | 'reply_all' | 'forward';

/** What a smart folder's sidebar badge counts. */
export type SmartBadge = 'unread' | 'total' | 'none';

/** A saved search shown under Mail in the sidebar, across every account. */
export interface SmartFolder {
  /** Empty when creating one. */
  id: Id;
  name: string;
  query: string;
  badge: SmartBadge;
  /** The number the badge shows. */
  count: number;
}
