// Drafts in Trash, which their conversation leaves out (0101).

import { tokens } from '../../lib/smart-query';
import { store } from '../../state';
import type { MessageDetail, Thread } from '../../types';

const trashedDraft = (m: MessageDetail) => m.flags.draft && m.mailbox_ids.some((id) => store.mailbox(id)?.role === 'trash');

/** Whether a search looks in Trash: `in:trash`, a Trash folder's own name, or
 *  `in:anywhere`. Read as the core reads it (`names_trash`): a value that
 *  starts with a quote is one folder's name, commas and all. */
function searchesTrash(query: string): boolean {
  const names = new Set(['trash', ...store.state.mailboxes.filter((m) => m.role === 'trash').map((m) => m.name.toLowerCase())]);
  let anywhere = false;
  let named = false;
  for (const t of tokens(query)) {
    const [, not, value] = /^(-?)in:(.+)$/is.exec(t.toLowerCase()) ?? [];
    if (!value) continue;
    const bare = value.replace(/^"+|"+$/g, '');
    // The last `anywhere` wins, `-in:anywhere` included.
    if (bare === 'anywhere') anywhere = !not;
    else if (!not) named ||= (value.startsWith('"') ? [bare] : bare.split(',').map((v) => v.trim())).some((v) => names.has(v));
  }
  return anywhere || named;
}

/** Whether the list on screen has mail in Trash. */
function listsTrash(): boolean {
  const s = store.state.source;
  switch (s.kind) {
    case 'role': return s.role === 'trash';
    case 'mailbox': return store.mailbox(s.mailbox_id)?.role === 'trash';
    case 'search': return searchesTrash(s.query);
    case 'smart': return searchesTrash(store.smartFolder(s.id)?.query ?? '');
    default: return false;
  }
}

/** The conversation as the user sees it: without drafts that are in Trash,
 *  unless the list has mail in Trash or there's nothing else in it. */
export function shownThread(thread: Thread): Thread {
  if (listsTrash()) return thread;
  const messages = thread.messages.filter((m) => !trashedDraft(m));
  return messages.length && messages.length < thread.messages.length ? { ...thread, messages } : thread;
}

/** Whether a draft was deleted or put back between two reads of a
 *  conversation. One moved on another device can come back with a new id. */
export function draftsMoved(before: Thread, now: Thread): boolean {
  const trashed = (t: Thread) => t.messages.filter(trashedDraft).map((m) => m.id).sort().join();
  return trashed(before) !== trashed(now);
}
