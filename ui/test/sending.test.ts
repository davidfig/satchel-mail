// Sends waiting out their undo window (src/views/mail/sending.ts) and drafts
// opened meanwhile, with the server and the text editor replaced by stand-ins.
// Run with `npm test`.

import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { beforeEach, mock, test } from 'node:test';
import { parseHTML } from 'linkedom';

const w = parseHTML('<!doctype html><html><body></body></html>');
Object.assign(globalThis, { document: w.document, Node: w.Node, Element: w.Element, window: globalThis, requestAnimationFrame: () => 0 });

type AnyDraft = Record<string, any>;
/** The server: drafts by id, what was sent, and which draft each message in Drafts is. */
const fake = {
  drafts: new Map<string, AnyDraft>(),
  sent: [] as AnyDraft[],
  source: {} as Record<string, string>,
  save: async (d: AnyDraft) => {
    const id = d.id ?? `new${fake.drafts.size}`;
    fake.drafts.set(id, structuredClone({ ...d, id }));
    return { draft_id: id, version: fake.version(id) };
  },
  /** Names what's saved, as the core does. */
  version: (id: string): string => JSON.stringify(fake.drafts.get(id) ?? null),
  edit: async (message: string): Promise<AnyDraft> => {
    const id = fake.source[message];
    return { ...structuredClone(fake.drafts.get(id)!), version: fake.version(id) };
  },
  send: async (d: AnyDraft, version?: string): Promise<void> => {
    if (version !== undefined && version !== fake.version(d.id)) throw Object.assign(new Error('this draft was changed, sent or deleted since you opened it'), { code: 'conflict' });
    fake.sent.push(structuredClone(d));
  },
  type: (_: string) => {},
};
Object.assign(globalThis, { fake });

const stubs: Record<string, string> = {
  '../../api': `export const api = {
    saveDraft: (d) => fake.save(d), editDraft: (m) => fake.edit(m), send: (d, v) => fake.send(d, v),
    deleteDraft: async (id) => { fake.drafts.delete(id); } };`,
  '../../state': "export const store = { state: { accounts: [{ id: 'a', email: 'a@x.test', display_name: 'A' }] } };",
  './address-field': "export const addrField = () => document.createElement('div');",
  './original': "export const originalBlock = () => ({ el: document.createElement('section'), carried: () => [] });",
  './editor/index': `export const isInPlace = () => false, formatMenu = () => {};
    export function createEditor(d, o) {
      let text = d.body_text;
      const dom = document.createElement('p');
      dom.textContent = text;
      dom.className = 'text';
      fake.type = (t) => { dom.textContent = text = t; o.onChange(); };
      return { view: { dom, focus() {} }, value: () => ({ body_text: text, body_html: null, pictures: [] }), setLocked() {}, destroy() {}, addPicture: async () => false };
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
mock.timers.enable({ apis: ['setTimeout', 'setInterval'] });

const { composing, editDraft, openComposer, unsavedBanners } = await import('../src/views/mail/composer.ts');
const { drop, unsaved } = await import('../src/views/mail/unsaved.ts');
const { sendsWaiting, sendWithUndo } = await import('../src/views/mail/sending.ts');

const settle = async () => { for (let i = 0; i < 60; i++) await Promise.resolve(); };
const pass = async (ms: number) => { await settle(); mock.timers.tick(ms); await settle(); };
const toasts = () => [...w.document.querySelectorAll('.toast')].map((t) => t.firstChild!.textContent!).join('\n');
const composers = () => w.document.querySelectorAll('.composer').length;
const text = () => w.document.querySelector('.composer .text')?.textContent;
const press = async (root: string, label: string) => {
  const b = [...w.document.querySelectorAll(`${root} button`)].find((x) => x.textContent === label || x.getAttribute('aria-label') === label);
  assert.ok(b, `no ${label} button`);
  b.dispatchEvent(new w.Event('click'));
  await settle();
};
const type = async (t: string) => { fake.type(t); await pass(4000); };
const works = { save: fake.save, edit: fake.edit, send: fake.send };

/** Opens draft x, types, and presses Send. */
async function sendX() {
  await editDraft('mx');
  fake.type('SENT TEXT');
  await press('.composer', 'Send');
  assert.equal(composers(), 0);
}

beforeEach(async () => {
  Object.assign(fake, works);
  if (composers()) await press('.composer', 'Close (keeps draft)');
  await pass(60_000);
  w.document.querySelectorAll('.toast .icon-btn').forEach((b) => b.dispatchEvent(new w.Event('click')));
  fake.drafts.clear();
  fake.sent = [];
  unsaved().forEach(drop);
  fake.source = { mx: 'x', my: 'y' };
  for (const id of ['x', 'y']) fake.drafts.set(id, { id, account_id: 'a', to: [{ name: null, email: 'b@x.test' }], cc: [], bcc: [], subject: `Draft ${id}`, body_text: 'old', body_html: null, attachments: [] });
});

test('opening a draft waiting to be sent stops the send, so nothing typed is lost', async () => {
  await sendX();
  await editDraft('mx');
  assert.equal(text(), 'SENT TEXT');
  await pass(1);
  assert.match(toasts(), /^Not sent: you opened it again/m);
  assert.doesNotMatch(toasts(), /Sending in/, 'no Undo left to open an older version');
  await type('SENT TEXT + NEWER');
  await pass(10_000);
  assert.deepEqual(fake.sent, []);
  assert.equal(text(), 'SENT TEXT + NEWER');
  assert.equal(fake.drafts.get('x')!.body_text, 'SENT TEXT + NEWER');
  await press('.composer', 'Send');
  await pass(5000);
  assert.deepEqual(fake.sent.map((d) => d.body_text), ['SENT TEXT + NEWER']);
});

test('it opens the text being sent, even if that couldn’t be saved', async () => {
  await editDraft('mx');
  fake.save = async () => { throw new Error('disk'); };
  const warn = mock.method(console, 'warn', () => {});
  fake.type('SENT TEXT');
  await press('.composer', 'Send');
  warn.mock.restore();
  fake.save = works.save;
  await editDraft('mx');
  assert.equal(text(), 'SENT TEXT');
  await pass(4000);
  assert.equal(fake.drafts.get('x')!.body_text, 'SENT TEXT');
});

test('a draft from elsewhere, given a new id each time it’s opened, is known by its message', async () => {
  let n = 0;
  fake.edit = async () => ({ ...structuredClone(fake.drafts.get('x')!), id: `copy${n++}` });
  await editDraft('mx');
  await press('.composer', 'Send');
  await editDraft('mx');
  await pass(10_000);
  assert.deepEqual(fake.sent, []);
  assert.equal(composers(), 1);
});

test('opening another draft lets the send go', async () => {
  await sendX();
  await editDraft('my');
  await pass(5000);
  assert.deepEqual(fake.sent.map((d) => d.id), ['x']);
  assert.equal(text(), 'old');
});

test('a send doesn’t go out while a draft that may be it is still loading', async () => {
  await sendX();
  let loaded = () => {};
  fake.edit = (m) => new Promise((r) => (loaded = () => r(works.edit(m))));
  fake.source.moved = 'x';
  const opening = editDraft('moved');
  await pass(6000);
  assert.deepEqual(fake.sent, []);
  assert.equal(composing(), 'send waiting');
  assert.match(toasts(), /^Not sent yet: waiting for a draft to open/);
  loaded();
  await opening;
  await pass(6000);
  assert.deepEqual(fake.sent, []);
  assert.equal(text(), 'SENT TEXT');
});

test('a draft that fails to load lets the send go', async () => {
  await sendX();
  fake.edit = async () => { throw new Error('offline'); };
  await editDraft('other');
  await pass(5000);
  assert.equal(fake.sent.length, 1);
});

test('opened while it’s going out, it reopens only if the send fails', async () => {
  for (const fails of [false, true]) {
    await sendX();
    let finish = () => {};
    fake.send = () => new Promise((ok, no) => (finish = () => (fails ? no(new Error('bad address')) : ok(undefined))));
    await pass(5000);
    assert.equal(sendsWaiting(), true);
    const opening = editDraft('mx');
    await settle();
    assert.equal(composers(), 0);
    finish();
    await opening;
    await settle();
    await pass(1);
    assert.equal(composers(), fails ? 1 : 0);
    assert.match(toasts(), fails ? /Not sent: bad address/ : /already been sent/);
    assert.equal(sendsWaiting(), false);
  }
  assert.equal(text(), 'SENT TEXT');
});

test('a draft changed or discarded in another window isn’t sent, and keeps both versions', async () => {
  for (const other of ['THEIRS', null]) {
    await sendX();
    if (other) fake.drafts.get('x')!.body_text = other;
    else fake.drafts.delete('x');
    await pass(5000);
    await pass(1);
    assert.deepEqual(fake.sent, []);
    assert.match(toasts(), /Not sent: this draft was changed, sent or deleted since you opened it\. Your version is open/);
    assert.equal(text(), 'SENT TEXT');
    await press('.composer', 'Close (keeps draft)');
    assert.equal(fake.drafts.get('x')?.body_text, other ?? undefined);
    assert.ok([...fake.drafts.values()].some((d) => d.id !== 'x' && d.body_text === 'SENT TEXT'));
  }
});

test('Undo and Send now still work, once', async () => {
  await sendX();
  await press('.toast', 'Undo');
  assert.equal(text(), 'SENT TEXT');
  await pass(10_000);
  assert.deepEqual(fake.sent, []);
  await press('.composer', 'Send');
  await press('.toast', 'Send now');
  await pass(10_000);
  assert.equal(fake.sent.length, 1);
});

/** Makes drafts load only when the returned function is called, with what was saved when they were asked for. */
function slowly() {
  const waiting: (() => void)[] = [];
  fake.edit = async (m) => {
    const d = await works.edit(m);
    return new Promise((r) => waiting.push(() => r(d)));
  };
  return () => waiting.splice(0).forEach((go) => go());
}

test('Undo while the same draft loads leaves what’s typed after it alone', async () => {
  await sendX();
  // Its message changed when the save synced.
  fake.source.moved = 'x';
  const load = slowly();
  const opening = editDraft('moved');
  await settle();
  await press('.toast', 'Undo');
  fake.type('SENT TEXT + NEWER');
  load();
  await opening;
  assert.equal(text(), 'SENT TEXT + NEWER');
  await pass(4000);
  assert.equal(fake.drafts.get('x')!.body_text, 'SENT TEXT + NEWER');
});

test('opening the draft twice while it loads stops the send and opens it once', async () => {
  await sendX();
  fake.source.moved = 'x';
  const waiting: (() => void)[] = [];
  fake.edit = async (m) => {
    const d = await works.edit(m);
    return new Promise((r) => waiting.push(() => r(d)));
  };
  const both = [editDraft('moved'), editDraft('moved')];
  await settle();
  assert.equal(waiting.length, 2);
  waiting[1]();
  await settle();
  fake.type('SENT TEXT + NEWER');
  waiting[0]();
  await Promise.all(both);
  await pass(10_000);
  assert.equal(composers(), 1);
  assert.equal(text(), 'SENT TEXT + NEWER');
  assert.deepEqual(fake.sent, []);
});

test('a message that can’t be saved stays reachable when another reopens over it', async (t) => {
  t.mock.method(console, 'warn', () => {});
  const ways: Record<string, () => Promise<unknown>> = {
    'opened from Drafts': () => editDraft('mx'),
    'opened from Drafts, its message changed': () => editDraft('moved'),
    Undo: () => press('.toast', 'Undo'),
    'a failed send': async () => {
      fake.send = async () => { throw new Error('bad address'); };
      await pass(5000);
    },
  };
  for (const [way, reopen] of Object.entries(ways)) {
    Object.assign(fake, works);
    await sendX();
    fake.source.moved = 'x';
    openComposer({ subject: 'Z' });
    fake.type('Z TEXT');
    fake.save = async (d) => { if (d.subject === 'Z') throw new Error('disk'); return works.save(d); };
    await reopen();
    await settle();
    await pass(1);
    assert.equal(text(), 'SENT TEXT', way);
    assert.equal(unsavedBanners().length, 1, way);
    assert.equal(unsaved()[0].draft.body_text, 'Z TEXT', way);
    // Not replaced by the one about Z, which has its bar.
    if (way === 'a failed send') assert.match(toasts(), /Not sent: bad address/);
    else if (way !== 'Undo') assert.match(toasts(), /Not sent: you opened it again/, way);
    await pass(10_000);
    assert.deepEqual(fake.sent, [], way);
    await press('.composer', 'Close (keeps draft)');
    unsaved().forEach(drop);
  }
});

test('opening some other draft still stops at a message that can’t be saved', async (t) => {
  t.mock.method(console, 'warn', () => {});
  await sendX();
  openComposer({ subject: 'Z' });
  fake.type('Z TEXT');
  fake.save = async () => { throw new Error('disk'); };
  await editDraft('my');
  assert.equal(text(), 'Z TEXT');
  assert.match(toasts(), /so the draft wasn’t opened/);
  await pass(5000);
  assert.equal(fake.sent.length, 1);
  fake.save = works.save;
  fake.type('Z TEXT');
});

test('a send held by a slow draft says so, can be undone, and reopens in the end', async () => {
  for (const undo of [true, false]) {
    await sendX();
    const load = slowly();
    const opening = editDraft('my');
    await pass(5000);
    assert.match(toasts(), /Not sent yet: waiting for a draft to open/);
    // Ten seconds from when the draft began to load, not from now.
    await pass(4900);
    assert.match(toasts(), /Not sent yet/);
    if (undo) await press('.toast', 'Undo');
    else {
      await pass(200);
      assert.equal(toasts(), '“Draft x” is open again and wasn’t sent: the draft you opened is taking too long.');
    }
    assert.equal(text(), 'SENT TEXT');
    load();
    await opening;
    await pass(10_000);
    assert.equal(text(), 'SENT TEXT', 'the slow one doesn’t replace it');
    assert.deepEqual(fake.sent, []);
    fake.edit = works.edit;
    await press('.composer', 'Close (keeps draft)');
  }
});

test('Send now while a draft loads waits for it too', async () => {
  await sendX();
  const load = slowly();
  const opening = editDraft('my');
  await settle();
  await press('.toast', 'Send now');
  assert.match(toasts(), /Not sent yet: waiting for a draft to open/);
  assert.deepEqual(fake.sent, []);
  load();
  await opening;
  await settle();
  assert.equal(fake.sent.length, 1);
  assert.doesNotMatch(toasts(), /Not sent yet/);
});

test('a load whose draft isn’t wanted any more holds nothing', async () => {
  for (const next of [() => openComposer({}), () => editDraft('mx2')]) {
    fake.source.mx2 = 'y';
    await sendX();
    slowly();
    void editDraft('my');
    await settle();
    fake.edit = works.edit;
    await next();
    await pass(5000);
    assert.deepEqual(fake.sent.map((d) => d.id), ['x']);
    fake.sent = [];
    fake.drafts.get('x')!.body_text = 'old';
    await press('.composer', 'Close (keeps draft)');
  }
});

test('a stuck load holds sends only for its first ten seconds', async () => {
  const load = slowly();
  const opening = editDraft('my');
  await pass(10_000);
  sendWithUndo({ ...fake.drafts.get('x'), id: null } as never, () => {});
  await pass(5000);
  assert.equal(fake.sent.length, 1);
  load();
  await opening;
});

test('two held sends reopen together, and the notice says which one is open', async () => {
  await sendX();
  await editDraft('my');
  await press('.composer', 'Send');
  fake.source.mz = 'z';
  fake.drafts.set('z', { ...fake.drafts.get('y'), id: 'z' });
  const load = slowly();
  const opening = editDraft('mz');
  await pass(10_000);
  await pass(1);
  assert.match(toasts(), /“Draft y” is open again and wasn’t sent: the draft you opened is taking too long\. “Draft x” wasn’t sent either\./);
  assert.equal(w.document.querySelector<HTMLInputElement>('.composer .subject')!.getAttribute('value') ?? '', 'Draft y');
  load();
  await opening;
  await pass(10_000);
  assert.deepEqual(fake.sent, []);
});

test('a failed send says why at once, whatever the message it closed is doing', async (t) => {
  t.mock.method(console, 'warn', () => {});
  await sendX();
  openComposer({ subject: 'Z' });
  fake.type('Z TEXT');
  let finish = () => {};
  // Every try fails, once it's let go.
  const slow = new Promise<void>((r) => (finish = r));
  fake.save = async (d) => { if (d.subject === 'Z') { await slow; throw new Error('disk'); } return works.save(d); };
  fake.send = async () => { throw new Error('bad address'); };
  await pass(5000);
  assert.match(toasts(), /Not sent: bad address/);
  const first = w.document.querySelector('.toast');
  finish();
  await settle();
  await pass(1);
  assert.match(toasts(), /^Not sent: bad address$/, 'and again once the other’s notice is up');
  assert.notEqual(w.document.querySelector('.toast'), first);
});

test('a notice about an earlier send doesn’t come back once the message is sent again', async (t) => {
  t.mock.method(console, 'warn', () => {});
  await sendX();
  openComposer({ subject: 'Z' });
  fake.type('Z TEXT');
  let finish = () => {};
  // Every try fails, once it's let go.
  const slow = new Promise<void>((r) => (finish = r));
  fake.save = async (d) => { if (d.subject === 'Z') { await slow; throw new Error('disk'); } return works.save(d); };
  fake.send = async () => { throw new Error('bad address'); };
  await pass(5000);
  assert.match(toasts(), /Not sent: bad address/);
  fake.send = works.send;
  await press('.composer', 'Send');
  await press('.toast', 'Send now');
  assert.match(toasts(), /^Sent$/);
  finish();
  await settle();
  await pass(1);
  assert.doesNotMatch(toasts(), /Not sent/);
  assert.equal(fake.sent.length, 1);
});
