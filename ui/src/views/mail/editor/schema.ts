// What a message being written can hold (0095): lines, bold, italic, links,
// lists, quotes and pictures. No DOM here, so it runs under `node --test`.

import { Schema } from 'prosemirror-model';

export type LinkHref = string & { readonly linkHref?: true };

/** The address if it's a kind of link we write (web or email), else null. */
export function safeHref(href: string | null | undefined): LinkHref | null {
  const h = (href ?? '').trim();
  return /^(https?:\/\/|mailto:)[^\s]/i.test(h) ? h : null;
}

/** What someone typed as a link's address: "x.test/a" and "bob@x.test" are enough. */
export function typedHref(text: string): LinkHref | null {
  const t = text.trim();
  if (!t || /\s/.test(t)) return null;
  if (safeHref(t)) return t;
  if (/^[^@/:]+@[^@/:]+\.[^@/:]+$/.test(t)) return `mailto:${t}`;
  // A port isn't a scheme: "localhost:80", "x.test:8080/a".
  if (/^[a-z][a-z0-9+.-]*:/i.test(t) && !/^[^/:]+:\d+(\/|$)/.test(t)) return null;
  return `https://${t}`;
}

/** Whether a data URL holds a kind of picture mail apps show. */
export const isPictureUrl = (src: string) => /^data:image\/(png|jpeg|gif|webp);base64,/i.test(src);

export const schema = new Schema({
  nodes: {
    doc: { content: 'block+' },
    paragraph: {
      content: 'inline*',
      group: 'block',
      // A line, not a spaced paragraph: what the writer sees is what goes out.
      parseDOM: [{ tag: 'div' }, { tag: 'p' }],
      toDOM: () => ['div', 0],
    },
    blockquote: { content: 'block+', group: 'block', defining: true, parseDOM: [{ tag: 'blockquote' }], toDOM: () => ['blockquote', 0] },
    bullet_list: { content: 'list_item+', group: 'block', parseDOM: [{ tag: 'ul' }], toDOM: () => ['ul', 0] },
    ordered_list: {
      content: 'list_item+',
      group: 'block',
      attrs: { order: { default: 1 } },
      parseDOM: [{ tag: 'ol', getAttrs: (el) => ({ order: listStart(el.getAttribute('start')) }) }],
      toDOM: (n) => (n.attrs.order === 1 ? ['ol', 0] : ['ol', { start: n.attrs.order }, 0]),
    },
    list_item: { content: 'paragraph block*', defining: true, parseDOM: [{ tag: 'li' }], toDOM: () => ['li', 0] },
    /** `src` is the whole picture as a data URL; `id` is its Content-ID when sent. */
    image: {
      inline: true,
      group: 'inline',
      draggable: true,
      attrs: { src: {}, id: {}, name: { default: 'picture' }, width: { default: null } },
      toDOM: (n) => ['img', { src: n.attrs.src, alt: n.attrs.name, ...(n.attrs.width ? { width: n.attrs.width } : {}) }],
    },
    text: { group: 'inline' },
  },
  marks: {
    link: {
      attrs: { href: {} },
      inclusive: false,
      parseDOM: [{ tag: 'a[href]', getAttrs: (el) => { const href = safeHref(el.getAttribute('href')); return href ? { href } : false; } }],
      toDOM: (m) => ['a', { href: m.attrs.href, 'data-tooltip': m.attrs.href }, 0],
    },
    strong: { parseDOM: [{ tag: 'strong' }, { tag: 'b' }], toDOM: () => ['strong', 0] },
    em: { parseDOM: [{ tag: 'em' }, { tag: 'i' }], toDOM: () => ['em', 0] },
  },
});

/** An ordered list's `start`, if it's one a list can have. */
export function listStart(v: string | null): number {
  const n = Number(v ?? 1);
  return Number.isInteger(n) && n >= 0 && n < 1e6 ? n : 1;
}
