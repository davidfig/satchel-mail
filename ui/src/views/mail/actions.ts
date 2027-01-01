// Acting on conversations: archive, delete, spam, flags, moves, menus.

import { api } from '../../api';
import { h } from '../../lib/dom';
import { shortName } from '../../lib/format';
import { folderDialog } from '../../lib/folders';
import { favoriteItem, openPerson } from '../../lib/person';
import { confirmDialog, copyText, errorToast, popupMenu, toast } from '../../lib/ui';
import { latestFromOthers, threadMarkdown } from '../../lib/thread';
import { undoable } from '../../lib/undo';
import type { Command, MenuItem } from '../../lib/ui';
import { store } from '../../state';
import type { Mailbox, MessageDetail, Placement, Thread, ThreadSummary, UnsubscribeEmail } from '../../types';
import { openExternal, viewSource } from './message-body';
import { shownThread } from './shown';
import type { MailView } from './index';

/** Tooltip for Spam on mail already in Spam. */
export const BLOCK_TIP = 'Spam: delete, and always send this sender’s mail to Spam';
export const isJunk = (ids: string[]) => ids.some((id) => store.mailbox(id)?.role === 'junk');

export type Action = 'archive' | 'trash' | 'read' | 'unread' | 'spam' | 'not_spam' | 'block';

/** Right-click menu for a conversation in the list. With several selected
 *  and the click on one of them, it acts on all of them. */
export function rowMenu(view: MailView, t: ThreadSummary, at: { x: number; y: number }): (MenuItem | '-')[] {
  const threads = view.selected.has(t.thread_id) && view.selected.size > 1 ? [...view.selected.values()] : [t];
  const one = threads.length === 1;
  const n = one ? '' : ` ${threads.length} conversations`;
  const unread = threads.some((x) => x.unread_count > 0);
  const flagged = threads.every((x) => x.flagged);
  const spam = view.inSpam(threads);
  const me = store.state.myEmails;
  const person = one ? t.participants.find((a) => !me.has(a.email.toLowerCase())) : undefined;
  const open = async () => {
    if (store.state.selectedThread !== t.thread_id || !view.openThread) await view.showThread(t.thread_id);
  };
  return [
    ...(one
      ? [
          { label: 'Open', icon: 'mailOpen', hint: 'Enter', run: () => void view.showThread(t.thread_id) },
          '-' as const,
          { label: 'Reply', icon: 'reply', hint: 'r', run: () => void open().then(() => view.replyBox?.focus('reply')) },
          { label: 'Reply all', icon: 'replyAll', hint: 'a', run: () => void open().then(() => view.replyBox?.focus('reply_all')) },
          { label: 'Forward', icon: 'forward', hint: 'f', run: () => void open().then(() => view.reply('forward')) },
          '-' as const,
        ]
      : []),
    unread
      ? { label: `Mark${n} as read`, icon: 'mailOpen', hint: 'Shift+I', run: () => void view.act('read', threads) }
      : { label: `Mark${n} as unread`, icon: 'mail', hint: 'u', run: () => void view.act('unread', threads) },
    { label: flagged ? 'Unflag' : 'Flag', icon: 'star', hint: 's', run: () => void Promise.all(threads.filter((x) => x.flagged === flagged).map((x) => view.flagThread(x))) },
    '-',
    { label: `Archive${n}`, icon: 'archive', hint: 'e', run: () => void view.act('archive', threads) },
    { label: 'Move to…', icon: 'folder', hint: 'v', run: () => view.moveMenu(at, threads) },
    ...(spam
      ? [
          { label: 'Not spam', icon: 'inbox', hint: '!', run: () => void view.act('not_spam', threads) },
          { label: 'Spam: delete and block sender', icon: 'junk', run: () => void view.act('block', threads) },
        ]
      : [{ label: 'Mark as spam', icon: 'junk', hint: '!', run: () => void view.act('spam', threads) }]),
    { label: `Delete${n}`, icon: 'trash', hint: '#', danger: true, run: () => void view.act('trash', threads) },
    '-',
    ...(person ? [{ label: `All mail with ${shortName(person)}`, icon: 'user', run: () => openPerson(person) }, favoriteItem([person])] : []),
    { label: view.selected.has(t.thread_id) ? 'Deselect' : 'Select', icon: 'check', hint: 'x', run: () => view.toggleSelect(t) },
  ];
}

export function targetThreads(view: MailView): ThreadSummary[] {
  if (view.selected.size) return [...view.selected.values()];
  const sel = store.state.selectedThread;
  if (sel) {
    // The conversation on screen, even after a refresh dropped it from the
    // list; never the neighbour the cursor moved to.
    const t = view.list.find(sel) ?? (view.openSummary?.thread_id === sel ? view.openSummary : undefined);
    return t ? [t] : [];
  }
  const t = view.list.at(view.cursor);
  return t ? [t] : [];
}

/** The conversations' messages. Drafts in Trash that they don't show are left
 *  out unless `hidden`: filing the conversation would take them out of Trash. */
export async function messageIds(view: MailView, threads: ThreadSummary[], hidden = false): Promise<string[]> {
  const ids = (t: Thread) => (hidden ? t : shownThread(t)).messages.map((m) => m.id);
  if (threads.length === 1 && view.openThread?.thread_id === threads[0].thread_id) return ids(view.openThread);
  const out: string[] = [];
  for (const t of threads) {
    const full = await api.getThread(t.thread_id);
    out.push(...ids(full));
  }
  return out;
}

async function unreadIds(view: MailView, threads: ThreadSummary[]): Promise<string[]> {
  const me = store.state.myEmails;
  const out: string[] = [];
  for (const t of threads) {
    const thread = view.openThread?.thread_id === t.thread_id ? view.openThread : await api.getThread(t.thread_id);
    const id = latestFromOthers(shownThread(thread).messages, me);
    if (id) out.push(id);
  }
  return out;
}

/** Whether the targeted conversations are in Spam (so "!" means Not spam). */
export function inSpam(view: MailView, threads = view.targetThreads()): boolean {
  return threads.length > 0 && threads.every((t) => isJunk(t.mailbox_ids));
}

const hasTrash = (t: ThreadSummary) => t.mailbox_ids.some((m) => store.mailbox(m)?.role === 'trash');

/** Asks before mail is deleted for good. `stays`: whether Gmail has some of it
 *  under another label too, so that it won't be. */
function askForever(threads: ThreadSummary[], stays: boolean): Promise<boolean> {
  const what = threads.length > 1 ? `The mail in these ${threads.length} conversations` : `The mail in “${threads[0].subject || '(no subject)'}”`;
  return confirmDialog('Delete forever?', `${what} will be permanently deleted.${stays ? ' Messages that also have another label, such as Sent, will stay in Trash.' : ''}`, 'Delete', true);
}

/** A Delete that may be for good is being checked or asked about. */
let asking = false;
const STILL_ASKING = 'Not deleted: still checking the last Delete';

/** Whether Delete takes only the drafts: in Drafts, where a row stands for the
 *  draft and not the mail it answers (0101). */
function onlyDrafts(threads: ThreadSummary[]): boolean {
  const s = store.state.source;
  const role = s.kind === 'role' ? s.role : s.kind === 'mailbox' ? store.mailbox(s.mailbox_id)?.role : undefined;
  // One opened from elsewhere (Review) may have no draft.
  return role === 'drafts' && threads.every((t) => t.mailbox_ids.some((m) => store.mailbox(m)?.role === 'drafts'));
}

/** Actions that take conversations out of the current list, and their toasts. */
const MOVED: Partial<Record<Action, string>> = { archive: 'Archived', trash: 'Moved to Trash', spam: 'Marked as spam.', not_spam: 'Moved to Inbox.', block: 'Deleted.' };

export async function act(view: MailView, kind: Action, threads = view.targetThreads()) {
  if (!threads.length) return;
  const moved = MOVED[kind];
  const drafts = kind === 'trash' && onlyDrafts(threads);
  // Likely for good. Only the core can tell, so these stay on screen until it
  // has, and the user has answered (0104).
  const inTrash = kind === 'trash' && !drafts && threads.every(hasTrash);
  if (inTrash && asking) return void toast(STILL_ASKING);
  const openId = [store.state.selectedThread, view.openThread?.thread_id].find((id) => id && threads.some((t) => t.thread_id === id));
  const back = { id: openId ?? threads[0].thread_id, open: !!openId };
  // Starts reading the open thread's ids synchronously, before removeNow closes it.
  const write = drafts
    ? api.trashDrafts(threads.map((t) => t.thread_id)).then(({ undo }): Sent => ({ note: '', undo }))
    : send(kind, kind === 'unread' ? unreadIds(view, threads) : view.messageIds(threads, kind === 'trash' || kind === 'read'));
  if (moved && !inTrash) removeNow(view, threads, write);
  let mine = inTrash;
  if (mine) asking = true;
  try {
    let { note, undo, deleted, unasked } = await write;
    if (unasked) {
      // Nothing is deleted yet. If the row didn't show it was in Trash, the
      // reader has moved on: open it again, so the question is about what's on screen.
      if (!inTrash) {
        if (asking) {
          toast(STILL_ASKING);
          return void view.refresh();
        }
        mine = asking = true;
        await view.returnTo(back.id, back.open);
        // Being in Trash, it's no longer in the Inbox's list to go back to.
        if (back.open && view.list.indexOf(back.id) < 0) void view.showThread(back.id, false);
      }
      if (!(await askForever(threads, unasked.stays))) return;
      // Read again: a reply the reader didn't have yet isn't in Trash, so then
      // the core only moves that one there.
      const now = await Promise.all(threads.map((t) => api.getThread(t.thread_id)));
      const erase = api.trash(now.flatMap((t) => t.messages.map((m) => m.id)), true);
      removeNow(view, threads, erase);
      ({ undo, deleted } = await erase);
    } else if (inTrash && undo.length) removeNow(view, threads, write);
    if (drafts && !undo.length) toast('Nothing was deleted: the draft is no longer in Drafts.');
    else if (deleted) toast('Deleted forever');
    else if (moved && undo.length) undoable(moved + note, () => restore(view, undo, back), { done: 'Moved back', ms: note ? 6000 : undefined });
    else if (kind === 'trash') toast('Already in Trash');
    else if (moved) toast(moved + note, note ? { ms: 6000 } : {});
  } catch (e) {
    errorToast(e);
  } finally {
    if (mine) asking = false;
  }
  // Re-read the window: confirms the removal, or brings rows back if it failed.
  void view.refresh();
}

/** Puts moved messages back, then shows the list as it is now, with the
 *  cursor on `back` if given. */
async function restore(view: MailView, placements: Placement[], back?: { id: string; open: boolean }) {
  try {
    await api.restore(placements);
  } catch (e) {
    void view.refresh(); // some may have gone back
    throw e;
  }
  if (back) void view.returnTo(back.id, back.open);
  else void view.refresh();
}

interface Sent {
  /** Something to add to the toast. */
  note: string;
  /** For archive and delete, how to undo it. */
  undo: Placement[];
  /** How many were deleted for good. */
  deleted?: number;
  /** Nothing was done: it would be for good, and the user hasn't agreed. */
  unasked?: { stays: boolean };
}

/** Tells the core. Resolves once the change is committed there. */
async function send(kind: Action, pending: Promise<string[]>): Promise<Sent> {
  const ids = await pending;
  if (kind === 'archive') return { note: '', undo: (await api.archive(ids)).undo };
  if (kind === 'trash') {
    const { undo, deletable, staying } = await api.trash(ids);
    return { note: '', undo, unasked: deletable ? { stays: !!staying } : undefined };
  }
  if (kind === 'read') await api.setFlags(ids, true, null);
  if (kind === 'unread') await api.setFlags(ids, false, null);
  return { note: await spamNote(kind, ids), undo: [] };
}

/** Marks spam or not spam; what to add to the toast about the senders. */
async function spamNote(kind: Action, ids: string[]): Promise<string> {
  if (kind !== 'spam' && kind !== 'not_spam' && kind !== 'block') return '';
  const r = kind === 'not_spam' ? await api.markNotSpam(ids) : await api.markSpam(ids);
  // Spam from the Spam folder: remember the sender, then delete.
  if (kind === 'block') await api.trash(ids);
  if (!r.senders.length) return '';
  const who = r.senders.length === 1 ? r.senders[0] : `${r.senders.length} senders`;
  const removed = 'invites_removed' in r && r.invites_removed ? r.invites_removed : 0;
  const more = (r.also_moved ? ` ${r.also_moved} more message${r.also_moved === 1 ? '' : 's'} moved.` : '')
    + (removed ? ` Removed ${removed === 1 ? 'its invitation' : `${removed} invitations`} from your calendar; the organizer isn’t told.` : '');
  return kind !== 'not_spam' ? ` Future mail from ${who} goes to Spam.${more}` : ` Mail from ${who} will stay out of Spam.${more}`;
}

/** Take moved conversations off screen before the core answers, and keep them
 *  off until it has (`write`). The cursor stays at the same place in the list,
 *  which now holds the next conversation; if the reader showed one of them, it
 *  moves on to that one. */
function removeNow(view: MailView, threads: ThreadSummary[], write: Promise<unknown>) {
  const removed = new Set(threads.map((t) => t.thread_id));
  const open = [store.state.selectedThread, view.openThread?.thread_id, view.readerThread].find((id) => id && removed.has(id));
  const openAt = open ? view.list.indexOf(open) : -1;
  const pos = openAt >= 0 ? openAt : view.cursor >= 0 ? view.cursor : view.list.indexOf(threads[0].thread_id);
  const above = threads.filter((t) => { const i = view.list.indexOf(t.thread_id); return i >= 0 && i < pos; }).length;
  view.selected.clear();
  view.renderHeader();
  view.list.holdReads(write);
  view.list.remove(removed);
  view.cursor = pos < 0 ? -1 : Math.min(pos - above, view.list.total - 1);
  if (open) moveReaderOn(view, openAt >= 0);
  view.renderRows();
}

/** The reader's conversation just left the list: show the one at the cursor, or
 *  close. The old one stays up until the next is ready, so it doesn't blink. */
function moveReaderOn(view: MailView, wasListed: boolean) {
  const src = store.state.source;
  // Opening a draft from Drafts edits it, which deleting another shouldn't.
  const onward = wasListed && !(src.kind === 'role' && src.role === 'drafts');
  const next = onward ? view.list.at(view.cursor) : undefined;
  if (next) {
    void view.showThread(next.thread_id);
    return;
  }
  store.set({ selectedThread: null });
  view.renderEmptyReader();
  if (!onward || view.cursor < 0) return;
  // Past the rows in memory: open it when it loads, unless the user has moved on.
  const cursor = view.cursor;
  void view.list.get(cursor).then((t) => {
    if (t && cursor === view.cursor && !store.state.selectedThread) void view.showThread(t.thread_id);
  });
}

export async function flagThread(view: MailView, t: ThreadSummary) {
  try {
    const full = await api.getThread(t.thread_id);
    const target = shownThread(full).messages.at(-1)!;
    await api.setFlags(t.flagged ? full.messages.map((m) => m.id) : [target.id], null, !t.flagged);
    t.flagged = !t.flagged;
    view.renderRows();
  } catch (e) {
    errorToast(e);
  }
}

export async function unsubscribe(view: MailView, m: MessageDetail, inSpam: boolean) {
  const u = m.unsubscribe!;
  const who = m.from?.name || m.from?.email || 'this sender';
  const how: string | Node = u.one_click ? `Satchel will tell ${who} to stop sending you this mail.`
    : u.email ? unsubscribeEmailText(u.email, m)
    : `This opens ${who}'s unsubscribe page in your browser.`;
  const spamWarning = 'Unsubscribing from real spam tells the sender your address works. Only do this for senders you recognize; otherwise leave it in Spam.';
  const ok = inSpam
    ? await confirmDialog('Unsubscribe from mail in Spam?', typeof how === 'string' ? `${spamWarning} ${how}` : h('div', h('p', spamWarning), how), 'Unsubscribe', true)
    : await confirmDialog(`Unsubscribe from ${who}?`, how, 'Unsubscribe');
  if (!ok) return;
  try {
    const r = await api.unsubscribe(m.id);
    if (r.via === 'browser' && r.url) openExternal(r.url);
    const msg = r.via === 'browser' ? 'Finish unsubscribing in your browser.' : r.via === 'email' ? `Unsubscribe request sent to ${r.to}.` : `Unsubscribed from ${who}.`;
    const all = view.openThread?.thread_id === m.thread_id ? view.openThread : null;
    const ids = all ? all.messages.map((x) => x.id) : [m.id];
    // By default the conversation goes to Trash too (Settings → General).
    if (store.state.settings?.trash_on_unsubscribe ?? true) {
      const t = view.list.find(m.thread_id) ?? (view.openSummary?.thread_id === m.thread_id ? view.openSummary : undefined);
      const write = api.trash(ids);
      if (t) removeNow(view, [t], write);
      await write.then(({ undo }) => toast(`${msg} ${undo.length ? 'Moved to' : 'Already in'} Trash.`, { kind: 'success' }), errorToast);
      void view.refresh();
      return;
    }
    const archive = () => void api.archive(all ? shownThread(all).messages.map((x) => x.id) : ids).then(() => { toast('Archived'); void view.refresh(); }, errorToast);
    toast(msg, inSpam ? {} : { kind: 'success', action: { label: 'Archive', run: archive } });
  } catch (e) {
    errorToast(e);
  }
}

/** Exactly what an unsubscribe email will send, and from which account,
 *  since the sender wrote the address, subject and text. Shown in full:
 *  nothing is cut, so nothing is sent that you didn't see. */
function unsubscribeEmailText(e: UnsubscribeEmail, m: MessageDetail): HTMLElement {
  const account = store.state.accounts.find((a) => a.id === m.account_id)?.email ?? 'your account';
  const domain = m.from?.email.split('@').pop();
  return h('div',
    h('p', `Satchel will send this email from ${account} to ${e.to}:`),
    h('div.kv', h('span', 'Subject'), h('span.sent-preview-subject', e.subject || '(no subject)')),
    h('pre.draft-text.sent-preview', e.body),
    e.other_domain && h('p', `Note: ${e.to} isn’t at ${domain ?? 'the sender’s domain'}. Mailing list services often use their own domain, but only continue if you recognize it.`));
}

/** Folders and labels the conversations can move to. */
function moveTargets(accountId: string): Mailbox[] {
  return store.state.mailboxes.filter((m) => m.account_id === accountId && m.role !== 'all' && m.role !== 'flagged');
}

async function moveTo(view: MailView, threads: ThreadSummary[], b: Mailbox) {
  try {
    const { undo } = await api.move(await view.messageIds(threads), b.id);
    undoable(`Moved to ${b.name}`, () => restore(view, undo), { done: 'Moved back' });
    void view.refresh();
  } catch (e) {
    errorToast(e);
  }
}

export function moveMenu(view: MailView, anchor: HTMLElement | { x: number; y: number }, threads = view.targetThreads()) {
  const t = threads[0];
  if (!t) return;
  popupMenu(anchor, [
    ...moveTargets(t.account_id).map((b) => ({ label: b.path, icon: b.is_label ? 'label' : 'folder', run: () => void moveTo(view, threads, b) })),
    '-',
    { label: 'New folder…', icon: 'plus', run: () => void folderDialog(t.account_id).then((f) => f && moveTo(view, threads, f)) },
  ]);
}

/** The palette's commands for the conversations the keys act on: a move to
 *  each folder they aren't all in, and everything with the other person. */
export function paletteCommands(view: MailView): { context?: string; commands: Command[] } {
  const threads = view.targetThreads();
  const t = threads[0];
  if (!t) return { commands: [] };
  const context = threads.length === 1 ? `“${t.subject || '(no subject)'}”` : `${threads.length} conversations`;
  const me = store.state.myEmails;
  const person = threads.length === 1 ? t.participants.find((a) => !me.has(a.email.toLowerCase())) : undefined;
  return {
    context,
    commands: [
      ...moveTargets(t.account_id)
        .filter((b) => !threads.every((x) => x.mailbox_ids.includes(b.id)))
        .map((b) => ({ label: `Move to ${b.path}`, icon: b.is_label ? 'label' : 'folder', run: () => void moveTo(view, threads, b) })),
      { label: 'Move to new folder…', icon: 'plus', run: () => void folderDialog(t.account_id).then((f) => f && moveTo(view, threads, f)) },
      ...(person ? [{ label: `All mail with ${shortName(person)}`, icon: 'user', run: () => openPerson(person) }, favoriteItem([person])] : []),
    ],
  };
}

export function moreMenu(view: MailView, anchor: HTMLElement, thread: Thread) {
  const lastMsg = thread.messages[thread.messages.length - 1];
  const me = store.state.myEmails;
  const sender = [...thread.messages].reverse().find((m) => m.from && !me.has(m.from.email.toLowerCase()))?.from;
  popupMenu(anchor, [
    { label: 'Mark as unread', icon: 'mail', hint: 'u', run: () => void view.act('unread') },
    ...(view.inSpam()
      ? [
          { label: 'Not spam', icon: 'inbox', hint: '!', run: () => void view.act('not_spam') },
          { label: 'Spam: delete and block sender', icon: 'junk', run: () => void view.act('block') },
        ]
      : [{ label: 'Mark as spam', icon: 'junk', hint: '!', run: () => void view.act('spam') }]),
    { label: 'Forward', icon: 'forward', hint: 'f', run: () => void view.reply('forward') },
    ...(sender ? [favoriteItem([sender])] : []),
    '-',
    { label: 'Copy for AI', icon: 'copy', hint: 'y', run: () => copyThread(thread) },
    { label: 'View source', icon: 'draft', run: () => void viewSource(lastMsg.id) },
  ]);
}

/** Copies a conversation as Markdown, to paste into an AI chat. */
export function copyThread(thread: Thread) {
  copyText(threadMarkdown(thread.subject, thread.messages), 'Copied the conversation');
}
