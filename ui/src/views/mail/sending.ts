// Sending with a short time to change your mind. A draft waiting to be sent has
// one version: opening it stops the send (0100).

import { api } from '../../api';
import { toast } from '../../lib/ui';
import type { ApiError, Draft } from '../../types';
import { closedSaved, unsavedName } from './unsaved';

const UNDO_SECONDS = 5;
/** How long a draft being opened can hold up sends, from when it began to load. */
const HOLD_SECONDS = 10;

/** A message waiting to be sent, or on its way to the core. */
interface Send {
  draft: Draft;
  /** The message in Drafts it was opened from. */
  source?: string;
  /** Doesn't send it, and opens it again; false if it's too late. */
  undo: () => boolean;
  /** Its time is up, and it's waiting for a draft to open. */
  held: boolean;
  /** Once too late to undo: whether it was sent. If not, it's open again. */
  sent: Promise<boolean> | null;
}

/** They live only in memory until they're sent. */
const sends = new Set<Send>();
export const sendsWaiting = () => sends.size > 0;

/** The draft being opened. Which one it is shows only once it's read, so no send goes out before that. */
let loading: { done: Promise<void>; end: () => void } | null = null;

/** Keeps sends from going out while a draft loads, in place of any draft that
 *  was loading before. Ends when the returned function is called, with
 *  `releaseSends`, or after a limit, when the sends it held open again. */
export function holdSends(): () => void {
  releaseSends();
  let resolve = () => {};
  const load = {
    done: new Promise<void>((r) => (resolve = r)),
    end: () => {
      clearTimeout(limit);
      if (loading === load) loading = null;
      resolve();
    },
  };
  const limit = window.setTimeout(() => {
    const names = [...sends].filter((s) => s.held && s.undo()).map((s) => unsavedName(s)).reverse();
    load.end();
    if (!names.length) return;
    tell([`${names[0]} is open again and wasn’t sent: the draft you opened is taking too long.`, ...names.slice(1).map((n) => `${n} wasn’t sent either.`)].join(' '));
  }, HOLD_SECONDS * 1000);
  loading = load;
  return load.end;
}

/** Lets sends go: the draft that was loading isn't wanted any more. */
export const releaseSends = () => loading?.end();

/** For opening a draft, by its message in Drafts or its id. If it's waiting to
 *  be sent, that's stopped and the version being sent opens. True if there's
 *  nothing left to open. */
export async function stopSend(source: string, id?: string | null): Promise<boolean> {
  const s = [...sends].find((x) => x.source === source || (!!id && x.draft.id === id));
  if (!s) return false;
  if (s.undo()) tell('Not sent: you opened it again. Press Send when it’s ready.', 'info');
  else if (await s.sent) toast('This message has already been sent.');
  return true;
}

/** Counts notices and sends, so only the latest notice is ever repeated. */
let latest = 0;

/** Says why a message is open again. Opening it closed any other, and how that
 *  one's save went may replace this: then it's said again, unless something was
 *  sent since. */
function tell(message: string, kind: 'info' | 'error' = 'error') {
  const say = () => toast(message, { kind, ms: 9000 });
  const said = say();
  const mine = ++latest;
  void closedSaved().then(() => window.setTimeout(() => mine === latest && said.replaced() && say(), 0));
}

/** Sends after a short undo window, counting down, with Send now to skip the wait;
 *  `restore` reopens the message for editing on undo or failure, `separate` if
 *  it can't be the same draft any more. */
export function sendWithUndo(d: Draft, restore: (separate?: boolean) => void, opts: {
  /** The message in Drafts it was opened from. */
  source?: string;
  /** What the core called the draft when it was last saved or opened. */
  version?: string;
} = {}) {
  latest++;
  let left = UNDO_SECONDS;
  let settled = false;
  let due = false;
  const message = () => `Sending in ${left} second${left === 1 ? '' : 's'}…`;
  const settle = () => {
    if (settled) return false;
    settled = true;
    clearInterval(tick);
    clearTimeout(timer);
    shown.dismiss();
    return true;
  };
  const deliver = async () => {
    try {
      await api.send(d, opts.version);
      toast('Sent', { kind: 'success' });
      return true;
    } catch (e) {
      const changed = (e as Partial<ApiError>).code === 'conflict';
      // The other version stays as it is; this one becomes a draft of its own.
      if (changed) d.id = null;
      restore(changed);
      tell(`Not sent: ${e instanceof Error ? e.message : String(e)}${changed ? '. Your version is open as a separate draft.' : ''}`);
      return false;
    } finally {
      sends.delete(entry);
    }
  };
  const send = async () => {
    if (due) return;
    due = true;
    if (loading) {
      entry.held = true;
      clearInterval(tick);
      shown.dismiss();
      shown = toast('Not sent yet: waiting for a draft to open…', { persist: true, action: undo });
      while (loading) await loading.done;
    }
    if (settle()) entry.sent = deliver();
  };
  const entry: Send = {
    draft: d,
    source: opts.source,
    held: false,
    sent: null,
    undo: () => {
      if (!settle()) return false;
      sends.delete(entry);
      restore();
      return true;
    },
  };
  sends.add(entry);
  // These take the toast down themselves, or put another in its place.
  const undo = { label: 'Undo', title: 'Don’t send; reopen the message', keep: true, run: () => void entry.undo() };
  let shown = toast(message(), {
    persist: true,
    action: [{ label: 'Send now', title: 'Send it without waiting', keep: true, run: () => void send() }, undo],
  });
  const tick = window.setInterval(() => {
    if (--left > 0) shown.setMessage(message());
  }, 1000);
  const timer = window.setTimeout(() => void send(), UNDO_SECONDS * 1000);
}
