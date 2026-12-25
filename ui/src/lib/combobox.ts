// A text input with suggestions under it: typing asks `source` for matches,
// arrows move, Enter or a click picks one. The list is a fixed-position
// `.menu` on <body>, so a scrolling dialog doesn't clip it. `source` may be
// async (a lookup); answers to older queries are dropped. With `freeText`,
// nothing is highlighted until an arrow key, so Enter keeps what was typed;
// as a function, it says so for the text at hand. `delay` waits for a pause in
// typing before asking. With `tab`, Tab picks like Enter does; pressed before
// the answer is in, it asks right away and picks from that. `applies` says
// whether there's something at the caret to suggest for; when there isn't,
// the list closes and nothing can be picked.
// `twoLine` puts each detail under its label (long addresses); `footer`
// adds a muted line under the list (a source's credit).

import { h, icon as iconEl, listen, patch } from './dom';

export interface Suggestion {
  label: string;
  /** Muted text after (or under) the label. */
  detail?: string;
  /** An icon name from dom.ts, before the label. */
  icon?: string;
  value: string;
}

export interface ComboOptions {
  freeText?: boolean | ((query: string) => boolean);
  delay?: number;
  tab?: boolean;
  applies?: () => boolean;
  twoLine?: boolean;
  footer?: (items: Suggestion[]) => string | null;
}

/** The key is an input method's (choosing a character), not ours. WebKit
 *  sends the one that ends composing with only the key code to tell. */
export const imeKey = (e: KeyboardEvent) => e.isComposing || e.keyCode === 229;

/** Moves on to the next text field, like Tab on a Mac. */
function focusNext(from: HTMLElement) {
  const fields = [...document.querySelectorAll<HTMLElement>('input, textarea, [contenteditable="true"]')];
  fields.slice(fields.indexOf(from) + 1).find((f) => f.getClientRects().length && !f.matches(':disabled') && !f.closest('[inert]'))?.focus();
}

export function combobox(input: HTMLInputElement, source: (query: string) => Suggestion[] | Promise<Suggestion[]>, onPick: (s: Suggestion) => void, opts: ComboOptions = {}) {
  const list = h(`div.menu.suggest${opts.twoLine ? '.two-line' : ''}`, { role: 'listbox', on: { mousedown: (e: MouseEvent) => e.preventDefault() } });
  list.id = `combo-${Math.random().toString(36).slice(2)}`;
  input.setAttribute('role', 'combobox');
  input.setAttribute('aria-controls', list.id);
  input.setAttribute('aria-expanded', 'false');
  input.autocomplete = 'off';
  let items: Suggestion[] = [];
  const first = () => ((typeof opts.freeText === 'function' ? opts.freeText(input.value) : opts.freeText) ? -1 : 0);
  let active = first();
  let asked = 0;
  /** Typed since the last answer, so the list (if any) is for older text. */
  let pending = false;
  /** An arrow key chose the highlighted item. */
  let moved = false;
  /** Tab or Enter is waiting for an answer. */
  let waiting = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** Drops the question on its way, if any. */
  const cancel = () => {
    asked++;
    pending = false;
    clearTimeout(timer);
  };

  const place = () => {
    const r = input.getBoundingClientRect();
    const w = Math.max(r.width, 240);
    list.style.width = `${w}px`;
    list.style.left = `${Math.max(8, Math.min(r.left, innerWidth - w - 8))}px`;
    const below = innerHeight - r.bottom;
    list.style.top = below < Math.min(list.offsetHeight, 240) + 8 && r.top > below ? `${r.top - list.offsetHeight - 4}px` : `${r.bottom + 4}px`;
  };
  const close = () => {
    list.remove();
    input.setAttribute('aria-expanded', 'false');
    input.removeAttribute('aria-activedescendant');
    removeEventListener('scroll', place, true);
  };
  /** Closes it for good: an answer on its way doesn't open it again. */
  const dismiss = () => {
    cancel();
    close();
  };
  const applies = () => !opts.applies || opts.applies();
  const draw = () => {
    if (!items.length || document.activeElement !== input) return close();
    const footer = opts.footer?.(items);
    patch(list,
      items.map((s, i) =>
        h(`div.menu-item${i === active ? '.active' : ''}`, { id: `${list.id}-${i}`, role: 'option', 'aria-selected': String(i === active), on: { click: () => pick(i) } },
          s.icon && iconEl(s.icon, 16),
          h('span.suggest-text', h('span', s.label), s.detail && h('span.muted', s.detail)))),
      footer && h('div.suggest-footer', { role: 'presentation' }, footer));
    if (!list.isConnected) {
      document.body.append(list);
      input.setAttribute('aria-expanded', 'true');
      addEventListener('scroll', place, true);
    }
    place();
    if (active >= 0) input.setAttribute('aria-activedescendant', `${list.id}-${active}`);
    else input.removeAttribute('aria-activedescendant');
    list.children[active]?.scrollIntoView({ block: 'nearest' });
  };
  const pick = (i: number) => {
    const s = items[i];
    dismiss();
    if (s && applies()) onPick(s);
  };
  const ask = async () => {
    if (!applies()) return dismiss();
    cancel();
    pending = true;
    const n = asked;
    const found = await source(input.value);
    if (n !== asked) return;
    if (!applies()) return dismiss();
    pending = false;
    // What an arrow key chose stays chosen. If it's gone, nothing takes its place.
    const chosen = moved && items[active];
    items = found;
    active = chosen ? found.findIndex((s) => s.value === chosen.value && s.label === chosen.label) : first();
    draw();
  };
  /** Tab or Enter before the answer came: pick from it. Tab moves on if there's none. */
  const pickNext = async (tab: boolean) => {
    const answer = ask();
    const n = asked;
    await answer;
    if (n !== asked || document.activeElement !== input) return;
    if (items.length) pick(active);
    else if (tab) focusNext(input);
  };

  const typed = () => {
    moved = false;
    if (!opts.delay) return void ask();
    if (!applies()) return dismiss();
    cancel();
    pending = true;
    // Until the answer comes, the list is for older text.
    active = first();
    if (list.isConnected) draw();
    timer = setTimeout(() => void ask(), opts.delay);
  };
  listen(input, 'input', typed);
  // Composed text has settled; the input events until now were for parts of it.
  if (opts.delay) listen(input, 'compositionend', typed);
  listen(input, 'focus', () => {
    moved = false;
    cancel();
    // WebKit puts the caret back only after this event.
    timer = setTimeout(() => void ask());
  });
  listen(input, 'blur', dismiss);
  listen(input, 'keydown', (ev) => {
    const e = ev as KeyboardEvent;
    // Someone else's already, like a dialog's Cmd+Enter.
    if (e.defaultPrevented || imeKey(e)) return;
    if (!applies()) return dismiss();
    const tab = !!opts.tab && e.key === 'Tab' && !e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey;
    if (tab || e.key === 'Enter') {
      // A second one while the first waits is let through.
      if (waiting) return;
      if (pending && !moved) {
        if (first() < 0) return;
        e.preventDefault();
        waiting = true;
        void pickNext(tab).finally(() => (waiting = false));
      } else if (list.isConnected && active >= 0) {
        e.preventDefault();
        pick(active);
      }
      return;
    }
    if (!list.isConnected) return;
    if (e.key === 'ArrowDown') active = (active + 1) % items.length;
    else if (e.key === 'ArrowUp') active = (active <= 0 ? items.length : active) - 1;
    else if (e.key === 'Escape') {
      // Closes the list and nothing else.
      e.preventDefault();
      e.stopPropagation();
      return dismiss();
    } else return;
    e.preventDefault();
    moved = true;
    draw();
  });
  return { close: dismiss };
}
