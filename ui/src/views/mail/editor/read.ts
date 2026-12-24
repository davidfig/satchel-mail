// Text and HTML into the editor's document: a draft being opened, or
// something pasted. HTML is parsed without running or loading anything, and
// only what the schema holds is kept.

import { Fragment, type Mark, type Node } from 'prosemirror-model';
import { isPictureUrl, listStart, safeHref, schema } from './schema.ts';

const { nodes, marks } = schema;
const line = (content?: Node[]) => nodes.paragraph.create(null, content);

/** Plain text, a line each. */
export function docFromText(text: string): Node {
  return nodes.doc.create(null, linesFromText(text));
}

export function linesFromText(text: string): Node[] {
  return text.replace(/\r\n?/g, '\n').split('\n').map((l) => line(l ? [schema.text(l)] : undefined));
}

export interface PictureSource {
  src: string;
  id: string;
  name?: string;
}

/** HTML as a document. `picture` turns an `<img>`'s address into one we hold, or null to leave it out.
 *  With `missing`, one left out leaves its description, or "picture" if it's a link, and is reported. */
export function docFromHtml(html: string, picture: (src: string) => PictureSource | null = pasted, missing?: (alt: string) => void): Node {
  const dom = new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${html}</body></html>`, 'text/html');
  const reader = new Reader(picture, missing);
  reader.children(dom.body, { marks: [], pre: false });
  return nodes.doc.create(null, reader.finish());
}

/** Pasted HTML keeps only pictures it carries whole: one on a server would tell the server who reads the mail. */
function pasted(src: string): PictureSource | null {
  return isPictureUrl(src) ? { src, id: newPictureId() } : null;
}

export function newPictureId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(12));
  return `${[...bytes].map((b) => b.toString(16).padStart(2, '0')).join('')}@satchel.email`;
}

const SKIP = new Set(['SCRIPT', 'STYLE', 'HEAD', 'TITLE', 'META', 'LINK', 'TEMPLATE', 'NOSCRIPT', 'OBJECT', 'IFRAME', 'SVG', 'MATH', 'SELECT', 'TEXTAREA', 'BUTTON', 'INPUT', 'VIDEO', 'AUDIO']);
const BLOCK = new Set(['DIV', 'P', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'PRE', 'TABLE', 'TR', 'SECTION', 'ARTICLE', 'HEADER', 'FOOTER', 'MAIN', 'ASIDE', 'NAV', 'FIGURE', 'FIGCAPTION', 'ADDRESS', 'DL', 'DT', 'DD', 'HR', 'FORM', 'FIELDSET', 'CENTER', 'DETAILS', 'SUMMARY']);
/** Blocks browsers show with a blank line around them. */
const SPACED = /^(P|H[1-6])$/;
/** Deeper than anyone nests by hand; the rest is read flat, so hostile HTML can't exhaust the stack. */
const MAX_DEPTH = 40;
const MAX_DOM_DEPTH = 400;

interface Style {
  marks: readonly Mark[];
  pre: boolean;
}

interface Frame {
  blocks: Node[];
  /** A blank line belongs before the next block, if anything comes before it. */
  gap: boolean;
}

class Reader {
  private frames: Frame[] = [{ blocks: [], gap: false }];
  private inline: Node[] = [];
  private endsInSpace = true;
  private depth = 0;
  private picture: (src: string) => PictureSource | null;
  private missing?: (alt: string) => void;

  constructor(picture: (src: string) => PictureSource | null, missing?: (alt: string) => void) {
    this.picture = picture;
    this.missing = missing;
  }

  finish(): Node[] {
    this.endLine();
    const blocks = this.frames[0].blocks.flatMap(unwrapItem);
    return blocks.length ? blocks : [line()];
  }

  children(el: Element, style: Style) {
    if (++this.depth < MAX_DOM_DEPTH) for (const c of [...el.childNodes]) this.node(c, style);
    else this.text(el.textContent ?? '', style);
    this.depth--;
  }

  private node(n: globalThis.Node, style: Style) {
    if (n.nodeType === 3) return this.text(n.nodeValue ?? '', style);
    if (n.nodeType !== 1) return;
    const el = n as Element;
    const tag = el.tagName.toUpperCase();
    const css = (el.getAttribute('style') ?? '').toLowerCase();
    if (SKIP.has(tag) || /display\s*:\s*none/.test(css)) return;
    const inner = this.style(el, tag, css, style);
    if (tag === 'BR') return this.push(this.takeLine());
    if (tag === 'IMG') return this.image(el, style);
    if (tag === 'UL' || tag === 'OL') return this.list(el, tag, inner);
    if (tag === 'LI') return this.item(() => this.children(el, inner));
    if (tag === 'BLOCKQUOTE') return this.quote(el, inner);
    if (!BLOCK.has(tag)) {
      this.children(el, inner);
      if (tag === 'TD' || tag === 'TH') this.text(' ', { ...inner, pre: false });
      return;
    }
    const spaced = SPACED.test(tag) && !/margin(-top|-bottom)?\s*:\s*0/.test(css) && !/\bmso/i.test(el.getAttribute('class') ?? '');
    this.endLine();
    if (spaced) this.top.gap = true;
    this.children(el, inner);
    this.endLine();
    if (spaced) this.top.gap = true;
  }

  private style(el: Element, tag: string, css: string, style: Style): Style {
    let m = style.marks;
    const weight = /font-weight\s*:\s*([a-z0-9]+)/.exec(css)?.[1];
    if (weight ? /^(bold|bolder|[6-9]00)$/.test(weight) : /^(B|STRONG|H[1-6]|TH)$/.test(tag)) m = marks.strong.create().addToSet(m);
    // Google Docs wraps everything it copies in a <b> that isn't bold.
    else if (weight && /^(normal|[1-5]00)$/.test(weight)) m = marks.strong.removeFromSet(m);
    const slant = /font-style\s*:\s*([a-z]+)/.exec(css)?.[1];
    if (slant ? slant !== 'normal' && slant !== 'inherit' : tag === 'I' || tag === 'EM') m = marks.em.create().addToSet(m);
    else if (slant === 'normal') m = marks.em.removeFromSet(m);
    const href = tag === 'A' ? safeHref(el.getAttribute('href')) : null;
    if (href) m = marks.link.create({ href }).addToSet(m);
    const space = /white-space\s*:\s*([a-z-]+)/.exec(css)?.[1];
    return { marks: m, pre: space ? space.startsWith('pre') || space === 'break-spaces' : style.pre || tag === 'PRE' };
  }

  private text(s: string, style: Style) {
    if (style.pre) {
      const lines = s.replace(/\r\n?/g, '\n').split('\n');
      lines.forEach((l, i) => {
        if (i) this.push(this.takeLine());
        this.add(l, style);
        this.endsInSpace = false;
      });
      return;
    }
    let t = s.replace(/[ \t\r\n\f]+/g, ' ');
    if (this.endsInSpace && t.startsWith(' ')) t = t.slice(1);
    if (!t) return;
    this.endsInSpace = t.endsWith(' ');
    // Mail apps write the spaces HTML would drop as no-break ones.
    t = t.replace(/[ \u00a0]{2,}/g, (m) => ' '.repeat(m.length));
    if (!this.inline.length) t = t.replace(/^\u00a0+/, (m) => ' '.repeat(m.length));
    this.add(t, style);
  }

  private add(t: string, style: Style) {
    if (t) this.inline.push(schema.text(t, style.marks));
  }

  private image(el: Element, style: Style) {
    const p = this.picture(el.getAttribute('src') ?? '');
    if (!p) return this.leftOut(el, style);
    const width = Number(el.getAttribute('width'));
    this.inline.push(nodes.image.create({
      src: p.src,
      id: p.id,
      name: p.name || el.getAttribute('alt') || 'picture',
      width: Number.isInteger(width) && width > 0 && width < 10_000 ? width : null,
    }, null, style.marks));
    this.endsInSpace = false;
  }

  private leftOut(el: Element, style: Style) {
    // A pixel or two is a tracker, not something to miss.
    const tiny = ['width', 'height'].some((a) => /^\s*[0-2](px)?\s*$/.test(el.getAttribute(a) ?? ''));
    if (!this.missing || tiny) return;
    const alt = (el.getAttribute('alt') ?? '').trim();
    this.missing(alt);
    if (alt || style.marks.some((m) => m.type === marks.link)) this.text(`[${alt || 'picture'}]`, style);
  }

  private list(el: Element, tag: string, style: Style) {
    this.endLine();
    const found = this.within(() => this.children(el, style));
    // Built up as plain lists: a node per addition would take forever on a long run of them.
    const contents: Node[][] = [];
    for (const n of found) {
      const last = contents[contents.length - 1];
      if (n.type === nodes.list_item) contents.push(childrenOf(n));
      else if (isBlank(n)) continue;
      // Anything straight inside a list, like another list, belongs to the item before it.
      else if (last) last.push(n);
      else contents.push([n]);
    }
    const items = contents.map(item);
    if (!items.length) return;
    this.push(tag === 'UL' ? nodes.bullet_list.create(null, items) : nodes.ordered_list.create({ order: listStart(el.getAttribute('start')) }, items));
  }

  private item(read: () => void) {
    this.endLine();
    const blocks = this.within(read, false);
    if (blocks) this.top.blocks.push(item(blocks));
  }

  private quote(el: Element, style: Style) {
    this.endLine();
    const blocks = this.within(() => this.children(el, style)).flatMap(unwrapItem);
    if (blocks.length) this.push(nodes.blockquote.create(null, blocks));
  }

  /** What `read` adds, on its own. Past `MAX_DEPTH` it's added where it is,
   *  leaving nothing (`flat`) to wrap. */
  private within(read: () => void): Node[];
  private within(read: () => void, flat: false): Node[] | null;
  private within(read: () => void, flat?: false): Node[] | null {
    if (this.frames.length > MAX_DEPTH) {
      read();
      this.endLine();
      return flat === false ? null : [];
    }
    this.frames.push({ blocks: [], gap: false });
    read();
    this.endLine();
    return this.frames.pop()!.blocks;
  }

  private get top() {
    return this.frames[this.frames.length - 1];
  }

  private takeLine(): Node {
    const content = this.inline;
    this.inline = [];
    const last = content[content.length - 1];
    if (last?.isText) {
      // A space HTML ignores at the end of a line, or one kept there on purpose.
      const text = this.endsInSpace ? last.text!.slice(0, -1) : last.text!.replace(/\u00a0$/, ' ');
      content.pop();
      if (text) content.push(schema.text(text, last.marks));
    }
    this.endsInSpace = true;
    return nodes.paragraph.create(null, Fragment.fromArray(joined(content)));
  }

  private endLine() {
    if (this.inline.length) this.push(this.takeLine());
    this.endsInSpace = true;
  }

  private push(block: Node) {
    const { blocks } = this.top;
    if (this.top.gap && blocks.length && !isBlank(blocks[blocks.length - 1]) && !isBlank(block)) blocks.push(line());
    this.top.gap = false;
    blocks.push(block);
  }
}

const isBlank = (n: Node) => n.type === nodes.paragraph && n.childCount === 0;
const unwrapItem = (n: Node): Node[] => (n.type === nodes.list_item ? childrenOf(n) : [n]);

function childrenOf(n: Node): Node[] {
  return Array.from({ length: n.childCount }, (_, i) => n.child(i));
}

function item(content: Node[]): Node {
  const blocks = content.flatMap(unwrapItem);
  return nodes.list_item.create(null, blocks[0]?.type === nodes.paragraph ? blocks : [line(), ...blocks]);
}

/** Neighbouring text with the same marks as one node, as ProseMirror expects. */
function joined(content: Node[]): Node[] {
  const out: Node[] = [];
  for (const n of content) {
    const last = out[out.length - 1];
    if (last?.isText && n.isText && last.sameMarkup(n)) out[out.length - 1] = schema.text(last.text! + n.text!, last.marks);
    else out.push(n);
  }
  return out;
}
