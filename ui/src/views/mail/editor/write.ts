// The editor's document as it goes out: HTML, and the plain text beside it.

import type { Node, Slice } from 'prosemirror-model';
import type { OutgoingAttachment } from '../../../types';
import { schema } from './schema.ts';

const { nodes, marks } = schema;

export interface Written {
  body_text: string;
  /** Null when plain text says it all. */
  body_html: string | null;
  /** The pictures `body_html` shows. */
  pictures: OutgoingAttachment[];
}

export function written(doc: Node): Written {
  return isPlain(doc)
    ? { body_text: toText(doc), body_html: null, pictures: [] }
    : { body_text: toText(doc), body_html: toHtml(doc), pictures: picturesIn(doc) };
}

/** Whether it's only lines of text, with nothing plain text would lose. */
export function isPlain(doc: Node): boolean {
  let plain = true;
  doc.descendants((n) => {
    if ((n.type !== nodes.paragraph && !n.isText) || n.marks.length) plain = false;
    return plain;
  });
  return plain;
}

/** What's copied as plain text: the same lines it would be sent as. */
export function sliceText({ content }: Slice): string {
  const first = content.firstChild;
  if (!first) return '';
  if (first.isInline) return lineText(nodes.paragraph.create(null, content));
  return toText(nodes.doc.create(null, first.type === nodes.list_item ? nodes.bullet_list.create(null, content) : content));
}

function picturesIn(doc: Node): OutgoingAttachment[] {
  const out = new Map<string, OutgoingAttachment>();
  doc.descendants((n) => {
    if (n.type !== nodes.image) return;
    const m = /^data:([^;,]+);base64,(.*)$/s.exec(n.attrs.src);
    if (m) out.set(n.attrs.id, { filename: n.attrs.name, mime_type: m[1], data_base64: m[2], content_id: n.attrs.id });
  });
  return [...out.values()];
}

const escape = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const map = <T>(n: Node, f: (c: Node, i: number) => T): T[] => Array.from({ length: n.childCount }, (_, i) => f(n.child(i), i));

// ---------------------------------------------------------------- HTML

export function toHtml(doc: Node): string {
  return map(doc, blockHtml).join('');
}

function blockHtml(n: Node): string {
  const inside = () => map(n, blockHtml).join('');
  switch (n.type) {
    // No space above and below, as in the editor; readers add some otherwise.
    case nodes.bullet_list: return `<ul style="margin:0">${inside()}</ul>`;
    case nodes.ordered_list: return `<ol${n.attrs.order === 1 ? '' : ` start="${n.attrs.order}"`} style="margin:0">${inside()}</ol>`;
    // The first line has no element of its own: Outlook would space it.
    case nodes.list_item: return `<li>${lineHtml(n.child(0))}${map(n, (c, i) => (i ? blockHtml(c) : '')).join('')}</li>`;
    case nodes.blockquote: return `<blockquote style="margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex">${inside()}</blockquote>`;
    default: return `<div>${lineHtml(n)}</div>`;
  }
}

function lineHtml(p: Node): string {
  // Spaces HTML would drop (at either end, and after another) are written as
  // no-break ones, so the line reads as it was typed.
  let after = true;
  const out = map(p, (n, i) => {
    let s: string;
    if (n.type === nodes.image) {
      after = false;
      s = `<img src="cid:${escape(n.attrs.id)}" alt="${escape(n.attrs.name)}"${n.attrs.width ? ` width="${n.attrs.width}"` : ''} style="max-width:100%;height:auto">`;
    } else {
      const text = n.text!.replace(/\t/g, '    ');
      const last = i === p.childCount - 1;
      s = '';
      for (let j = 0; j < text.length; j++) {
        const space = text[j] === ' ';
        const hidden = space && (after || (last && j === text.length - 1));
        s += hidden ? '\u00a0' : text[j];
        after = space && !hidden;
      }
      s = escape(s);
    }
    const has = (m: typeof marks.link) => m.isInSet(n.marks);
    if (has(marks.em)) s = `<i>${s}</i>`;
    if (has(marks.strong)) s = `<b>${s}</b>`;
    const link = has(marks.link);
    return link ? `<a href="${escape(link.attrs.href)}">${s}</a>` : s;
  });
  return out.join('') || '<br>';
}

// ---------------------------------------------------------------- text

export function toText(doc: Node): string {
  return map(doc, blockText).flat().join('\n');
}

function blockText(n: Node): string[] {
  switch (n.type) {
    case nodes.bullet_list:
    case nodes.ordered_list:
      return map(n, (li, i) => {
        const mark = n.type === nodes.bullet_list ? '- ' : `${n.attrs.order + i}. `;
        return map(li, blockText).flat().map((l, j) => (j ? (l && ' '.repeat(mark.length) + l) : mark + l));
      }).flat();
    case nodes.blockquote:
      return map(n, blockText).flat().map((l) => (l.startsWith('>') ? `>${l}` : `> ${l}`.trimEnd()));
    default:
      return [lineText(n)];
  }
}

function lineText(p: Node): string {
  let out = '';
  let linkAt = 0;
  map(p, (n, i) => {
    const link = marks.link.isInSet(n.marks);
    const same = (j: number) => !!link && j >= 0 && j < p.childCount && !!marks.link.isInSet(p.child(j).marks)?.eq(link);
    if (!same(i - 1)) linkAt = out.length;
    out += n.type === nodes.image ? `[${n.attrs.name}]` : n.text;
    // A link's address follows its text, once the whole link is written.
    if (link && !same(i + 1) && bare(out.slice(linkAt)) !== bare(link.attrs.href)) out += ` (${link.attrs.href.replace(/^mailto:/i, '')})`;
  });
  return out;
}

/** An address without its scheme and last slash, to compare with a link's text. */
const bare = (s: string) => s.trim().replace(/^(https?:\/\/|mailto:)/i, '').replace(/\/$/, '').toLowerCase();
