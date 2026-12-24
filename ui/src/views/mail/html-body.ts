// A bubble's formatted text (0096). The sender's HTML never goes on the page:
// it's read into the editor's few kinds of formatting, and elements are made
// from those. What they quoted opens in a sandboxed frame, looking as it did.

import type { Node } from 'prosemirror-model';
import { h } from '../../lib/dom';
import { messageParts } from '../../lib/thread';
import type { DeceptiveLink, MessageDetail } from '../../types';
import { docFromHtml } from './editor/read';
import { htmlFrame, linkedText, messageLink, quoteToggle } from './message-body';

/** Far more than anyone types, in characters of HTML. */
const MAX_HTML = 300_000;

interface Links {
  cautious: boolean;
  deceptive: DeceptiveLink[];
}

/** The message with its formatting and pictures, or null if its HTML has nothing we can show.
 *  `showOriginal` swaps in the full-width view; `showHistory` starts with the quoted history open. */
export function htmlBody(m: MessageDetail, cautious: boolean, showOriginal: () => void, showHistory: boolean): HTMLElement | null {
  // Laying out a huge message as separate elements could freeze the app. Pictures don't count.
  if (m.html_body!.replace(/"data:image\/[^"<>]*"/gi, '').length > MAX_HTML) return null;
  const links = { cautious, deceptive: m.deceptive_links ?? [] };
  const picture = (src: string) => (isShown(src, m.remote_images_allowed) ? { src, id: '' } : null);
  const el = h('div.text-body');
  const loadImages = () => h('button.link.small', { title: 'Show the whole message as it was sent, where you can load its images', on: { click: showOriginal } }, 'Remote images are hidden. Show original');
  let empty = true;
  let missing = false;
  let opened = false;
  for (const part of messageParts(m.html_body!, m.subject)) {
    if (part.quoted) {
      const block = h('div.quoted.framed', { hidden: true });
      const toggle = quoteToggle(block, () => {
        block.append(htmlFrame(part.html, cautious, m.remote_images_allowed, links.deceptive));
        if (m.remote_images_blocked) block.append(loadImages());
      });
      if ((part.open || showHistory) && !opened) {
        opened = true;
        toggle.click();
      }
      el.append(toggle, block);
      continue;
    }
    const blocks = trimmed(docFromHtml(part.html, picture, () => { missing = true; }));
    if (blocks.length) empty = false;
    el.append(...blocks.map((n) => render(n, links)));
  }
  if (empty) return null;
  if (missing && m.remote_images_blocked) el.append(loadImages());
  return el;
}

/** Pictures the message carries, and ones on the web if they may load. */
function isShown(src: string, remote: boolean): boolean {
  return /^data:image\//i.test(src) || (remote && /^(https?:)?\/\//i.test(src));
}

/** The document's blocks, without blank lines at either end. */
function trimmed(doc: Node): Node[] {
  const blocks = Array.from({ length: doc.childCount }, (_, i) => doc.child(i));
  const blank = (n: Node) => n.type.name === 'paragraph' && !n.textContent.trim() && !hasPicture(n);
  while (blocks.length && blank(blocks[0])) blocks.shift();
  while (blocks.length && blank(blocks[blocks.length - 1])) blocks.pop();
  return blocks;
}

function hasPicture(n: Node): boolean {
  let found = false;
  n.forEach((c) => { found ||= c.type.name === 'image'; });
  return found;
}

function render(n: Node, links: Links): HTMLElement {
  const inside: (HTMLElement | string)[] = [];
  n.forEach((c) => inside.push(...(c.isInline ? inline(c, links) : [render(c, links)])));
  switch (n.type.name) {
    case 'bullet_list': return h('ul', inside);
    case 'ordered_list': return h('ol', { start: n.attrs.order }, inside);
    case 'list_item': return h('li', inside);
    case 'blockquote': return h('blockquote', inside);
    default: return h('div', inside.length ? inside : h('br'));
  }
}

function inline(n: Node, links: Links): (HTMLElement | string)[] {
  const marks = new Map(n.marks.map((m) => [m.type.name, m]));
  const href = marks.get('link')?.attrs.href as string | undefined;
  let out: (HTMLElement | string)[];
  if (n.type.name === 'image') {
    const img = h('img', { src: n.attrs.src, alt: n.attrs.name, width: n.attrs.width ? String(n.attrs.width) : undefined, referrerpolicy: 'no-referrer' });
    if (href) {
      const a = messageLink(href, '', links.cautious, links.deceptive);
      a.append(img);
      out = [a];
    } else out = [img];
  } else out = href ? [messageLink(href, n.text!, links.cautious, links.deceptive)] : linkedText(n.text!, links.cautious);
  if (marks.has('em')) out = [h('em', out)];
  if (marks.has('strong')) out = [h('strong', out)];
  return out;
}
