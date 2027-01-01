// Undo for Discard (src/views/mail/discarding.ts), with the server and the text
// editor replaced by stand-ins. Run with `npm test`.

import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { beforeEach, test } from 'node:test';
import { parseHTML } from 'linkedom';

const w = parseHTML('<!doctype html><html><body></body></html>');
Object.assign(globalThis, { document: w.document, Node: w.Node, Element: w.Element, window: globalThis, requestAnimationFrame: () => 0 });
Object.defineProperty(globalThis, 'navigator', { value: { platform: 'MacIntel', userAgent: '' }, configurable: true });

type AnyDraft = Record<string, any>;
const fake = {
  saved: [] as AnyDraft[],
  calls: [] as string[],
  edit: {} as AnyDraft,
  delete: async () => {},
  /** What `trashDraft` can put back. */
  undo: [] as unknown[],
  type: (_: string) => {},
  mailboxes: [] as AnyDraft[],
};
Object.assign(globalThis, { fake });

const stubs: Record<string, string> = {
  '../../api': `export const api = {
    saveDraft: async (d) => { fake.saved.push(structuredClone(d)); return { draft_id: d.id ?? 'new' + fake.saved.length, version: 'v' }; },
    editDraft: async (m) => { fake.calls.push('edit ' + m); return structuredClone(fake.edit); },
    deleteDraft: async (id) => { fake.calls.push('delete ' + id); await fake.delete(); },
    trashDraft: async (id) => { fake.calls.push('trash ' + id); return { undo: fake.undo }; },
    restore: async (p) => { fake.calls.push('restore ' + p.length); } };`,
  '../../state': "export const store = { state: { accounts: [{ id: 'a', email: 'a@x.test', display_name: 'A' }], get mailboxes() { return fake.mailboxes; } } };",
  './address-field': "export const addrField = () => document.createElement('div');",
  './original': "export const originalBlock = () => ({ el: document.createElement('section'), carried: () => [] });",
  './editor/index': `export const isInPlace = (_, a) => !!a.content_id, formatMenu = () => {};
    export function createEditor(d, o) {
      let text = d.body_text;
      const pictures = d.attachments.filter((a) => a.content_id);
      fake.type = (t) => { text = t; o.onChange(); };
      return { view: { dom: document.createElement('p'), focus() {} }, value: () => ({ body_text: text, body_html: d.body_html, pictures }), setLocked() {}, destroy() {}, addPicture: async () => false };
    }`,
};
registerHooks({
  resolve(spec, ctx, next) {
    if (stubs[spec]) return { url: `data:text/javascript,${encodeURIComponent(stubs[spec])}`, shortCircuit: true };
    // The app leaves out `.ts`, which Vite fills in.
    if (spec.startsWith('.') && ctx.parentURL && existsSync(new URL(`${spec}.ts`, ctx.parentURL))) return next(`${spec}.ts`, ctx);
    return next(spec, ctx);
  },
});

const { editDraft, openComposer } = await import('../src/views/mail/composer.ts');
const { drop, unsaved } = await import('../src/views/mail/unsaved.ts');
const { installUndo } = await import('../src/lib/undo.ts');
const { installShortcuts } = await import('../src/lib/ui.ts');
installShortcuts();
installUndo();

const wait = (ms = 10) => new Promise((r) => setTimeout(r, ms));
const toasts = () => [...w.document.querySelectorAll('.toast')].map((t) => t.firstChild!.textContent);
const composers = () => w.document.querySelectorAll('.composer').length;
const press = async (root: string, label: string) => {
  const b = [...w.document.querySelectorAll(`${root} button`)].find((x) => x.textContent === label || x.getAttribute('aria-label') === label);
  assert.ok(b, `no ${label} button`);
  b.dispatchEvent(new w.Event('click'));
  await wait();
};
const commandZ = async () => {
  const e = new w.Event('keydown', { bubbles: true });
  Object.assign(e, { key: 'z', code: 'KeyZ', metaKey: true, ctrlKey: false, shiftKey: false, altKey: false });
  w.document.body.dispatchEvent(e);
  await wait();
};
/** Presses the composer's trash button, and Discard in the question it asks. */
const discard = async () => {
  await press('.composer', 'Discard draft');
  await press('.modal', 'Discard');
};
/** Closes the open composer and answers what it saved. */
const saved = async () => {
  await press('.composer', 'Close (keeps draft)');
  return fake.saved.at(-1)!;
};
const file = { filename: 'plan.pdf', mime_type: 'application/pdf', data_base64: 'JVBERg==' };
const picture = { filename: 'cat.png', mime_type: 'image/png', data_base64: 'iVBORw==', content_id: 'cat' };
const X = { id: 'x', account_id: 'a', to: [{ name: null, email: 'bob@x.test' }], cc: [], bcc: [], subject: 'Plans', body_text: 'old', body_html: '<p>old <img src="cid:cat"></p>', in_reply_to: 'm1', forward_of: null, leave_out: ['f2'], include_original: true, attachments: [file, picture] };

console.warn = () => {};
beforeEach(() => {
  Object.assign(fake, { saved: [], calls: [], delete: async () => {}, undo: [], mailboxes: [{ account_id: 'a', role: 'trash' }] });
});

for (const [how, undo] of [['the Undo button', () => press('.toast', 'Undo')], ['⌘Z', commandZ]] as const) {
  test(`${how} brings a discarded draft back whole, as a new draft`, async () => {
    openComposer(X, { title: 'Draft', source: 'm9' });
    fake.type('newer');
    await discard();
    assert.equal(composers(), 0);
    assert.deepEqual(fake.calls, ['delete x']);
    assert.ok(toasts().includes('Draft discarded'));
    await undo();
    assert.equal(composers(), 1);
    assert.ok(!toasts().includes('Draft discarded'));
    const d = await saved();
    const { to, ...rest } = d;
    assert.deepEqual(to.map((a: AnyDraft) => a.email), ['bob@x.test']);
    const { to: _, ...whole } = X;
    assert.deepEqual(rest, { ...whole, id: null, from: null, body_text: 'newer' });
    // Once: there's nothing more to undo.
    await commandZ();
    assert.equal(composers(), 0);
  });
}

test('a draft brought back is saved at once, not at the next autosave', async () => {
  openComposer(X);
  await discard();
  assert.equal(fake.saved.length, 0);
  await commandZ();
  assert.deepEqual(fake.saved.map((d) => [d.id, d.subject, d.attachments.length]), [[null, 'Plans', 2]]);
  // Closing it has nothing more to save, so there's only one draft.
  await press('.composer', 'Close (keeps draft)');
  assert.equal(fake.saved.length, 1);
});

test('a file still being read when it was discarded comes back too', async () => {
  const slow = { name: 'slow.txt', size: 2, type: 'text/plain', arrayBuffer: () => wait(40).then(() => new TextEncoder().encode('hi').buffer) } as unknown as File;
  openComposer({ ...X, attachments: [] }, { dropped: { files: [slow], folders: [] } });
  await wait();
  await discard();
  await wait(60);
  await commandZ();
  assert.deepEqual((await saved()).attachments.map((a: AnyDraft) => [a.filename, a.data_base64]), [['slow.txt', 'aGk=']]);
});

test('a draft that couldn’t be deleted is open again with what was typed', async () => {
  fake.delete = async () => { throw new Error('offline'); };
  openComposer(X);
  fake.type('newer');
  await discard();
  assert.ok(toasts().some((t) => t!.startsWith('Couldn’t discard the draft')));
  const d = await saved();
  assert.deepEqual([d.id, d.body_text], ['x', 'newer']);
  await commandZ();
  assert.equal(composers(), 0, 'nothing to undo');
});

test('a draft another message closed behind the question is still discarded', async () => {
  openComposer(X);
  await press('.composer', 'Discard draft');
  openComposer({ id: 'y', subject: 'Other' });
  await press('.modal', 'Discard');
  assert.deepEqual(fake.calls, ['delete x']);
  assert.equal(composers(), 1, 'the other message stays open');
  await commandZ();
  assert.equal((await saved()).subject, 'Plans');
});

test('a failed discard leaves another message that was opened meanwhile open', async () => {
  fake.delete = async () => { throw new Error('offline'); };
  openComposer(X);
  await press('.composer', 'Discard draft');
  openComposer({ id: 'y', subject: 'Other' });
  await press('.modal', 'Discard');
  assert.deepEqual(unsaved().map((m) => m.draft.subject), ['Plans']);
  await press('.composer', 'Close (keeps draft)');
  assert.equal(composers(), 0);
  drop(unsaved()[0]);
});

test('a formatted draft is deleted, with no Undo, when there’s no Trash to keep it in', async () => {
  fake.mailboxes = [];
  fake.edit = { ...X, loses_formatting: true, version: 'v' };
  await editDraft('m9');
  await discard();
  assert.deepEqual(fake.calls, ['edit m9', 'delete x']);
  assert.ok(toasts().includes('Draft deleted'));
  await commandZ();
  assert.equal(composers(), 0);
});

test('an empty message closes with nothing to undo', async () => {
  openComposer({});
  await press('.composer', 'Discard draft');
  assert.equal(composers(), 0);
  await commandZ();
  assert.equal(composers(), 0);
});

test('a draft with formatting Satchel can’t edit goes to Trash, and Undo opens the original', async () => {
  fake.edit = { ...X, loses_formatting: true, version: 'v' };
  fake.undo = [{}];
  await editDraft('m9');
  await discard();
  assert.deepEqual(fake.calls, ['edit m9', 'trash m9']);
  await commandZ();
  assert.deepEqual(fake.calls, ['edit m9', 'trash m9', 'restore 1', 'edit m9']);
  assert.ok(w.document.querySelector('.composer-formatted'));
  fake.undo = [];
  await discard();
  assert.ok(toasts().includes('This draft is already in Trash or deleted.'));
  await commandZ();
  assert.equal(composers(), 0);
});
