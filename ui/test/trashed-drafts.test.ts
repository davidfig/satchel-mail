// A draft in Trash doesn't show inside its conversation (0101). Draws real
// conversations with the reader, against a fake server. Run with `npm test`.

import assert from 'node:assert/strict';
import { registerHooks, stripTypeScriptTypes } from 'node:module';
import { beforeEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { readFileSync } from 'node:fs';
import { parseHTML } from 'linkedom';
import type { MessageDetail, Thread } from '../src/types/index.ts';

// The app's imports omit the `.ts` extension (Vite resolves them); do the same here.
registerHooks({
  resolve(spec, ctx, next) {
    try {
      return next(spec, ctx);
    } catch (e) {
      if (spec.startsWith('.') && !spec.endsWith('.ts')) return next(`${spec}.ts`, ctx);
      throw e;
    }
  },
  // Node only strips types, and the reader's classes use parameter properties.
  load(url, ctx, next) {
    if (!url.includes('/src/') || !url.endsWith('.ts')) return next(url, ctx);
    return { format: 'module', source: stripTypeScriptTypes(readFileSync(fileURLToPath(url), 'utf8'), { mode: 'transform' }), shortCircuit: true };
  },
});

const dom = parseHTML('<!doctype html><html><body></body></html>');
Object.assign(globalThis, { window: globalThis, document: dom.document, Node: dom.Node, Element: dom.Element, HTMLElement: dom.HTMLElement, location: { origin: 'http://127.0.0.1', hash: '', search: '' } });
globalThis.requestAnimationFrame ??= ((f: () => void) => setTimeout(f, 0)) as never;
globalThis.CSS ??= { escape: (s: string) => s } as never;
const { api } = await import('../src/api.ts');
const { store } = await import('../src/state.ts');
const reader = await import('../src/views/mail/reader.ts');
const actions = await import('../src/views/mail/actions.ts');
const { shownThread } = await import('../src/views/mail/shown.ts');

const message = (id: string, boxes: string[], draft = false) => ({
  id, account_id: 'g', thread_id: 't', subject: 'Picnic', from: { name: draft ? 'Me' : 'Bob', email: draft ? 'me@x.test' : 'bob@x.test' },
  to: [], cc: [], bcc: [], reply_to: [], references: [], date: '2026-12-27T10:00:00Z', snippet: id, text_body: `Text of ${id}`, html_body: null,
  flags: { seen: true, flagged: false, answered: false, draft }, mailbox_ids: boxes, attachments: [], has_attachments: false, message_id_header: `<${id}>`, in_reply_to: null,
}) as unknown as MessageDetail;

const RECEIVED = message('received', ['i']);
const TRASHED = message('trashed', ['d', 't'], true);
const LIVE = message('live', ['d'], true);
const INBOX = { kind: 'role', role: 'inbox', label: 'Inbox' };

/** Opens a conversation of `messages` while listing `source`. */
async function open(messages: MessageDetail[], source: unknown = INBOX, markRead = false) {
  store.state.source = source as never;
  const a = api as unknown as Record<string, unknown>;
  a.getThread = async () => ({ thread_id: 't', account_id: 'g', subject: 'Picnic', messages });
  a.listProposals = async () => [];
  a.composeReply = async (id: string) => ({ id, to: [], cc: [], bcc: [], subject: '', text_body: '', attachments: [] });
  const view = {
    readerSeq: 0, generation: 0, kept: new Set(), openThread: null as Thread | null, list: { find: () => undefined },
    reader: dom.document.createElement('section'), renderRows() {}, renderEmptyReader() { assert.fail('the conversation did not open'); },
  };
  await reader.showThread(view as never, 't', markRead);
  const shown = [...view.reader.querySelectorAll('[data-msg]')].map((e) => e.getAttribute('data-msg'));
  return { view, shown, text: view.reader.textContent! };
}

beforeEach(() => {
  store.state.mailboxes = [['i', 'inbox'], ['d', 'drafts'], ['t', 'trash']].map(([id, role]) => ({ id, role, account_id: 'g', name: `<${role}>` })) as never;
  store.state.accounts = [{ id: 'g', email: 'me@x.test' }] as never;
});

test('a draft in Trash is left out, with its labels', async () => {
  const { shown, text } = await open([RECEIVED, TRASHED]);
  assert.deepEqual(shown, ['received']);
  assert.doesNotMatch(text, /Draft, not sent|<trash>|<drafts>/);
});

test('a draft not in Trash still shows', async () => {
  const { shown, text } = await open([RECEIVED, TRASHED, LIVE]);
  assert.deepEqual(shown, ['received', 'live']);
  assert.match(text, /Draft, not sent/);
});

test('other mail in Trash still shows', async () => {
  const { shown } = await open([RECEIVED, message('gone', ['t'])]);
  assert.deepEqual(shown, ['received', 'gone']);
});

test('it shows when opened from Trash, or when it is all there is', async () => {
  for (const source of [{ kind: 'role', role: 'trash', label: 'Trash' }, { kind: 'mailbox', mailbox_id: 't', label: 'Trash' }]) {
    assert.deepEqual((await open([RECEIVED, TRASHED], source)).shown, ['received', 'trashed']);
  }
  assert.deepEqual((await open([TRASHED])).shown, ['trashed']);
});

test('it shows when the search or smart folder looks in Trash', async () => {
  store.state.smartFolders = [{ id: 's', name: 'Bin', query: 'picnic IN:"Trash"' }, { id: 'n', name: 'Not', query: '-in:trash picnic' }] as never;
  store.state.mailboxes = store.state.mailboxes.map((m) => (m.role === 'trash' ? { ...m, name: 'Deleted Items' } : m));
  const search = (query: string) => ({ kind: 'search', query, label: query });
  for (const source of [search('in:trash picnic'), search('in:anywhere'), search('in:sent,trash'), search('in:"deleted items"'), search('-in:anywhere in:anywhere'), { kind: 'smart', id: 's', label: 'Bin' }]) {
    assert.deepEqual((await open([RECEIVED, TRASHED], source)).shown, ['received', 'trashed'], JSON.stringify(source));
  }
  // The core counts the row for these; the same ones are in `deleting_drafts.rs`.
  for (const source of [search('picnic'), search('trash'), search('-in:trash'), search('in:inbox,"Trash"'), search('in:inbox,anywhere'), search('in:"Clients, Trash"'), search('in:anywhere -in:anywhere'), { kind: 'smart', id: 'n', label: 'Not' }]) {
    assert.deepEqual((await open([RECEIVED, TRASHED], source)).shown, ['received'], JSON.stringify(source));
  }
});

test('Delete takes the hidden draft too; filing the conversation leaves it in Trash', async () => {
  const { view } = await open([RECEIVED, TRASHED]);
  for (const v of [view, { ...view, openThread: null }]) {
    assert.deepEqual(await actions.messageIds(v as never, [{ thread_id: 't' }] as never, true), ['received', 'trashed']);
    assert.deepEqual(await actions.messageIds(v as never, [{ thread_id: 't' }] as never), ['received']);
  }
  const sent: [string, string[]][] = [];
  const a = api as unknown as Record<string, unknown>;
  for (const name of ['archive', 'trash', 'markSpam']) a[name] = async (ids: string[]) => { sent.push([name, ids]); return { undo: [], senders: [] }; };
  const acting = { ...view, openThread: null, readerThread: null, selected: new Map(), cursor: -1, renderHeader() {}, refresh: async () => {}, list: { find: () => undefined, indexOf: () => -1, total: 0, holdReads() {}, remove() {} }, messageIds: (t: never, hidden?: boolean) => actions.messageIds(view as never, t, hidden) };
  store.set({ selectedThread: null });
  for (const kind of ['archive', 'spam', 'trash'] as const) await actions.act(acting as never, kind, [{ thread_id: 't', mailbox_ids: ['i', 'd', 't'] }] as never);
  assert.deepEqual(sent, [['archive', ['received']], ['markSpam', ['received']], ['trash', ['received', 'trashed']]]);
});

test('replying and flagging pick a message that shows', async () => {
  const mine = { ...message('mine', ['i']), from: { name: 'Me', email: 'me@x.test' } } as MessageDetail;
  const { view } = await open([mine, TRASHED]);
  const a = api as unknown as Record<string, unknown>;
  const used: string[] = [];
  a.composeReply = async (id: string) => { used.push(id); throw new Error('stop here'); };
  a.setFlags = async (ids: string[]) => { used.push(...ids); };
  await reader.reply(view as never, 'reply');
  await actions.flagThread(view as never, { thread_id: 't', flagged: false } as never);
  assert.deepEqual(used, ['mine', 'mine']);

  // Unread marks what shows; read clears everything, or the row could stay bold.
  used.length = 0;
  const acting = Object.assign(view, { refresh: async () => {}, messageIds: (t: never, hidden?: boolean) => actions.messageIds(view as never, t, hidden) });
  for (const kind of ['unread', 'read'] as const) await actions.act(acting as never, kind, [{ thread_id: 't', mailbox_ids: ['i', 'd', 't'] }] as never);
  assert.deepEqual(used, ['mine', 'mine', 'trashed']);
});

test('opening from Drafts edits the draft that is still there', async () => {
  const a = api as unknown as Record<string, unknown>;
  const edited: string[] = [];
  a.editDraft = (id: string) => { edited.push(id); return new Promise(() => {}); };
  a.setFlags = async () => {};
  await open([RECEIVED, LIVE, TRASHED], { kind: 'role', role: 'drafts', label: 'Drafts' }, true);
  assert.deepEqual(edited, ['live']);
});

test('the open conversation redraws when its draft is put back or deleted, and only then', async () => {
  // Other mail in it is in Trash too, so its folders don't tell.
  const gone = message('gone', ['t']);
  const { view } = await open([RECEIVED, gone, TRASHED]);
  const a = api as unknown as Record<string, unknown>;
  let reloads = 0;
  const v = Object.assign(view, { showThread: async () => { reloads++; } });
  const serve = (messages: MessageDetail[]) => { a.getThread = async () => ({ ...view.openThread!, messages }); };

  serve([RECEIVED, gone, TRASHED]);
  await reader.catchUp(v as never, { message_count: shownThread(view.openThread!).messages.length } as never);
  serve([{ ...RECEIVED, mailbox_ids: ['t'] }, gone, TRASHED]);
  await reader.catchUp(v as never, { message_count: shownThread(view.openThread!).messages.length } as never);
  assert.equal(reloads, 0, 'nothing about the draft changed');

  serve([RECEIVED, gone, { ...TRASHED, mailbox_ids: ['d'] }]);
  await reader.catchUp(v as never, { message_count: shownThread(view.openThread!).messages.length } as never);
  assert.equal(reloads, 1);

  // IMAP: another device moved it, so it has a new id. A saved draft has one too.
  view.openThread = { ...view.openThread!, messages: [RECEIVED, LIVE] };
  serve([RECEIVED, message('saved', ['d'], true)]);
  await reader.catchUp(v as never, { message_count: shownThread(view.openThread!).messages.length } as never);
  assert.equal(reloads, 1);
  serve([RECEIVED, message('moved', ['t'], true)]);
  await reader.catchUp(v as never, { message_count: shownThread(view.openThread!).messages.length } as never);
  assert.equal(reloads, 2);
});

test('the open conversation reloads only when its row counts other than what shows', async () => {
  const { view } = await open([RECEIVED, TRASHED]);
  let reloads = 0;
  const v = Object.assign(view, { showThread: async () => { reloads++; } });
  await reader.catchUp(v as never, { message_count: 1 } as never);
  assert.equal(reloads, 0, 'it would reload on every refresh');
  await reader.catchUp(v as never, { message_count: 2 } as never);
  assert.equal(reloads, 1, 'new mail arrived');
});
