// Messages that were closed but couldn't be saved. Run with `npm test`.

import assert from 'node:assert/strict';
import { beforeEach, describe, test } from 'node:test';
import type { Draft } from '../src/types/index.ts';
import { closedSaved, drop, hold, holdsUnsaved, holdUnlessSaved, onUnsaved, reopen, unsaved, unsavedName, type Unsaved } from '../src/views/mail/unsaved.ts';

const message = (subject: string, more: Partial<Draft> = {}): Unsaved => ({
  draft: { id: null, account_id: 'a', to: [], cc: [], bcc: [], subject, body_text: 'Hi', body_html: null, attachments: [], ...more } as Draft,
});
const subjects = () => unsaved().map((m) => m.draft.subject);

beforeEach(() => unsaved().forEach(drop));

describe('unsaved messages', () => {
  test('one that saves is not held, and counts as unsaved until it has', async () => {
    let done!: (ok: boolean) => void;
    const saved = holdUnlessSaved(new Promise((r) => (done = r)), () => message('a'));
    assert.equal(holdsUnsaved(), true);
    done(true);
    assert.equal(await saved, true);
    assert.equal(holdsUnsaved(), false);
    assert.deepEqual(subjects(), []);
  });

  test('several that fail are all kept, whole, until each is opened', async () => {
    const files = [{ filename: 'a.txt', mime_type: 'text/plain', data_base64: 'YQ==' }];
    const one = message('one', { body_html: '<div><b>Hi</b></div>', attachments: files });
    await holdUnlessSaved(Promise.resolve(false), () => one);
    await holdUnlessSaved(Promise.resolve(false), () => message('two'));
    assert.deepEqual(subjects(), ['one', 'two']);
    const opened: Unsaved[] = [];
    reopen(one, (m) => opened.push(m));
    reopen(one, (m) => opened.push(m));
    assert.deepEqual(opened, [one]);
    assert.deepEqual(subjects(), ['two']);
    assert.equal(holdsUnsaved(), true);
  });

  test('one sent or discarded while it was saving is not held', async () => {
    assert.equal(await holdUnlessSaved(Promise.resolve(false), () => null), false);
    assert.equal(holdsUnsaved(), false);
  });

  test('reopening puts the open one on the list, and a failed open loses nothing', () => {
    const one = message('one');
    hold(one);
    assert.throws(() => reopen(one, () => { throw new Error('no'); }));
    assert.deepEqual(subjects(), ['one']);
    reopen(one, () => hold(message('was open')));
    assert.deepEqual(subjects(), ['was open']);
  });

  test('says when the list changes, and waits for saves under way', async () => {
    let changes = 0;
    onUnsaved(() => changes++);
    void holdUnlessSaved(new Promise((r) => setTimeout(() => r(false), 5)), () => message('late'));
    await closedSaved();
    assert.deepEqual(subjects(), ['late']);
    assert.equal(changes, 1);
  });

  test('is named by its subject, or who it’s to', () => {
    assert.equal(unsavedName(message(' Lunch ')), '“Lunch”');
    assert.equal(unsavedName(message('', { cc: [{ name: 'Bob', email: 'bob@x.test' }] })), 'Your message to Bob');
    assert.equal(unsavedName(message('')), 'Your message');
  });
});
