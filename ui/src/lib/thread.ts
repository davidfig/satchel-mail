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
  const doc = parse(html);
  const cut = quoteMarker(doc);
  if (!cut) return { html, quoted: null };
  removeFrom(historyStart(cut), doc.body);
  if (!doc.body.textContent?.trim() && !doc.body.querySelector('img')) return { html, quoted: null };
  return { html: doc.body.innerHTML, quoted: html };
}

/** An explicit body so every parser (browsers, linkedom in tests) builds the same tree. */
function parse(html: string): Document {
  return new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${html}</body></html>`, 'text/html');
}

/** The first thing a mail client marked as quoted history. */
function quoteMarker(doc: Document): Element | null {
  return doc.querySelector('.gmail_quote, #appendonsend, #divRplyFwdMsg, .moz-cite-prefix, .yahoo_quoted, div[id^="yahoo_quoted"], blockquote[type="cite"]') ??
    outlookHeader(doc);
}

/** Apple Mail puts "On …, X wrote:" in the element just before the blockquote. */
function historyStart(cut: Element): Element {
  const before = cut.previousElementSibling;
  return before && (before.tagName === 'HR' || isAttributionBlock(before)) ? before : cut;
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
}

const FORWARD = /^\s*(-{2,} ?Forwarded message|Begin forwarded message:)/i;
/** Outlook marks replies and forwards alike, so only the subject tells ("WG", "TR", "RV" and "ENC" are its other languages). */
const FORWARD_SUBJECT = /^\s*(fwd?|wg|tr|rv|enc)\s*:/i;
/** "See my answers below", "in red": Outlook doesn't mark where those are. */
const POINTS_DOWN = /\b(below|in-?line|in (red|blue|green|bold))\b/i;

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
  const cut = quoteMarker(doc);
  if (!cut) return [{ html, quoted: false }];
  if (answersPastQuote(cut, doc.body)) return interleaved(doc) ?? [{ html, quoted: false }];
  const own = stripHtmlQuotes(html);
  if (own.quoted === null) return [{ html, quoted: false }];
  // Its styles may sit above the history, so they're kept with it.
  const styles = takeStyles(doc);
  removeBefore(historyStart(cut), doc.body);
  const history = doc.body.textContent ?? '';
  const open = FORWARD.test(history) || (FORWARD_SUBJECT.test(subject) && !isQuoteLine(history)) || POINTS_DOWN.test(own.html.replace(/<style\b[\s\S]*?<\/style>/gi, '').replace(/<[^>]*>/g, ' '));
  return [{ html: own.html, quoted: false }, { html: styles + doc.body.innerHTML, quoted: true, open }];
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
  return parts
    .filter((p) => !isBlank(p.box))
    .map((p, i, all) => {
      const text = (p.box.textContent ?? '').trim();
      const fold = p.quoted && (p.attributed || i === all.length - 1 || text.length > SHORT_QUOTE);
      return { html: (fold ? styles : '') + p.box.innerHTML, quoted: fold, open: fold && FORWARD.test(text) };
    });
}

/** Takes the message's stylesheets out of it, as HTML. */
function takeStyles(doc: Document): string {
  return [...doc.querySelectorAll('style')].map((s) => {
    s.remove();
    return s.outerHTML;
  }).join('');
}

/** Outlook's plain "From: … Sent: … To: … Subject:" header block. */
function outlookHeader(doc: Document): Element | null {
  for (const el of doc.body.querySelectorAll('div, p')) {
    const t = (el.textContent ?? '').trim();
    // No \b: lines are split by <br>, so textContent runs them together ("BobSubject:").
    if (t.length < 600 && /^From:/.test(t) && /(Sent|Date):/.test(t) && /Subject:/.test(t)) return el;
  }
  return null;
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
