// Pure thread helpers: quote detection and which messages to fold. No app imports,
// so they run under `node --test` (see ui/test/).

import type { Address, DeceptiveLink, MessageDetail } from '../types';

/** Show the first message, a fold, then this many before the first new one. */
const CONTEXT_BEFORE_NEW = 1;
/** Always show at least this many of the latest messages. */
const MIN_RECENT = 3;
/** Folding fewer messages than this isn't worth a click. */
const MIN_FOLD = 2;

/**
 * Splits trailing punctuation off a URL found in text, so "(https://x.test/a)." links
 * to https://x.test/a. Brackets the URL itself opened stay (Wikipedia-style links).
 */
export function trimUrl(url: string): [string, string] {
  const count = (c: string) => url.split(c).length - 1;
  // Closing brackets with no opening one in what's left of the URL.
  let round = count(')') - count('(');
  let square = count(']') - count('[');
  let end = url.length;
  while (end > 0) {
    const c = url[end - 1];
    if (c === ')' && round > 0) round--;
    else if (c === ']' && square > 0) square--;
    else if (!'.,;:!?\'"'.includes(c)) break;
    end--;
  }
  return [url.slice(0, end), url.slice(end)];
}

export const isAttribution = (l: string) => /^On .+wrote:\s*$/.test(l.trim()) || /^-{2,} ?(Original|Forwarded) [Mm]essage/.test(l.trim());

/** The message "Mark as unread" marks in each conversation: the latest one
 *  someone else sent, or the latest one if all are yours. Marking the whole
 *  conversation would make your own sent replies unread too. */
export function latestFromOthers(messages: Pick<MessageDetail, 'id' | 'from'>[], me: Set<string>): string | undefined {
  const theirs = messages.filter((m) => !m.from || !me.has(m.from.email.toLowerCase()));
  return (theirs.length ? theirs : messages).at(-1)?.id;
}

export interface FoldPlan {
  /** Index of the first unread message from someone else, or -1. */
  firstNew: number;
  /** Messages in [start, end) are folded behind "N earlier messages"; null when nothing is. */
  fold: { start: number; end: number } | null;
}

/** Keeps the first message, the latest few, and one message of context before the first new one. */
export function planFold(msgs: Pick<MessageDetail, 'flags' | 'from'>[], mine: (a: Address | null | undefined) => boolean): FoldPlan {
  const firstNew = msgs.findIndex((m) => !m.flags.seen && !mine(m.from));
  const focus = firstNew >= 0 ? firstNew : msgs.length - 1;
  const end = Math.max(1, Math.min(focus - CONTEXT_BEFORE_NEW, msgs.length - MIN_RECENT));
  return { firstNew, fold: end - 1 >= MIN_FOLD ? { start: 1, end } : null };
}

/** Newsletters, receipts and other laid-out mail keep their formatting instead of becoming a bubble. */
export function looksDesigned(html: string): boolean {
  return /<table\b/i.test(html) || (html.match(/<img\b/gi)?.length ?? 0) >= 2;
}

/**
 * Cuts quoted history out of (already sanitized) HTML: Gmail, Apple Mail, Outlook,
 * Thunderbird and Yahoo markers. `quoted` is the original, for "show quoted text".
 */
export function stripHtmlQuotes(html: string): { html: string; quoted: string | null } {
  return stripFrom(html, quoteMarker);
}

function stripFrom(html: string, marker: (doc: Document) => Element | null): { html: string; quoted: string | null } {
  const doc = parse(html);
  const cut = marker(doc);
  if (!cut) return { html, quoted: null };
  removeFrom(historyStart(cut), doc.body);
  if (!doc.body.textContent?.trim() && !doc.body.querySelector('img')) return { html, quoted: null };
  return { html: doc.body.innerHTML, quoted: html };
}

/** An explicit body so every parser (browsers, linkedom in tests) builds the same tree. */
function parse(html: string): Document {
  return new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${html}</body></html>`, 'text/html');
}

const MARKED = '.gmail_quote, #appendonsend, #divRplyFwdMsg, .moz-cite-prefix, .yahoo_quoted, div[id^="yahoo_quoted"], blockquote[type="cite"]';

/** The first thing a mail client marked as quoted history. */
function quoteMarker(doc: Document): Element | null {
  if (!doc.querySelector(MARKED)) return outlookHeader(doc);
  // A header pasted above the quote isn't where a reply ends: more was typed below it.
  let pasted: Element | null = null;
  let headers = 0;
  let labels: Element[] | null = null;
  for (const el of doc.body.querySelectorAll(`${MARKED}, div, p`)) {
    if (el.matches(MARKED)) return el;
    if (pasted?.contains(el) || !isOutlookHeader(el)) continue;
    if (++headers > MAX_HEADERS) return doc.querySelector(MARKED);
    if (isClientHeader(el, (labels ??= styledLabels(doc)))) return el;
    // The header may still be one of the elements in it, if it holds more than that.
    if (!el.querySelector(MARKED)) pasted = el;
  }
  return null;
}

/** More headers above a quote, or elements around one, than real mail has. Checking each takes a while. */
const MAX_HEADERS = 20;
/** Longer than any real one, so hostile mail can't make reading it slow. */
const MAX_STYLE = 2000;
const NO_SHADE = /^(|transparent|white|initial|inherit|unset|#fff(fff)?|rgba?\(255,255,255(,[\d.]+)?\)|rgba\(.*,0\))$/;
const NO_WIDTH = /(^|\s)0(px|pt|in|em)?(\s|$)/;

/** An element's bold, border line or shading, from its own style. */
function look(el: Element): { bold: boolean; lined: boolean } {
  const own = { bold: /^(B|STRONG)$/.test(el.tagName), lined: false };
  let line = false;
  let flat = false;
  for (const rule of (el.getAttribute('style') ?? '').slice(0, MAX_STYLE).toLowerCase().split(';')) {
    const colon = rule.indexOf(':');
    const name = rule.slice(0, colon).trim();
    const value = rule.slice(colon + 1).trim();
    if (/^font(-weight)?$/.test(name)) own.bold ||= /\b(bold|bolder|[6-9]00)\b/.test(value);
    else if (/^border(-(top|right|bottom|left))?(-style)?$/.test(name)) {
      line ||= /\b(solid|double|dashed|dotted|groove|ridge|inset|outset)\b/.test(value) && !NO_WIDTH.test(value.replace(/\([^()]*\)/g, ''));
      if (!name.endsWith('style')) flat = false;
    }
    else if (name === 'border-width') flat = value.split(/\s+/).every((w) => NO_WIDTH.test(w));
    else if (/^background(-color)?$/.test(name)) own.lined ||= !NO_SHADE.test(value.replace(/!important|\b(none|repeat|scroll)\b|\b0%/g, '').replace(/\s/g, ''));
  }
  own.lined ||= line && !flat;
  return own;
}

/** Bold, bordered or shaded elements that start a header, not what's under one, such as a quote. */
function styledLabels(doc: Document): Element[] {
  return [...doc.body.querySelectorAll('b, strong, [style]')].filter((e) => {
    const { bold, lined } = look(e);
    return (bold || lined) && /^\s*From\s*(:|$)/.test(e.textContent ?? '');
  });
}

/** Whether a mail client wrote a header, not someone who pasted its text: its labels are bold,
 *  it has a border or shading, or there's a line or "Original Message" above it. */
function isClientHeader(el: Element, labels: Element[]): boolean {
  const styled = labels.some((l) => el.contains(l));
  const first = [...el.childNodes].find((n) => isRule(n) || !isBlank(n));
  if (styled || (first && isRule(first))) return true;
  let node = el;
  for (let up = 0; up < 5; up++) {
    let before = node.previousSibling;
    while (before && isBlank(before) && !isRule(before)) before = before.previousSibling;
    if (before) return isRule(before) || /(-{2,} ?Original Message ?-{2,}|_{10,})$/i.test((before.textContent ?? '').trimEnd().slice(-100));
    // It starts the element it's in, whose line or shading is then its own.
    const parent = node.parentElement;
    if (!parent || parent.tagName === 'BODY') return false;
    if (look(parent).lined) return true;
    node = parent;
  }
  return false;
}

const isRule = (n: Node) => n.nodeType === 1 && ((n as Element).tagName === 'HR' || (isBlank(n) && !!(n as Element).querySelector('hr')));

/** Whichever comes first in the document. One inside the other comes after it. */
function firstOf(a: Element | null, b: Element | null): Element | null {
  if (!a || !b) return a ?? b;
  const FOLLOWING = 4;
  return a.compareDocumentPosition(b) & FOLLOWING ? a : b;
}

/** The first line of what a forward passes on, where nothing else marks it: Satchel's
 *  own forwards. Not in a reply, whose history may hold a forward. */
function forwardLine(doc: Document, subject: string): Element | null {
  const el = REPLY_SUBJECT.test(subject) ? null : findForwardLine(doc);
  return el && !QUOTE_LINE.test(textBefore(el, doc.body)) ? el : null;
}

function findForwardLine(doc: Document): Element | null {
  return [...doc.body.querySelectorAll('div, p, span')].find((el) => el.firstChild?.nodeType === 3 && FORWARD_LINE.test(el.firstChild.nodeValue ?? '')) ?? null;
}

/** The text before `el` in document order, in lines. */
function textBefore(el: Element, root: Element): string {
  const out: string[] = [];
  for (let node: Element | null = el; node && node !== root; node = node.parentElement) {
    for (let n = node.previousSibling; n; n = n.previousSibling) {
      if (n.nodeType === 3) out.push(n.nodeValue ?? '');
      else if (n.nodeType === 1 && (n as Element).tagName !== 'STYLE') out.push((n as Element).innerHTML.replace(/<(br|\/div|\/p)\b[^>]*>/gi, '\n').replace(/<[^>]*>/g, ''));
    }
  }
  return out.reverse().join('\n');
}

/** Where a message's history starts: what a mail client marked, or a forward's first line if that's sooner. */
function historyMarker(doc: Document, subject: string): Element | null {
  return firstOf(quoteMarker(doc), forwardLine(doc, subject));
}

/** Apple Mail puts "On …, X wrote:" in the element just before the blockquote, and iOS Mail
 *  "Begin forwarded message:" at the end of the note, from where it's moved out. */
function historyStart(cut: Element): Element {
  const before = cut.previousElementSibling;
  if (!before) return cut;
  let above = before;
  while (isBlank(above) && above.previousElementSibling) above = above.previousElementSibling;
  const line = cut.tagName === 'BLOCKQUOTE' && [...above.childNodes].find((n) => n.nodeType === 3 && /^\s*Begin forwarded message:\s*$/i.test(n.nodeValue ?? ''));
  if (line) {
    const box = above.ownerDocument.createElement('div');
    while (line.nextSibling) box.prepend(above.lastChild!);
    box.prepend(line);
    above.after(box);
    return box;
  }
  return before.tagName === 'HR' || isAttributionBlock(before) ? before : cut;
}

/** Whether all of `el` is an "On …, X wrote:" line, not an answer above one ("On my way!<br>On …, X wrote:"). */
function isAttributionBlock(el: Element): boolean {
  const t = el.textContent ?? '';
  if (t.length >= 400 || !isAttribution(t)) return false;
  const lines = el.innerHTML.split(/<(?:br|\/div|\/p)\b[^>]*>/i).map((l) => l.replace(/<[^>]*>/g, '').trim()).filter(Boolean);
  return !lines.slice(1).some((l) => /^(On .|-{2,})/.test(l));
}

export interface MessagePart {
  html: string;
  /** Quoted history, to fold away; it keeps the look it came with. */
  quoted: boolean;
  /** Quoted, but meant to be seen: a forwarded message, or one with answers in it. */
  open?: boolean;
  /** What a forward passes on. */
  forward?: boolean;
  /** The text above points to answers in it, which may be told apart only by colour. */
  answers?: boolean;
}

const FORWARD_LINE = /^\s*-{2,} ?Forwarded message ?-{2,}\s*$/i;
const FORWARD = /^\s*(-{2,} ?Forwarded message|Begin forwarded message:)/i;
/** A reply's subject, in the languages Outlook and others write it. */
const REPLY_SUBJECT = /^\s*(re|aw|sv|antw|odp|rif|res|vs)\s*(\[\d+\])?\s*:/i;
/** "On …, X wrote:" at the end of a line, though it may start on the one before. */
const QUOTE_LINE = /\bOn .{1,300}?wrote:[ \t\u00a0]*$/ms;
/** Outlook marks replies and forwards alike, so only the subject tells ("WG", "TR", "RV" and "ENC" are its other languages). */
const FORWARD_SUBJECT = /^\s*(fwd?|wg|tr|rv|enc)\s*:/i;
/** "See my answers below", "in red": Outlook doesn't mark where those are. */
const POINTS_DOWN = /\b(below|in-?line|in (red|blue|green|purple|pink|orange|bold|colou?r))\b/i;
const pointsDown = (html: string) => POINTS_DOWN.test(html.replace(/<style\b[\s\S]*?<\/style>/gi, '').replace(/<[^>]*>/g, ' '));

/** A quoted passage this short, between two answers, is shown: it's the question. */
const SHORT_QUOTE = 300;
/** More pieces than a real exchange has; such a message is shown whole. */
const MAX_PARTS = 50;
/** Deeper than real mail nests its quotes. */
const MAX_QUOTE_DEPTH = 100;

/** A message's (already sanitized) HTML as what its writer wrote and what they
 *  quoted, in order. Answers below or between the quotes stay in view. */
export function messageParts(html: string, subject = ''): MessagePart[] {
  const doc = parse(html);
  const cut = historyMarker(doc, subject);
  if (!cut) return [{ html, quoted: false }];
  if (answersPastQuote(cut, doc.body)) return interleaved(doc) ?? [{ html, quoted: false }];
  const own = stripFrom(html, (d) => historyMarker(d, subject));
  if (own.quoted === null) return [{ html, quoted: false }];
  // Its styles may sit above the history, so they're kept with it.
  const styles = takeStyles(doc);
  removeBefore(historyStart(cut), doc.body);
  const history = doc.body.textContent ?? '';
  const forward = FORWARD.test(history) || (FORWARD_SUBJECT.test(subject) && !isQuoteLine(history));
  const answers = !forward && pointsDown(own.html);
  return [{ html: own.html, quoted: false }, { html: styles + doc.body.innerHTML, quoted: true, open: forward || answers, forward, answers }];
}

/** Whether quoted history needs the look it came with, or can be drawn like the bubble it's in. */
export function looksAsSent(part: MessagePart): boolean {
  return !!part.answers || looksDesigned(part.html);
}

export interface Forward {
  note: string;
  original: string;
}

/** A forward's note and what it passes on, from (already sanitized) HTML, or null without a note above it. */
export function splitForward(html: string, subject = ''): Forward | null {
  if (!FORWARD_SUBJECT.test(subject) && !/Forwarded message|Begin forwarded message:/i.test(html)) return null;
  const [note, original, ...rest] = messageParts(html, subject);
  // A note with a forward's first line in it was cut too late, inside what was forwarded.
  return !note.quoted && original?.forward && !rest.length && !findForwardLine(parse(note.html)) ? { note: note.html, original: original.html } : null;
}

export interface Reply extends Forward {
  /** The note points to answers in the original. */
  open: boolean;
}

/** A reply's own text and the original below it, or null if there's only one, or answers between or below the quotes. */
export function splitReply(html: string, subject = ''): Reply | null {
  const [note, original, ...rest] = messageParts(html, subject);
  if (note.quoted || !original?.quoted || original.forward || rest.length || findForwardLine(parse(note.html))) return null;
  return { note: note.html, original: original.html, open: !!original.answers };
}

/** Lines a wrapped attribution may take. */
const MAX_ATTRIBUTION = 3;
/** Longer than any real one, so hostile mail can't make the checks below slow. */
const MAX_ATTRIBUTION_LENGTH = 1000;
/** The end of an attribution whose name is on the line above: "<bob@x.test> wrote:". */
const REST = /^\s*(<?[^\s<>]+@[^\s<>]+>?\s+)?wrote:\s*$/;
const YEAR = /\b(19|20)\d\d\b|\d[/.-]\d{1,2}[/.-]\d\d/;
const TIME = /\d[:.]\d\d|\d ?[ap]\.?m\b/i;
/** What a date, a time and a name are made of. Any other lowercase word may be a sentence's. */
const NAME_OR_DATE = /^(\p{Lu}[\p{L}\p{M}'’-]*(\.\p{Lu}\p{L}*)*|\p{Lu}\.|\d[\d:./-]*(st|nd|rd|th)?|at|[ap]\.?m\.?|[AP]\.M\.|van|von|der|de|del|della|di|da|du|la|bin|al)$/u;
const isNameOrDate = (line: string) => line.replace(/\([^()]*\)/g, ' ').split(/[\s,]+/).filter(Boolean).every((w) => NAME_OR_DATE.test(w) && !/\d\.$/.test(w));

/** Where the attribution just above a plain-text quote starts, or `end` without one. Only what's
 *  clearly a mail client's is taken: a stray "On …, X wrote:" in the bubble beats hiding what was typed. */
function attributionStart(lines: string[], end: number): number {
  const last = lines[end - 1] ?? '';
  if (last.length > MAX_ATTRIBUTION_LENGTH || !/\bwrote:\s*$/.test(last)) return isAttribution(last) ? end - 1 : end;
  if (isAttribution(last)) return end - 1;
  const name = last.replace(/\bwrote:\s*$/, '').replace(/^\s*In article </, '<').replace(/<[^\s<>]*>/g, ' ');
  const clear = REST.test(last) || (YEAR.test(name) && TIME.test(name)) || (!/\d/.test(name) && isNameOrDate(name));
  for (let n = 2; n <= MAX_ATTRIBUTION && n <= end && lines[end - n].trim(); n++) {
    const above = lines.slice(end - n, end - 1);
    const text = above.join(' ');
    if (text.length > MAX_ATTRIBUTION_LENGTH) break;
    if (!/^\s*On\s/.test(text)) continue;
    // The line right above "<bob@x.test> wrote:" has the name. Anywhere else it takes a full date
    // and time with nothing but a name after them.
    const dated = YEAR.test(above[0]) && TIME.test(above[0]) && above.every(isNameOrDate);
    if (REST.test(last) ? (n === 2 && YEAR.test(text) && (!/[.!?]\s*$/.test(text) || isNameOrDate(text.replace(/(\D)\.\s*$/, '$1')))) || dated : n === 2 && dated && clear) return end - n;
    break;
  }
  return clear ? end - 1 : end;
}

/** The same for plain text. The original loses its ">". */
export function splitTextReply(text: string): Reply | null {
  const lines = text.replace(/\r\n?/g, '\n').trimEnd().split('\n');
  const quote = lines.findIndex((l) => l.startsWith('>'));
  if (quote < 0 || lines.slice(quote).some((l) => l.trim() && !l.startsWith('>'))) return null;
  // The attribution above it, which may take a few lines.
  let end = quote;
  while (end > 0 && !lines[end - 1].trim()) end--;
  const from = attributionStart(lines, end);
  const start = from < end ? from : quote;
  const note = lines.slice(0, start).join('\n').trim();
  if (!note) return null;
  const quoted = lines.slice(quote).map((l) => l.replace(/^> ?/, '')).join('\n').trim();
  return { note, original: start < quote ? `${lines.slice(start, end).join('\n')}\n\n${quoted}` : quoted, open: false };
}

/** `splitForward` for plain text. */
export function splitTextForward(text: string, subject = ''): Forward | null {
  if (REPLY_SUBJECT.test(subject)) return null;
  const lines = text.replace(/\r\n?/g, '\n').split('\n');
  const starts = (l: string) => FORWARD_LINE.test(l) || /^\s*Begin forwarded message:\s*$/i.test(l);
  // A quote, or Outlook's header or the rule above it, first: a reply with a forward in its history.
  const at = lines.findIndex((l) => starts(l) || isAttribution(l) || l.startsWith('>') || /^(_{10,}\s*$|From: )/.test(l));
  if (at < 0 || !starts(lines[at]) || QUOTE_LINE.test(lines.slice(0, at).join('\n'))) return null;
  const note = lines.slice(0, at).join('\n').trim();
  return note ? { note, original: lines.slice(at).join('\n').trim() } : null;
}

/** History that opens with "On …, X wrote:" is a reply's, whatever the subject. */
const isQuoteLine = (text: string) => /^\s*On .{1,300}?wrote:/s.test(text);

const YAHOO = '.yahoo_quoted, div[id^="yahoo_quoted"]';
const QUOTES = `blockquote[type="cite"], blockquote.gmail_quote, .gmail_attr, .moz-cite-prefix, ${YAHOO}`;

function isQuote(el: Element): boolean {
  return el.matches(QUOTES) || isAttributionBlock(el);
}

const isBlank = (n: Node) => !n.textContent?.trim() && !(n.nodeType === 1 && ((n as Element).tagName === 'IMG' || (n as Element).querySelector('img')));

/** Whether the writer went on after the first quoted block. Only for clients
 *  that put the quote in a block of its own: elsewhere (Outlook) nothing says
 *  where the history ends. */
function answersPastQuote(cut: Element, root: Element): boolean {
  const next = cut.nextElementSibling;
  const quote = cut.tagName === 'BLOCKQUOTE' || cut.matches(YAHOO) ? cut : [...cut.children].find((c) => c.tagName === 'BLOCKQUOTE') ?? (next?.tagName === 'BLOCKQUOTE' ? next : null);
  if (!quote) return false;
  for (let node: Element | null = quote; node && node !== root; node = node.parentElement) {
    for (let n = node.nextSibling; n; n = n.nextSibling) {
      if (n.nodeType === 3 ? !isBlank(n) : n.nodeType === 1 && hasOwn(n as Element)) return true;
    }
  }
  return false;
}

/** Whether there's anything in `el` outside its quotes. */
function hasOwn(el: Element, depth = 0): boolean {
  if (el.tagName === 'STYLE' || isBlank(el) || isQuote(el)) return false;
  if (depth > MAX_QUOTE_DEPTH || !el.querySelector(QUOTES)) return true;
  return [...el.childNodes].some((n) => (n.nodeType === 1 ? hasOwn(n as Element, depth + 1) : n.nodeType === 3 && !isBlank(n)));
}

/** What was written and what was quoted, in turn, or null when it's in too many pieces to be an exchange. */
function interleaved(doc: Document): MessagePart[] | null {
  const styles = takeStyles(doc);
  // Each piece keeps copies of the elements it was in (`within`), for their formatting.
  const parts: { box: Element; quoted: boolean; attributed: boolean; within: { from: Element; copy: Element }[] }[] = [];
  const add = (n: Node, quoted: boolean, wrappers: Element[]) => {
    let last = parts[parts.length - 1];
    // Blank lines around a quote belong to it.
    if (!last || (last.quoted !== quoted && !(last.quoted && isBlank(n)))) parts.push((last = { box: doc.createElement('div'), quoted, attributed: false, within: [] }));
    if (quoted && n.nodeType === 1 && (n as Element).tagName !== 'BLOCKQUOTE') last.attributed = true;
    let same = 0;
    while (same < wrappers.length && last.within[same]?.from === wrappers[same]) same++;
    last.within.length = same;
    for (const from of wrappers.slice(same)) {
      const copy = from.cloneNode(false) as Element;
      (last.within[last.within.length - 1]?.copy ?? last.box).appendChild(copy);
      last.within.push({ from, copy });
    }
    (last.within[last.within.length - 1]?.copy ?? last.box).appendChild(n);
  };
  // A copied list would start counting again in every piece.
  const inList = (el: Element) => /^(OL|UL|LI)$/.test(el.tagName);
  const walk = (el: Element, wrappers: Element[], depth = 0) => {
    for (const n of [...el.childNodes]) {
      if (parts.length > MAX_PARTS) return;
      if (n.nodeType !== 1) add(n, false, wrappers);
      else if (isQuote(n as Element)) add(n, true, wrappers);
      else if (depth < MAX_QUOTE_DEPTH && (n as Element).querySelector(QUOTES)) walk(n as Element, inList(n as Element) ? wrappers : [...wrappers, n as Element], depth + 1);
      else add(n, false, wrappers);
    }
  };
  walk(doc.body, []);
  if (parts.length > MAX_PARTS) return null;
  const answers = parts.some((p) => !p.quoted && pointsDown(p.box.innerHTML));
  return parts
    .filter((p) => !isBlank(p.box))
    .map((p, i, all) => {
      const text = (p.box.textContent ?? '').trim();
      const fold = p.quoted && (p.attributed || i === all.length - 1 || text.length > SHORT_QUOTE);
      return { html: (fold ? styles : '') + p.box.innerHTML, quoted: fold, open: fold && FORWARD.test(text), answers: fold && answers };
    });
}

/** Takes the message's stylesheets out of it, as HTML. */
function takeStyles(doc: Document): string {
  return [...doc.querySelectorAll('style')].map((s) => {
    s.remove();
    return s.outerHTML;
  }).join('');
}

function outlookHeader(doc: Document): Element | null {
  return [...doc.body.querySelectorAll('div, p')].find(isOutlookHeader) ?? null;
}

/** Outlook's plain "From: … Sent: … To: … Subject:" header block. */
function isOutlookHeader(el: Element): boolean {
  const t = (el.textContent ?? '').trim();
  // No \b: lines are split by <br>, so textContent runs them together ("BobSubject:").
  return t.length < 600 && /^From:/.test(t) && /(Sent|Date):/.test(t) && /Subject:/.test(t);
}

/** Removes everything before `el` in document order. */
function removeBefore(el: Element, root: Element) {
  for (let node: Element | null = el; node && node !== root; node = node.parentElement) {
    while (node.previousSibling) node.previousSibling.remove();
  }
}

/** Removes `el` and everything after it in document order. */
function removeFrom(el: Element, root: Element) {
  let node: Element | null = el;
  while (node && node !== root) {
    while (node.nextSibling) node.nextSibling.remove();
    const parent: Element | null = node.parentElement;
    if (node === el) node.remove();
    node = parent;
  }
}

/** Splits a reply body into what the writer typed and the quoted history below it. */
export function splitQuote(text: string): [string, string] {
  const lines = text.split('\n');
  const i = lines.findIndex((l) => isAttribution(l) || l.startsWith('>'));
  if (i < 0) return [text.trim(), ''];
  return [lines.slice(0, i).join('\n').trim(), lines.slice(i).join('\n')];
}

/** Which kind of message link we follow: web pages and email addresses, nothing else. */
export function linkScheme(url: string): 'web' | 'mail' | null {
  if (/^https?:/i.test(url)) return 'web';
  if (/^mailto:/i.test(url)) return 'mail';
  return null;
}

/** Our own page that shows a message link and asks before opening it (web mode). */
export function followHref(origin: string, url: string, cautious: boolean): string {
  return `${origin}/#follow=${encodeURIComponent(url)}${cautious ? '&cautious=1' : ''}`;
}

/** The link a `followHref` address carries, or null if `href` isn't one for `origin`. */
export function followTarget(href: string, origin: string): { url: string; cautious: boolean } | null {
  let u: URL;
  try {
    u = new URL(href);
  } catch {
    return null;
  }
  if (u.origin !== origin || u.pathname !== '/') return null;
  const hash = new URLSearchParams(u.hash.slice(1));
  const url = hash.get('follow');
  return url ? { url, cautious: hash.get('cautious') === '1' } : null;
}

/**
 * Web mode: points every link in (already sanitized) HTML at our own `#follow=` page,
 * so a click that no listener catches (Safari runs none in the sandboxed frame) still
 * lands on a page that shows where the link goes and asks. Anchors within the message
 * and `cid:` parts stay as they are.
 */
export function routeLinks(html: string, origin: string, cautious: boolean): string {
  const doc = new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${html}</body></html>`, 'text/html');
  let changed = false;
  for (const a of doc.body.querySelectorAll('a[href], area[href]')) {
    const href = (a.getAttribute('href') ?? '').trim();
    if (!href || href.startsWith('#') || /^cid:/i.test(href)) continue;
    a.setAttribute('href', followHref(origin, href, cautious));
    a.setAttribute('target', '_blank');
    a.setAttribute('rel', 'noopener noreferrer');
    changed = true;
  }
  return changed ? doc.body.innerHTML : html;
}

/** The deceptive link a click on `url` followed, if any. Clicks report a
 *  browser-normalized address, so both sides are normalized to compare. */
export function findDeceptiveLink(url: string, links: DeceptiveLink[]): DeceptiveLink | undefined {
  const norm = (u: string) => {
    try {
      return new URL(u.trim()).href;
    } catch {
      return u.trim();
    }
  };
  const clicked = norm(url);
  return links.find((l) => norm(l.url) === clicked);
}

/**
 * A conversation as Markdown, for pasting into an AI chat. Each body is fenced
 * so the sender's text can't pass itself off as another message. With
 * `trimQuotes`, a reply loses the quoted history the earlier messages already show.
 */
export function threadMarkdown(subject: string, msgs: MessageDetail[], trimQuotes = msgs.length > 1): string {
  const addrs = (list: Address[]) => list.map((a) => (a.name?.trim() ? `${a.name.trim()} <${a.email}>` : a.email)).join(', ');
  const out = [`# ${subject.trim() || '(no subject)'}`, ''];
  for (const m of msgs) {
    out.push(`## ${m.from ? addrs([m.from]) : '(unknown sender)'}`, '');
    out.push(`- date: ${new Date(m.date).toString()}`);
    if (m.to.length) out.push(`- to: ${addrs(m.to)}`);
    if (m.cc.length) out.push(`- cc: ${addrs(m.cc)}`);
    if (m.subject.trim() && m.subject !== subject) out.push(`- subject: ${m.subject.trim()}`);
    const atts = m.attachments.filter((a) => !a.inline).map((a) => a.filename);
    if (atts.length) out.push(`- attachments: ${atts.join(', ')}`);
    if (m.invite) out.push(`- calendar invitation: ${m.invite.title}`);
    if (m.flags.draft) out.push('- draft, not sent');
    if (m.body_pending) out.push('- body not downloaded yet; this is only a preview');
    let body = (m.body_pending ? m.snippet : m.text_body).trim();
    if (trimQuotes) body = splitQuote(body)[0] || body;
    out.push('', fenced(body), '');
  }
  return out.join('\n');
}

/** `s` in a code fence longer than any run of backticks inside it. */
function fenced(s: string): string {
  const longest = Math.max(0, ...(s.match(/`+/g) ?? []).map((r) => r.length));
  const fence = '`'.repeat(Math.max(3, longest + 1));
  return `${fence}text\n${s}\n${fence}`;
}
