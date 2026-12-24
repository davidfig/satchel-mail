// Run with `npm test`.

import assert from 'node:assert/strict';
import { beforeEach, describe, mock, test } from 'node:test';
import { parseHTML } from 'linkedom';

const { document, Node, Element, Event } = parseHTML('<!doctype html><html><body></body></html>');
Object.assign(globalThis, { document, Node, Element });
mock.timers.enable({ apis: ['setTimeout'] });
const { h } = await import('../src/lib/dom.ts');
const { dropZone, installDrops } = await import('../src/lib/drop.ts');
type Dropped = import('../src/lib/drop.ts').Dropped;
installDrops();

const file = (name: string) => ({ name, size: 1 });
const item = (name: string, folder = false) => ({ kind: 'file', getAsFile: () => file(name), webkitGetAsEntry: () => ({ isDirectory: folder, name }) });

function fire(el: globalThis.Element, type: string, dt: Record<string, unknown> = {}) {
  const e = new Event(type, { bubbles: true, cancelable: true });
  const dataTransfer = { types: ['Files'], files: [], items: [], dropEffect: 'unset', ...dt };
  Object.assign(e, { dataTransfer });
  el.dispatchEvent(e);
  return { prevented: e.defaultPrevented, effect: dataTransfer.dropEffect };
}

describe('dropping files', () => {
  let zone: HTMLElement, body: HTMLElement, outside: HTMLElement, got: Dropped[];
  beforeEach(() => {
    mock.timers.tick(1000);
    got = [];
    body = h('textarea');
    zone = h('section', body);
    outside = h('div', 'mail');
    dropZone(zone, 'Drop to attach', (d) => got.push(d));
    document.body.replaceChildren(zone, outside);
  });

  test('a zone takes them, even over a text field in it', () => {
    assert.deepEqual(fire(body, 'dragover'), { prevented: true, effect: 'copy' });
    assert.ok(zone.classList.contains('drop-over'));
    assert.ok(document.body.classList.contains('file-drag'));
    assert.ok(fire(body, 'drop', { items: [item('a.pdf'), item('b.png')] }).prevented);
    assert.deepEqual(got.map((d) => d.files.map((f) => f.name)), [['a.pdf', 'b.png']]);
    assert.ok(!zone.classList.contains('drop-over'));
    assert.ok(!document.body.classList.contains('file-drag'));
  });

  test('folders come as names', () => {
    fire(zone, 'drop', { items: [item('Photos', true), item('a.pdf')] });
    assert.deepEqual(got[0].folders, ['Photos']);
    assert.deepEqual(got[0].files.map((f) => f.name), ['a.pdf']);
  });

  test('anywhere else refuses them, so the page is never replaced', () => {
    fire(zone, 'dragover');
    assert.deepEqual(fire(outside, 'dragover'), { prevented: true, effect: 'none' });
    assert.ok(!zone.classList.contains('drop-over'));
    assert.ok(fire(outside, 'drop', { items: [item('a.pdf')] }).prevented);
    assert.equal(got.length, 0);
  });

  test('the highlight goes when the drag leaves', () => {
    fire(zone, 'dragover');
    mock.timers.tick(400);
    fire(zone, 'dragover');
    mock.timers.tick(400);
    assert.ok(zone.classList.contains('drop-over'));
    mock.timers.tick(200);
    assert.ok(!zone.classList.contains('drop-over'));
    assert.ok(!document.body.classList.contains('file-drag'));
  });

  test('text still drops into text fields, and nowhere else', () => {
    const text = { types: ['text/plain'] };
    assert.deepEqual(fire(body, 'dragover', text), { prevented: false, effect: 'unset' });
    assert.equal(fire(body, 'drop', text).prevented, false);
    assert.deepEqual(fire(outside, 'dragover', text), { prevented: true, effect: 'none' });
    assert.ok(fire(outside, 'drop', text).prevented);
    assert.equal(got.length, 0);
  });
});
