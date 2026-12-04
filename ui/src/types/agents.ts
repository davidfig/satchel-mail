import type { CalEvent, OccurrenceEdit, PartStat } from './calendar';
import type { Id, ISODate } from './common';
import type { Contact } from './contacts';
import type { Draft } from './mail';

export type ProposalAction =
  | { type: 'draft'; draft: Draft }
  | { type: 'labels'; message_ids: Id[]; add: Id[]; remove: Id[] }
  | { type: 'archive'; message_ids: Id[] }
  | { type: 'move'; message_ids: Id[]; mailbox_id: Id }
  | { type: 'mark_read'; message_ids: Id[]; seen: boolean }
  | { type: 'flag'; message_ids: Id[]; flagged: boolean }
  | { type: 'create_event'; event: CalEvent }
  /** With `occurrence`, only that occurrence of a repeating event (or it and those after it, or the series from it). */
  | { type: 'update_event'; event: CalEvent; occurrence?: OccurrenceEdit | null }
  | { type: 'cancel_event'; event_id: Id; occurrence?: OccurrenceEdit | null }
  | { type: 'respond_to_invite'; event_id: Id; response: PartStat }
  | { type: 'save_contact'; contact: Contact }
  /** The first contact is kept; the others are merged into it. */
  | { type: 'merge_contacts'; contact_ids: Id[] };

export type ProposalStatus = 'pending' | 'approved' | 'applied' | 'rejected' | 'stale' | 'failed' | 'withdrawn';

export interface Proposal {
  id: Id;
  agent_id: Id;
  agent_name: string;
  created_at: ISODate;
  status: ProposalStatus;
  action: ProposalAction;
  rationale: string;
  source_thread_ids: Id[];
  warnings: string[];
  review_note: string | null;
  decided_at: ISODate | null;
  summary: string;
}

export interface AgentPolicy {
  account_ids: Id[] | null;
  since_days: number | null;
  allow_attachments: boolean;
  allow_calendar: boolean;
  allow_contacts: boolean;
  max_proposals_per_hour: number;
}

export interface Agent {
  id: Id;
  name: string;
  created_at: ISODate;
  last_used: ISODate | null;
  policy: AgentPolicy;
  revoked: boolean;
  /** Built into Satchel (the AI folder), not created by the user. */
  builtin: boolean;
}

export interface MirrorSettings {
  enabled: boolean;
  root: string | null;
  account_ids: Id[] | null;
  since_days: number | null;
  include_eml: boolean;
  include_attachments: boolean;
  /** How many days back attachments are written; null for as far as the text goes (0078). */
  attachment_days: number | null;
  accept_proposals: boolean;
  include_calendar: boolean;
  include_contacts: boolean;
  /** Write `history/`: every message's metadata, for all mail (0076). */
  history_all: boolean;
}

export interface Settings {
  mirror: MirrorSettings;
  remote_image_senders: string[];
  /** Load remote images in all mail except spam. */
  load_remote_images: boolean;
  sync_ai_drafts_to_server: boolean;
  theme: 'system' | 'light' | 'dark' | string;
  initial_sync_days: number;
  /** Days of mail downloaded in the background (null: all mail). */
  download_days: number | null;
  /** Most disk each account's downloaded mail may use, in MB (null: no limit). */
  storage_limit_mb: number | null;
  poll_interval_secs: number;
  notify_new_mail: boolean;
  /** Send what's typed in an event's location to a place service for suggestions. */
  look_up_places: boolean;
  /** Show calendar alerts (0056). */
  calendar_alerts: boolean;
  /** The alert new timed events start with, in minutes before (null: none). */
  default_alert_minutes: number | null;
  /** Move a message to Trash once you unsubscribe from it. */
  trash_on_unsubscribe: boolean;
}

export interface AuditEntry {
  id: number;
  at: ISODate;
  actor: string;
  action: string;
  detail: Record<string, unknown>;
}

export interface OutboxItem {
  id: Id;
  account_id: Id;
  kind: string;
  status: string;
  attempts: number;
  last_error: string | null;
  created_at: ISODate;
}
