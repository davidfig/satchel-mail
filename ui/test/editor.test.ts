// The message editor's document: what comes in, and what goes out.

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { DOMParser } from 'linkedom';
import { EditorState, TextSelection } from 'prosemirror-state';
import type { Command } from 'prosemirror-state';
import type { Node } from 'prosemirror-model';
import { bulletList, linkAt, numberedList, quote } from '../src/views/mail/editor/commands.ts';
import { docFromHtml, docFromText } from '../src/views/mail/editor/read.ts';
import { typedHref } from '../src/views/mail/editor/schema.ts';
import { isPlain, sliceText, toHtml, toText, written } from '../src/views/mail/editor/write.ts';

globalThis.DOMParser = DOMParser as unknown as typeof globalThis.DOMParser;

const read = (html: string) => {
  const doc = docFromHtml(html);
  doc.check();
  return doc;
};
const PNG = 'data:image/png;base64,UE5H';

describe('plain text', () => {
  test('goes out exactly as typed', () => {
    for (const text of ['', 'Hi', 'Hi\n\nBob  \n  indented\ttab', '\n\nOn Monday, Bob wrote:\n> a\n>\n> b', 'trailing\n']) {
      const w = written(docFromText(text));
      assert.deepEqual(w, { body_text: text, body_html: null, pictures: [] });
    }
  });
});

describe('reading HTML', () => {
  const text = (html: string, want: string) => assert.equal(toText(read(html)), want, html);

  test('has the lines a browser shows', () => {
    text('<div>One</div><div>Two</div>', 'One\nTwo');
    text('<div dir="ltr">Hi,<div><br></div><div>See you.</div></div>', 'Hi,\n\nSee you.');
    text('One<br>Two<br><br>Three<br>', 'One\nTwo\n\nThree');
    text('<p>One</p>\n<p>Two</p>', 'One\n\nTwo');
    text('<p class="MsoNormal">One</p><p class="MsoNormal">Two</p>', 'One\nTwo');
    text('<p>One</p><p><br></p><p>Two</p>', 'One\n\nTwo');
    text('  a \n b <b> c</b>  ', 'a b c');
    text('<pre>a\n  b\n\nc</pre>', 'a\n  b\n\nc');
    text('<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>', 'a b\nc');
    text('<style>p{}</style><script>x</script><span style="display:none">no</span>yes', 'yes');
    text('', '');
  });

  test('keeps bold, italic, links, lists and quotes', () => {
    const html = '<div><b>Bold</b> <i>it</i> <a href="https://x.test/a">there</a></div><ul style="margin:0"><li>One<ul style="margin:0"><li>Deep</li></ul></li><li>Two</li></ul><ol start="3" style="margin:0"><li>x</li></ol><blockquote style="margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex"><div>q</div></blockquote>';
    assert.equal(toHtml(read(html)), html);
    text(html, 'Bold it there (https://x.test/a)\n- One\n  - Deep\n- Two\n3. x\n> q');
  });

  test('reads bold and italic from styles too', () => {
    assert.equal(toHtml(read('<b style="font-weight:normal"><span style="font-weight:700">a</span>b<span style="font-style:italic">c</span></b>')), '<div><b>a</b>b<i>c</i></div>');
  });

  test('a picture left out leaves its description and link when asked', () => {
    let missed = 0;
    const doc = docFromHtml('See <a href="https://x.test/c"><img alt="View chart"></a><a href="https://x.test/d"><img></a><img width="1" height="1" alt="t"><img>', () => null, () => missed++);
    assert.equal(toHtml(doc), '<div>See <a href="https://x.test/c">[View chart]</a><a href="https://x.test/d">[picture]</a></div>');
    assert.equal(missed, 3);
  });

  test('a long run of stray blocks in a list is read quickly', () => {
    const start = performance.now();
    docFromHtml('<ul><li>x</li>' + '<p>y</p>'.repeat(20_000) + '</ul>').check();
    assert.ok(performance.now() - start < 5000);
  });

  test('drops links and pictures that could do harm', () => {
    assert.equal(toHtml(read('<a href="javascript:alert(1)">a</a><img src="https://x.test/pixel.png"><img src="cid:none"><img src="data:image/svg+xml;base64,AA==">')), '<div>a</div>');
    const doc = read(`<img src="${PNG}" alt="cat.png" width="20">`);
    const { pictures, body_html } = written(doc);
    assert.equal(pictures.length, 1);
    assert.deepEqual([pictures[0].filename, pictures[0].mime_type, pictures[0].data_base64], ['cat.png', 'image/png', 'UE5H']);
    assert.ok(body_html!.includes(`src="cid:${pictures[0].content_id}" alt="cat.png" width="20"`), body_html!);
    assert.equal(toText(doc), '[cat.png]');
  });

  test('odd nesting still makes a document', () => {
    text('<ul><li>One</li><ul><li>Deep</li></ul></ul>', '- One\n  - Deep');
    text('<li>stray</li>', 'stray');
    text('<ul>loose<li>One</li></ul>', '- loose\n- One');
    text('<blockquote><li>a</li></blockquote>', '> a');
    text('<ul></ul><blockquote></blockquote>x', 'x');
    for (const tag of ['div', 'blockquote', 'b']) text(`${`<${tag}>`.repeat(2000)}deep${`</${tag}>`.repeat(2000)}`, `${tag === 'blockquote' ? `${'>'.repeat(40)} ` : ''}deep`);
    read(`${'<ul><li>'.repeat(300)}deep`);
  });

  test('random HTML makes a valid document that reads back the same', () => {
    let seed = 7;
    const pick = <T>(a: T[]) => a[(seed = (seed * 1103515245 + 12345) & 0x7fffffff) % a.length];
    const bits = ['a', ' ', 'b ', '&nbsp;', '\n', '<br>', '<div>', '</div>', '<p>', '</p>', '<ul>', '</ul>', '<ol>', '</ol>', '<li>', '</li>', '<b>', '</b>', '<i>', '</i>', '<blockquote>', '</blockquote>', '<a href="https://x.test">', '</a>', '<td>', `<img src="${PNG}">`];
    for (let i = 0; i < 3000; i++) {
      const html = Array.from({ length: 14 }, () => pick(bits)).join('');
      const doc = read(html);
      const out = toHtml(doc);
      const held = (src: string) => (src.startsWith('cid:') ? { src: PNG, id: src.slice(4) } : null);
      const again = docFromHtml(out, held);
      again.check();
      assert.equal(toHtml(again).replaceAll('\u00a0', ' '), out.replaceAll('\u00a0', ' '), html);
    }
  });
});

describe('writing', () => {
  test('keeps spaces HTML would drop', () => {
    const doc = read('<div>\u00a0 a \u00a0<b>b</b>\u00a0</div>');
    assert.equal(toText(doc), '  a  b ');
    assert.equal(toHtml(doc), '<div>\u00a0 a \u00a0<b>b</b>\u00a0</div>');
  });

  test('says where a link goes only when its text does not', () => {
    assert.equal(toText(read('<a href="https://x.test/">x.test</a> <a href="mailto:b@x.test">b@x.test</a> <a href="mailto:b@x.test">Bob</a> <a href="https://x.test/a">a <b>b</b></a>')), 'x.test b@x.test Bob (b@x.test) a b (https://x.test/a)');
  });

  test('escapes what was typed', () => {
    assert.equal(toHtml(docFromText('<b>&"')), '<div>&lt;b&gt;&amp;&quot;</div>');
  });
});

describe('copying as plain text', () => {
  test('keeps the lines', () => {
    const doc = docFromText('a\nb\n\nc');
    assert.equal(sliceText(doc.slice(1, doc.content.size - 1)), 'a\nb\n\nc');
    assert.equal(sliceText(doc.slice(1, 2)), 'a');
    const list = read('<ul><li>one</li><li>two</li></ul>');
    assert.equal(sliceText(list.slice(3, list.content.size - 3)), '- one\n- two');
  });
});

describe('commands', () => {
  const run = (doc: Node, c: Command, from = 1, to = doc.content.size - 1) => {
    let state = EditorState.create({ doc, selection: TextSelection.create(doc, from, to) });
    c(state, (tr) => { state = state.apply(tr); });
    return state;
  };

  test('lists turn on, change kind and turn off again', () => {
    const doc = docFromText('a\nb');
    const list = run(doc, bulletList);
    assert.equal(toText(list.doc), '- a\n- b');
    const numbers = run(list.doc, numberedList, 3, list.doc.content.size - 3);
    assert.equal(toText(numbers.doc), '1. a\n2. b');
    const off = run(numbers.doc, numberedList, 3, numbers.doc.content.size - 3);
    assert.equal(toText(off.doc), 'a\nb');
    assert.ok(isPlain(off.doc), 'plain again, so it goes out as plain text');
  });

  test('quotes turn on and off', () => {
    const on = run(docFromText('a\nb'), quote);
    assert.equal(toText(on.doc), '> a\n> b');
    assert.ok(isPlain(run(on.doc, quote, 2, on.doc.content.size - 2).doc));
  });

  test('a link is found whole from anywhere in it', () => {
    const doc = read('ab <a href="https://x.test/a">cd<b>ef</b></a> gh');
    const at = (n: number) => linkAt(EditorState.create({ doc, selection: TextSelection.create(doc, n) }));
    for (const n of [4, 6, 8]) assert.deepEqual(at(n), { from: 4, to: 8, href: 'https://x.test/a' }, String(n));
    assert.equal(at(2), null);
    assert.equal(at(10), null);
  });

  test('typed addresses', () => {
    for (const [typed, href] of [['x.test/a', 'https://x.test/a'], ['bob@x.test', 'mailto:bob@x.test'], ['HTTP://x.test', 'HTTP://x.test'], ['localhost:80/a', 'https://localhost:80/a'], ['javascript:alert(1)', null], ['two words', null], ['', null]]) assert.equal(typedHref(typed!), href, typed!);
  });
});
