// The chat's copy, in one place. Every string the panel and its settings
// show passes through `t`, which is `zh` from `lib/i18n.ts`: the dictionary
// there has the Chinese, and anything it doesn't know is left as written.
//
// Error codes are `ApiError['code']` values and T4's run statuses; the tables
// below say what each turns into on screen, and what the user can do next.

import { zh } from '../../lib/i18n';
import type { ApiError } from '../../types';
import type { ChatRunStatus, ChatToolCategory } from '../../types/chat';

/** The chat's fixed strings, by a name the code reads. */
export const EN = {
  panelTitle: 'AI chat',
  closeChat: 'Close chat',
  settings: 'Chat settings',
  settingsFor: 'Chat settings: what the model may do',
  stop: 'Stop',
  send: 'Send',
  thinking: 'Working…',
  writing: 'Writing…',
  placeholder: 'Ask about your mail, or say what to do with it…',
  placeholderDisabled: 'Set up a model to start asking…',
  sendHint: 'Enter sends · Shift+Enter adds a line',
  loading: 'Loading…',
  retry: 'Try again',
  newTurn: 'Start a new turn',
  noReply: '(no reply)',
  noResult: 'No result shown.',
  running: 'Running',
  emptyTitle: 'Ask about your mail',
  emptyBody: 'Once you pick a model, this panel can read what you ask about, and do what you turn on in its settings.',
  notConfiguredTitle: 'Connect a model',
  notConfiguredBody: 'Satchel’s chat needs a model address and an API key. Nothing is sent anywhere until you ask something.',
  notConfiguredAction: 'Set up the model',
  safeNoteHeading: 'Safety note (read-only)',
  dismiss: 'Dismiss',
  yes: 'Continue',
  openEditor: 'Open in the editor',
  openEditorTitle: 'Open this draft in the composer',
  viewSent: 'View Sent',
  viewSentTitle: 'Show the Sent folder, where this message went',
  toolExpand: 'Show what this tool did',
  showMore: 'Show more',
  showLess: 'Show less',
  oneTool: '1 tool call',
  toolCalls: 'tool calls',
};

/** Chinese for a source string; unknown strings (ids, errors, mail text) stay as written. */
export function t(text: string): string {
  return zh(text);
}

export interface ErrorCopy {
  title: string;
  /** The backend's own words, shown under the title as written. */
  detail?: string;
  /** What to do about it, when there's a fixed next step. */
  action?: 'settings' | 'retry' | 'new-turn' | 'stop';
}

/** The statuses a run can end in, and how each reads on screen. */
const RUN_ERRORS: Partial<Record<ChatRunStatus, ErrorCopy>> = {
  error: { title: 'The model couldn’t answer.', action: 'retry' },
  limit: { title: 'This turn went past its limit.', action: 'new-turn' },
  denied: { title: 'The model isn’t allowed to use the tools it asked for.', action: 'settings' },
};

/** An `ApiError['code']` (a failed turn) → copy and its one next step. */
export function errorCopy(code: ApiError['code'] | string, message?: string): ErrorCopy {
  switch (code) {
    case 'auth':
      return { title: 'The API key was rejected.', action: 'settings' };
    case 'network':
      return { title: 'Couldn’t reach the model service.', action: 'retry' };
    case 'rate_limited':
      return { title: 'The model service is rate-limiting right now. Try again shortly.', action: 'retry' };
    case 'invalid_input':
      return { title: 'Something in the request was rejected.' };
    case 'conflict':
      return { title: 'The last turn is still running.', action: 'stop' };
    case 'not_found':
      return { title: 'That conversation is gone. Start a new turn.', action: 'new-turn' };
    case 'forbidden':
      return { title: 'This action needs you, not the chat.', action: 'settings' };
    default:
      // The code is the honest thing to show; the backend's own message, when
      // it has one, comes after it and is never dressed up as our copy.
      return { title: 'The model couldn’t answer.', detail: message?.trim() || undefined, action: 'retry' };
  }
}

/** A run that ended in one of T4's statuses. */
export function runCopy(status: ChatRunStatus, message?: string): ErrorCopy {
  return RUN_ERRORS[status] ?? errorCopy(status, message);
}

/** What each category of tools does, said plainly, for its switch. */
export const CATEGORY_COPY: Record<ChatToolCategory, { label: string; help: string; danger?: boolean }> = {
  read: { label: 'Read mail', help: 'Search, read and list accounts, folders and messages.' },
  mail_write: { label: 'Organize mail', help: 'Archive, move, trash, restore, label, flag and mark mail read.' },
  compose: { label: 'Drafts', help: 'Write and change drafts. Nothing is sent.' },
  send: { label: 'Send mail', help: 'Send a draft, or write and send a reply. Once on, the model sends without asking each time.', danger: true },
  settings_read: { label: 'Read settings', help: 'See accounts and rules. The API key is never returned.' },
  settings_write: {
    label: 'Change settings',
    help: 'Change a short list of preferences, listed below. Once on, the model changes them without asking.',
    danger: true,
  },
  calendar: { label: 'Calendar', help: 'Read and change events, and answer invitations.' },
  contacts: { label: 'Contacts', help: 'Search for and save people.' },
};

/** The order the settings dialog shows categories in, the dangerous ones last. */
export const CATEGORY_ORDER: ChatToolCategory[] = ['read', 'mail_write', 'compose', 'settings_read', 'send', 'settings_write', 'calendar', 'contacts'];

/** The warning shown once, before `send` or `settings_write` is first turned on. */
export const DANGER_TOGGLE_WARNING = {
  send: 'With this on, the model can send mail as you. It won’t ask each time. Every send is recorded, and the hourly cap still applies.',
  settings_write: 'With this on, the model can change some of Satchel’s settings. It won’t ask each time. Only the listed preferences can change, and every change is recorded.',
};
