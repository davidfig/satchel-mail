// Run with `npm test`.

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { describe, test } from 'node:test';
import { GOLEMDOCS_BUILD, GOLEMDOCS_COMMIT, readFromViewer, viewerUrl } from '../src/lib/golemdocs.ts';

describe('readFromViewer', () => {
  test('reads what the viewer sends', () => {
    assert.deepEqual(readFromViewer({ type: 'golemdocs:ready' }), { type: 'golemdocs:ready' });
    assert.deepEqual(readFromViewer({ type: 'golemdocs:opened', name: 'a.docx', format: 'docx', pages: 3 }), { type: 'golemdocs:opened', name: 'a.docx', format: 'docx', pages: 3 });
    assert.deepEqual(readFromViewer({ type: 'golemdocs:error', message: 'Damaged' }), { type: 'golemdocs:error', message: 'Damaged' });
    assert.deepEqual(readFromViewer({ type: 'golemdocs:link', url: 'https://example.com' }), { type: 'golemdocs:link', url: 'https://example.com' });
  });

  test('ignores anything else, and takes nothing on trust', () => {
    assert.equal(readFromViewer(null), null);
    assert.equal(readFromViewer('golemdocs:ready'), null);
    assert.equal(readFromViewer({ type: 'golemdocs:open', bytes: new ArrayBuffer(1), name: 'x' }), null);
    assert.equal(readFromViewer({ type: 'golemdocs:link', url: 42 }), null);
    assert.equal(readFromViewer({ type: 'golemdocs:link', url: 'x'.repeat(9000) }), null);
    assert.deepEqual(readFromViewer({ type: 'golemdocs:error', message: { toString: () => 'x' } }), { type: 'golemdocs:error', message: '' });
    assert.deepEqual(readFromViewer({ type: 'golemdocs:opened', name: 1, format: null, pages: '3' }), { type: 'golemdocs:opened', name: '', format: '', pages: 0 });
  });
});

describe('readFromViewer: print', () => {
  const bytes = (text: string) => new TextEncoder().encode(text).buffer;

  test('takes a PDF to print, and nothing else', () => {
    const pdf = bytes('%PDF-1.7\n');
    assert.deepEqual(readFromViewer({ type: 'golemdocs:print', name: 'x.pdf', bytes: pdf }), { type: 'golemdocs:print', bytes: pdf });
    assert.equal(readFromViewer({ type: 'golemdocs:print', name: 'x.pdf', bytes: bytes('<html>') }), null);
    assert.equal(readFromViewer({ type: 'golemdocs:print', name: 'x.pdf', bytes: new ArrayBuffer(0) }), null);
    assert.equal(readFromViewer({ type: 'golemdocs:print', name: 'x.pdf', bytes: '%PDF-1.7' }), null);
  });

  test('reads that the PDF couldn’t be made', () => {
    assert.deepEqual(readFromViewer({ type: 'golemdocs:printError', message: 'no' }), { type: 'golemdocs:printError', message: 'no' });
  });
});

describe('readFromViewer: keys', () => {
  test('reads a key the viewer passes on, as KeyboardEvent has it', () => {
    const esc = { type: 'golemdocs:key', key: 'Escape', code: 'Escape', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, repeat: false };
    assert.deepEqual(readFromViewer(esc), esc);
    assert.deepEqual(readFromViewer({ type: 'golemdocs:key', key: 'ArrowRight', code: 'ArrowRight', metaKey: true, repeat: true }),
      { type: 'golemdocs:key', key: 'ArrowRight', code: 'ArrowRight', shiftKey: false, ctrlKey: false, altKey: false, metaKey: true, repeat: true });
  });

  test('takes modifiers only when they are really true, and nothing else from the message', () => {
    const m = readFromViewer({ type: 'golemdocs:key', key: 'f', code: 7, ctrlKey: 'yes', metaKey: 1, bubbles: true, target: 'x' });
    assert.deepEqual(m, { type: 'golemdocs:key', key: 'f', code: '', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, repeat: false });
  });

  test('ignores keys that are not keys', () => {
    assert.equal(readFromViewer({ type: 'golemdocs:key' }), null);
    assert.equal(readFromViewer({ type: 'golemdocs:key', key: '' }), null);
    assert.equal(readFromViewer({ type: 'golemdocs:key', key: 'x'.repeat(40) }), null);
  });
});

describe('viewerUrl', () => {
  test('is the pinned build’s page under the host’s base', () => {
    assert.match(GOLEMDOCS_BUILD, new RegExp(`^${GOLEMDOCS_COMMIT.slice(0, 12)}-[0-9a-f]{6}$`));
    assert.equal(viewerUrl('golemdocs://localhost/'), `golemdocs://localhost/${GOLEMDOCS_BUILD}/viewer.html`);
    assert.equal(viewerUrl('http://127.0.0.1:7781/golemdocs'), `http://127.0.0.1:7781/golemdocs/${GOLEMDOCS_BUILD}/viewer.html`);
  });
});

describe('the vendored fonts', () => {
  const fonts = new URL(`../public/golemdocs/${GOLEMDOCS_BUILD}/fonts/`, import.meta.url);
  const read = (path: string) => readFileSync(new URL(path, fonts));
  const manifest = JSON.parse(read('manifest.json').toString()) as { families: { id: string; licenseFile?: string; page?: { coverage: string }; faces: { atlas: string; layout: string }[] }[] };

  test('the folder is named for them, so a changed set is never read from the cache', () => {
    assert.equal(GOLEMDOCS_BUILD.slice(13), createHash('sha256').update(read('manifest.json')).digest('hex').slice(0, 6));
  });

  test('every file they name is there', () => {
    for (const f of manifest.families) {
      const files = [f.licenseFile, f.page?.coverage, ...f.faces.flatMap((x) => [x.atlas, x.layout])].filter((p) => p !== undefined);
      for (const p of files) assert.ok(existsSync(new URL(p, fonts)), p);
    }
  });

  test('they draw Traditional Chinese, rare characters in names included', () => {
    const ranges = manifest.families.filter((f) => f.id.startsWith('noto-sans-tc-')).map((f) => JSON.parse(read(f.page!.coverage).toString()) as number[]);
    const has = (c: string) => ranges.some((r) => r.some((from, i) => i % 2 === 0 && c.codePointAt(0)! >= from && c.codePointAt(0)! <= r[i + 1]));
    // Every Chinese character of Big5, the Traditional Chinese standard: 5,401 common and 7,652 less common.
    const big5 = new TextDecoder('big5');
    const missing: string[] = [];
    let count = 0;
    for (let hi = 0xa4; hi <= 0xf9; hi++) {
      for (let lo = 0x40; lo <= 0xfe; lo++) {
        if ((lo > 0x7e && lo < 0xa1) || (hi === 0xc6 && lo > 0x7e) || hi === 0xc7 || hi === 0xc8 || (hi === 0xf9 && lo > 0xd5)) continue;
        const c = big5.decode(new Uint8Array([hi, lo]));
        count++;
        if (!has(c)) missing.push(c);
      }
    }
    assert.equal(count, 13053);
    assert.deepEqual(missing, []);
  });
});
