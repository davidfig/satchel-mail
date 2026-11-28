// Updating by itself (src/app/auto-update.ts): when the app may install a downloaded update.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { AUTO_UPDATE_GAP_MS, autoUpdateTick, type AutoUpdateHost } from '../src/app/auto-update.ts';

const MIN = 60_000;

function host(over: Partial<AutoUpdateHost> = {}) {
  let applied = 0;
  let now = 100 * MIN;
  const h: AutoUpdateHost = {
    now: () => now,
    minutes: () => 15,
    lastActivity: () => now - 20 * MIN,
    busy: () => null,
    pending: async () => '0.1.22',
    apply: async () => void applied++,
    lastUpdate: () => null,
    noteUpdate: () => {},
    ...over,
  };
  return { h, applied: () => applied, advance: (ms: number) => (now += ms) };
}

test('off does nothing', async () => {
  const { h, applied } = host({ minutes: () => 0 });
  assert.equal(await autoUpdateTick(h), 'off');
  assert.equal(applied(), 0);
});

test('waits until the app has been left alone for the chosen time', async () => {
  let last = 0;
  const { h, applied } = host({ lastActivity: () => last });
  last = h.now() - 14 * MIN;
  assert.equal(await autoUpdateTick(h), 'active');
  last = h.now() - 15 * MIN;
  assert.equal(await autoUpdateTick(h), 'updating');
  assert.equal(applied(), 1);
});

test('waits while a message is being written, without asking the host', async () => {
  let asked = 0;
  const { h, applied } = host({ busy: () => 'composer open', pending: async () => (asked++, '0.1.22') });
  assert.equal(await autoUpdateTick(h), 'busy');
  assert.equal(asked, 0);
  assert.equal(applied(), 0);
});

test('with nothing downloaded, nothing happens', async () => {
  const { h, applied } = host({ pending: async () => null });
  assert.equal(await autoUpdateTick(h), 'none');
  assert.equal(applied(), 0);
});

test('an update that did not take is not tried again at once', async () => {
  let last: number | null = null;
  const { h, applied, advance } = host({ lastUpdate: () => last, noteUpdate: (at) => void (last = at) });
  assert.equal(await autoUpdateTick(h), 'updating');
  advance(AUTO_UPDATE_GAP_MS - 1);
  assert.equal(await autoUpdateTick(h), 'recent');
  advance(1);
  assert.equal(await autoUpdateTick(h), 'updating');
  assert.equal(applied(), 2);
});

test('something started while asking the host puts it off', async () => {
  let busy: string | null = null;
  const { h, applied } = host({ busy: () => busy, pending: async () => ((busy = 'send waiting'), '0.1.22') });
  assert.equal(await autoUpdateTick(h), 'busy');
  assert.equal(applied(), 0);
});

test('a look while installing does nothing, so it never installs twice', async () => {
  let release!: () => void;
  let applied = 0;
  const { h } = host({ apply: () => new Promise<void>((r) => ((release = r), applied++)) });
  const first = autoUpdateTick(h);
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(await autoUpdateTick(h), 'busy');
  release();
  assert.equal(await first, 'updating');
  assert.equal(applied, 1);
});
