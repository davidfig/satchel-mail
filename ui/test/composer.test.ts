// The composer when a message can't be saved, with the server and the text
// editor replaced by stand-ins. Run with `npm test`.

import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { after, beforeEach, describe, test } from 'node:test';
import { parseHTML } from 'linkedom';

const w = parseHTML('<!doctype html><html><body></body></html>');
Object.assign(globalThis, { document: w.document, Node: w.Node, Element: w.Element, window: globalThis, requestAnimationFrame: () => 0 });

type AnyDraft = Record<string, any>;
const fake = {
  save: async (_: AnyDraft): Promise<{ draft_id: string }> => ({ draft_id: 'new' }),
  edit: async (_: string): Promise<AnyDraft> => ({}),
  /** Types in the open composer, replacing its text. */
  type: (_: string) => {},
  text: () => '',
  /** Sets To, Cc or Bcc in the open composer. */
  address: {} as Record<string, (_: string) => void>,
  send: async (_: AnyDraft) => {},
  replyTyped: false,
  installs: 0,
  offer: (_: string) => {},
};
Object.assign(globalThis, { fake });

const stubs: Record<string, string> = {
  '../../api': 'export const api = { saveDraft: (d) => fake.save(d), editDraft: (id) => fake.edit(id), deleteDraft: async () => {}, send: (d) => fake.send(d) };',
  '../transport': "export const transport = { kind: 'http', host: async (c) => { if (c === 'install_update') fake.installs++; }, onUpdateProgress() {}, onUpdateReady: (f) => { fake.offer = f; } };",
  './changelog': 'export const showChangelog = () => {};',
  '../views/mail/reply-box': 'export const replyTyped = () => fake.replyTyped;',
  '../../state': "export const store = { state: { accounts: [{ id: 'a', email: 'a@x.test', display_name: 'A' }] } };",
  './address-field': "export const addrField = (label, _, set) => { fake.address[label] = set; return document.createElement('div'); };",
  './original': "export const originalBlock = () => ({ el: document.createElement('section'), carried: () => [] });",
  './editor/index': `export const isInPlace = () => false, formatMenu = () => {};
    export function createEditor(d, o) {
      let text = d.body_text;
      fake.type = (t) => { text = t; o.onChange(); };
      fake.text = () => text;
      return { view: { dom: document.createElement('div'), focus() {} }, value: () => ({ body_text: text, body_html: null, pictures: [] }), setLocked() {}, destroy() {}, addPicture: async () => false };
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

const { atRisk, composing, editDraft, openComposer, unsavedBanners } = await import('../src/views/mail/composer.ts');
const { drop, unsaved } = await import('../src/views/mail/unsaved.ts');
const { installUpdates } = await import('../src/app/updates.ts');
installUpdates();

const wait = (ms = 5) => new Promise((r) => setTimeout(r, ms));
const toasts = () => [...w.document.querySelectorAll('.toast')].map((t) => t.firstChild!.textContent);
const click = (el: Element) => el.dispatchEvent(new w.Event('click'));
const button = (root: string, label: string) =>
  [...w.document.querySelectorAll(`${root} button`)].find((b) => b.textContent === label || b.getAttribute('aria-label') === label);
const press = (root: string, label: string) => click(button(root, label)!);
const close = () => press('.composer', 'Close (keeps draft)');
const reopenFirst = () => click(unsavedBanners()[0].querySelector('button')!);
const X = { id: 'x', account_id: 'a', to: [], cc: [], bcc: [], subject: 'X', body_text: 'old', body_html: null, attachments: [] };
const works = async (d: AnyDraft) => ({ draft_id: d.id ?? 'new' });
const fails = async () => { throw new Error('disk'); };
/** Closes the open message for a new one, which can't save it. */
const loseX = async () => {
  fake.save = fails;
  fake.type('newer');
  openComposer({});
  await wait();
};
/** The next draft opened loads until the returned function is called. */
const slowEdit = () => {
  const waiting: (() => void)[] = [];
  fake.edit = (id) => new Promise((r) => waiting.push(() => r({ ...X, id, body_text: `old ${id}` })));
  return waiting;
};

console.warn = () => {};
/** Leaves nothing open, unsaved, on screen, or on a timer. */
const reset = async () => {
  fake.save = works;
  fake.replyTyped = false;
  fake.installs = 0;
  openComposer({});
  await wait();
  close();
  await wait();
  unsaved().forEach(drop);
  w.document.querySelectorAll('.toast .icon-btn').forEach(click);
};
beforeEach(reset);
after(reset);

describe('a composer closed by another message', () => {
  test('says a file couldn’t be read, not only that the rest was saved', async () => {
    const file = { name: 'contract.pdf', size: 5, type: '', arrayBuffer: () => wait(20).then(() => Promise.reject(new Error('gone'))) };
    for (const save of [works, fails]) {
      await reset();
      fake.save = save;
      openComposer(X, { unsaved: true, dropped: { folders: [], files: [file as unknown as File] } });
      await wait();
      openComposer({});
      await wait(40);
      assert.deepEqual(toasts(), ['Couldn’t read contract.pdf, so it isn’t attached.']);
      assert.equal(unsaved().length, save === fails ? 1 : 0);
    }
  });
});

describe('opening a draft', () => {
  test('that loads slowly leaves the newer version alone, reopened meanwhile', async () => {
    openComposer(X);
    await loseX();
    fake.save = works;
    const loaded = slowEdit();
    const editing = editDraft('x');
    await wait();
    reopenFirst();
    loaded.forEach((go) => go());
    await editing;
    assert.equal(fake.text(), 'newer');
  });

  test('already open keeps what was typed while it loaded', async () => {
    openComposer(X);
    const loaded = slowEdit();
    const editing = editDraft('x');
    await wait();
    fake.type('newer');
    loaded.forEach((go) => go());
    await editing;
    assert.equal(fake.text(), 'newer');
  });

  test('reads it again if a composer closed while it loaded', async () => {
    openComposer(X);
    let reads = 0;
    fake.edit = async () => {
      if (!reads++) {
        fake.type('newer');
        close();
        await wait();
        return X;
      }
      return { ...X, body_text: 'newer' };
    };
    await editDraft('x');
    assert.equal(fake.text(), 'newer');
  });

  test('twice opens only the last one asked for', async () => {
    const loaded = slowEdit();
    const both = [editDraft('one'), editDraft('two')];
    await wait();
    loaded.reverse().forEach((go) => go());
    await Promise.all(both);
    assert.equal(fake.text(), 'old two');
  });

  test('from another mail app finds its newer version, whatever its local id', async () => {
    let n = 0;
    fake.edit = async () => ({ ...X, id: `local${++n}` });
    await editDraft('server-message');
    await loseX();
    await editDraft('server-message');
    assert.equal(fake.text(), 'newer');
    assert.equal(unsaved().length, 0);
  });
});

describe('what a restart would lose', () => {
  test('is nothing once what’s open can be saved', async () => {
    openComposer(X);
    fake.type('newer');
    assert.deepEqual(await atRisk(), []);
  });

  test('includes a message that can’t be saved, closed or reopened', async () => {
    openComposer(X);
    await loseX();
    assert.match((await atRisk()).join(), /you closed/);
    reopenFirst();
    assert.match((await atRisk()).join(), /you’re writing/);
  });

  test('waits for a closed message to finish saving', async () => {
    openComposer(X);
    let finished = false;
    fake.save = async (d) => { await wait(20); finished = true; return works(d); };
    fake.type('newer');
    openComposer({});
    assert.deepEqual(await atRisk(), []);
    assert.equal(finished, true);
  });

  test('includes what was typed while it looked', async () => {
    const saved: string[] = [];
    fake.save = async (d) => { await wait(20); saved.push(d.body_text); return works(d); };
    openComposer(X);
    fake.type('one');
    const open = atRisk();
    await wait();
    fake.type('one two');
    assert.deepEqual(await open, []);
    assert.equal(saved.at(-1), 'one two');

    // In a new message, while the closed one is still being saved.
    fake.type('closed');
    openComposer({});
    const other = atRisk();
    await wait();
    fake.type('fresh');
    assert.deepEqual(await other, []);
    assert.equal(saved.at(-1), 'fresh');
  });

  test('is asked about when a save never finishes', async () => {
    let finish!: () => void;
    fake.save = (d) => new Promise((r) => (finish = () => r({ draft_id: d.id })));
    openComposer(X);
    fake.type('newer');
    assert.match((await atRisk(20)).join(), /you’re writing/);
    openComposer({});
    assert.match((await atRisk(20)).join(), /still being saved/);
    finish();
  });
});

describe('text typed while a save is running', () => {
  test('keeps a closing composer open if it can’t be saved', async () => {
    let saves = 0;
    fake.save = async (d) => {
      const first = !saves++;
      await wait(20);
      return first ? works(d) : fails();
    };
    fake.edit = async () => { throw new Error('gone'); };
    openComposer(X);
    fake.type('one');
    close();
    await wait();
    // Opening another draft saves this one too, at the same time.
    const editing = editDraft('other');
    await wait();
    fake.type('one two');
    await editing;
    await wait(80);
    const kept = w.document.querySelector('.composer') ? fake.text() : unsaved()[0]?.draft.body_text;
    assert.equal(kept, 'one two');
  });
});

describe('a new message', () => {
  /** What each draft on the server holds; `failing` saves fail first. */
  const server = (failing = 0) => {
    const drafts = new Map<string, string>();
    let ids = 0;
    fake.save = async (d) => {
      await wait(15);
      if (failing-- > 0) return fails();
      const id = d.id ?? `new${++ids}`;
      drafts.set(id, d.body_text);
      return { draft_id: id };
    };
    return drafts;
  };
  const slowFile = () => ({ folders: [], files: [{ name: 'a.zip', size: 5, type: '', arrayBuffer: () => wait(30).then(() => new ArrayBuffer(5)) } as unknown as File] });

  test('closed twice while a file is read is saved as one draft', async () => {
    for (const again of [close, () => openComposer({})]) {
      const drafts = server();
      openComposer({ subject: 'S', body_text: 'hello' }, { unsaved: true, dropped: slowFile() });
      await wait();
      close();
      await wait();
      again();
      await wait(120);
      assert.deepEqual([...drafts.values()], ['hello']);
      await reset();
    }
  });

  test('whose first save fails while two others wait is saved as one draft', async () => {
    const drafts = server(1);
    openComposer({ subject: 'S', body_text: 'hello' }, { unsaved: true });
    close();
    await wait();
    fake.edit = fails;
    void editDraft('other');
    await wait();
    openComposer({});
    await wait(120);
    assert.deepEqual([...drafts.values()], ['hello']);
  });
});

describe('a message being sent', () => {
  const toBob = { ...X, to: [{ email: 'b@x.test' }] };
  const inert = () => [...w.document.querySelector('.composer')!.children].map((e) => !!(e as HTMLElement).inert);
  const file = { name: 'late.txt', size: 5, type: '', arrayBuffer: async () => new ArrayBuffer(5) };
  const sends = () => {
    const sent: AnyDraft[] = [];
    fake.send = async (d) => { sent.push(d); };
    return sent;
  };

  test('can’t be changed until it’s handed off', async () => {
    const sent = sends();
    fake.save = async (d) => { await wait(20); return works(d); };
    openComposer(toBob);
    fake.type('one');
    assert.ok(inert().every((x) => !x));
    press('.composer', 'Send');
    assert.ok(inert().every((x) => x));
    await wait();
    // Whatever still gets through: text goes along, unchecked addresses don't,
    // and a file is refused out loud.
    fake.type('one two');
    fake.address.To('b@x.test, ann@exam');
    const input = w.document.querySelector('.composer input[type=file]')!;
    Object.defineProperty(input, 'files', { value: [file] });
    input.dispatchEvent(new w.Event('change'));
    await wait();
    assert.match(toasts().join(), /being sent/);
    await wait(60);
    press('.toast', 'Send now');
    await wait();
    assert.deepEqual(sent.map((d) => [d.body_text, d.to, d.attachments.length]), [['one two', [{ email: 'b@x.test' }], 0]]);
  });

  test('can be changed again if it stops at a check', async () => {
    openComposer({ ...X, to: [] });
    press('.composer', 'Send');
    await wait();
    assert.ok(inert().every((x) => !x));

    openComposer({ ...toBob, subject: '' });
    press('.composer', 'Send');
    await wait();
    assert.ok(inert().every((x) => x));
    press('.modal', 'Cancel');
    await wait();
    assert.ok(inert().every((x) => !x));
  });

  test('goes out once when another message replaces it', async () => {
    const sent = sends();
    for (const save of [works, fails]) {
      sent.length = 0;
      fake.save = async (d) => { await wait(20); return save(d); };
      openComposer(toBob);
      fake.type('one');
      press('.composer', 'Send');
      press('.composer', 'Send');
      await wait();
      openComposer({});
      await wait(80);
      press('.toast', 'Send now');
      await wait();
      assert.deepEqual(sent.map((d) => d.body_text), ['one']);
      assert.equal(unsaved().length, 0);
      await reset();
    }
  });
});

describe('a message that couldn’t be saved before it was sent', () => {
  for (const back of ['Undo', 'Send now']) {
    test(`is still unsaved after ${back === 'Undo' ? 'Undo' : 'sending fails'}`, async () => {
      fake.send = fails;
      fake.save = async () => { await wait(20); return fails(); };
      openComposer({ ...X, to: [{ email: 'b@x.test' }] });
      fake.type('newer');
      press('.composer', 'Send');
      await wait();
      openComposer({});
      await wait(80);
      assert.equal(unsaved().length, 0);
      press('.toast', back);
      await wait();
      assert.equal(fake.text(), 'newer');
      close();
      await wait(40);
      assert.ok(w.document.querySelector('.composer'));
      openComposer({});
      await wait(40);
      assert.equal(unsaved()[0]?.draft.body_text, 'newer');
    });
  }

  test('is back in Drafts as it was after Undo, if it was saved', async () => {
    openComposer({ ...X, to: [{ email: 'b@x.test' }] });
    fake.type('newer');
    press('.composer', 'Send');
    await wait();
    press('.toast', 'Undo');
    assert.equal(fake.text(), 'newer');
    fake.save = fails;
    close();
    await wait();
    assert.equal(w.document.querySelector('.composer'), null);
  });
});

test('an update by itself waits for an unsaved message', async () => {
  openComposer(X);
  await loseX();
  close();
  await wait();
  assert.equal(composing(), 'message not saved');
  unsaved().forEach(drop);
  assert.equal(composing(), null);
});

describe('Restart to update', () => {
  let version = 0;
  const restart = async (ms = 5) => {
    fake.offer(`1.${++version}`);
    press('.toast', 'Restart to update');
    await wait(ms);
  };
  const asked = () => w.document.querySelector('.modal-body')?.textContent ?? '';

  test('installs at once when nothing would be lost', async () => {
    openComposer(X);
    fake.type('newer');
    await restart();
    assert.equal(asked(), '');
    assert.equal(fake.installs, 1);
  });

  test('asks first when a message can’t be saved, and offers again after Cancel', async () => {
    fake.save = fails;
    openComposer(X);
    fake.type('newer');
    await restart();
    assert.match(asked(), /you’re writing/);
    press('.modal', 'Cancel');
    await wait();
    assert.equal(fake.installs, 0);
    assert.ok(button('.toast', 'Restart to update'));
    await restart();
    press('.modal', 'Restart anyway');
    await wait();
    assert.equal(fake.installs, 1);
  });

  test('asks about a typed reply, and about a message being sent', async () => {
    fake.replyTyped = true;
    await restart();
    assert.match(asked(), /A reply you’ve typed/);
    press('.modal', 'Cancel');
    fake.replyTyped = false;
    openComposer({ ...X, to: [{ email: 'b@x.test' }] });
    press('.composer', 'Send');
    await wait();
    await restart();
    assert.match(asked(), /about to be sent/);
    press('.modal', 'Cancel');
    press('.toast', 'Undo');
    assert.equal(fake.installs, 0);
  });

  test('says it’s saving when that takes a while', async () => {
    fake.save = async (d) => { await wait(400); return works(d); };
    openComposer(X);
    fake.type('newer');
    await restart(350);
    assert.ok(toasts().includes('Saving your message…'));
    await wait(100);
    assert.ok(!toasts().includes('Saving your message…'));
    assert.equal(fake.installs, 1);
  });
});
