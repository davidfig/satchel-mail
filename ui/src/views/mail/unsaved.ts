// Messages that were closed but couldn't be saved to Drafts. They live only in
// memory, so they're kept here, and offered above every view, until they're
// opened again. No app imports, so tests can load it.

import type { Draft } from '../../types';

export interface Unsaved {
  draft: Draft;
  /** The composer's title, to reopen it with. */
  title?: string;
  /** The message in Drafts it was opened from, if any. */
  source?: string;
  /** What the core calls the draft as it's saved. */
  version?: string;
}

let messages: readonly Unsaved[] = [];
const listeners = new Set<() => void>();
/** Saves of messages already closed. */
const closing = new Set<Promise<unknown>>();

/** Oldest first. */
export const unsaved = () => messages;
/** Whether a closed message is unsaved, or still being saved. */
export const holdsUnsaved = () => messages.length > 0 || closing.size > 0;

/** Runs `fn` whenever the list changes. */
export function onUnsaved(fn: () => void) {
  listeners.add(fn);
}

function set(next: readonly Unsaved[]) {
  messages = next;
  for (const fn of listeners) fn();
}

export const hold = (m: Unsaved) => set([...messages, m]);
export const drop = (m: Unsaved) => {
  if (messages.includes(m)) set(messages.filter((x) => x !== m));
};

/** Follows a closed message's last save, and holds the message if it fails.
 *  `message` is read then; null if it's been sent or discarded meanwhile. */
export async function holdUnlessSaved(save: Promise<boolean>, message: () => Unsaved | null): Promise<boolean> {
  closing.add(save);
  try {
    if (await save) return true;
    const m = message();
    if (m) hold(m);
    return false;
  } finally {
    closing.delete(save);
  }
}

/** Waits for closed messages still being saved. */
export async function closedSaved() {
  while (closing.size) await Promise.allSettled(closing);
}

/** Opens a message again. It leaves the list only once `open` has it. */
export function reopen(m: Unsaved, open: (m: Unsaved) => void) {
  if (!messages.includes(m)) return;
  open(m);
  drop(m);
}

/** What to call a message: its subject, or who it's to. */
export function unsavedName({ draft: d }: Unsaved): string {
  const to = [...d.to, ...d.cc, ...d.bcc][0];
  return d.subject.trim() ? `“${d.subject.trim()}”` : to ? `Your message to ${to.name || to.email}` : 'Your message';
}
