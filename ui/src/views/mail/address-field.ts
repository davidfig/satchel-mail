// An address line of the composer (To, Cc, Bcc), with suggestions as you type.
// Commas go in when another address follows, not after the last one. A pick
// replaces only what was just typed; when that isn't clear, nothing's offered.

import { api } from '../../api';
import { combobox } from '../../lib/combobox';
import { h, listen } from '../../lib/dom';
import { addressAt, formatAddress } from '../../lib/format';

/** Ends in "Name <address>", which nothing can add to. */
const NAMED = /<[^<>\s]+@[^<>\s]+>$/;
/** An address on its own, with a whole domain. */
const COMPLETE = /^[^\s@<>"]+@[^\s@<>"]+\.[^\s@<>".]{2,}$/;

export function addrField(label: string, value: string, onInput: (v: string) => void) {
  const input = h('input', { type: 'text', value, autocomplete: 'off', spellcheck: 'false', autocorrect: 'off', 'aria-label': label });
  const caret = () => input.selectionStart ?? input.value.length;
  /** The text before the last change. */
  let before = value;
  /** The text before the caret was put where it's typing now. */
  let origin = value;
  /** The text and caret the last typing left. */
  let typed: { text: string; at: number } | null = null;
  /** An address known to be finished (picked, or left with a comma after it),
   *  even one that could go on, like bob@x.co. */
  let finished: string | null = null;
  let writing = false;
  /** Where the caret was when composing began, if that went on from typing. */
  let composing: number | null = null;

  /** The address being typed, if it's clear which that is: from `start` to the
   *  caret, with another one right after it if `ahead`. */
  const word = () => {
    if (!typed || input.value !== typed.text || input.selectionStart !== typed.at || input.selectionEnd !== typed.at) return null;
    const head = typed.text.slice(0, typed.at);
    const tail = typed.text.slice(typed.at);
    if (!origin.endsWith(tail)) return null;
    // What was already there on either side.
    const from = origin.length - tail.length;
    const old = addressAt(origin, from);
    const right = origin.slice(old.start, old.end).slice(from - old.start);
    const start = addressAt(head, head.length).start;
    const ahead = !!right.trim();
    // Before an address, it's a new one only if a space keeps them apart.
    if (ahead && (origin.slice(old.start, from).trim() || !(/\s$/.test(head) || /^\s/.test(right)))) return null;
    const text = head.slice(start).trim();
    return text.length < 2 ? null : { start, text, ahead };
  };

  /** Swaps `start` to `end` for `text`, as typing would, so undo still works. */
  const write = (start: number, end: number, text: string, at: number) => {
    const want = input.value.slice(0, start) + text + input.value.slice(end);
    writing = true;
    input.setSelectionRange(start, end);
    if (document.activeElement === input) document.execCommand?.('insertText', false, text);
    writing = false;
    if (input.value !== want) input.value = want;
    input.setSelectionRange(at, at);
    if (at === want.length) input.scrollLeft = input.scrollWidth;
  };

  /** Text added right after a finished address starts the next one. */
  const separate = (from: number) => {
    const now = input.value;
    const at = caret();
    const head = before.slice(0, Math.max(from, 0));
    const tail = before.slice(head.length);
    const piece = (text: string) => text.slice(addressAt(text, text.length).start).trim();
    if (now.length < before.length) {
      // Deleting back to it means it isn't finished after all.
      if (piece(now.slice(0, at)) === finished) finished = null;
      return;
    }
    const added = now.slice(head.length, at);
    const done = NAMED.test(piece(head)) || (finished !== null && piece(head) === finished);
    if (!added || now !== head + added + tail || !done || !/^\s*([,;]|$)/.test(tail) || /^\s*[,;]/.test(added)) return;
    const space = added.length - added.trimStart().length;
    write(from, from + space, ', ', at - space + 2);
  };

  const edited = (e: Event) => {
    const { isComposing, inputType } = e as InputEvent;
    if (isComposing) {
      // Changing the text now would break off the character being composed.
      typed = null;
    } else {
      const from = caret() - (input.value.length - before.length);
      if ((from !== typed?.at || before !== typed.text) && from !== composing) origin = before;
      composing = null;
      if (inputType?.startsWith('history')) typed = null;
      else {
        separate(from);
        typed = { text: input.value, at: caret() };
      }
      before = input.value;
    }
    onInput(input.value);
  };

  // Before combobox's own listeners, which ask for suggestions. `write`'s own
  // changes aren't typing.
  input.addEventListener('input', (e) => { if (writing) e.stopImmediatePropagation(); }, true);
  listen(input, 'compositionstart', () => { composing = typed?.at ?? null; });
  listen(input, 'input', edited);
  listen(input, 'compositionend', edited);
  /** The list goes once the caret leaves what it's for. */
  const caretMoved = () => {
    // Different text means an input event is on its way.
    if (typed && input.value === typed.text && !word()) combo.close();
  };
  // Coming back (from another window, say) goes on from what was typed, if the
  // text and caret are still as they were.
  listen(input, 'focus', () => document.addEventListener('selectionchange', caretMoved));
  listen(input, 'blur', () => {
    document.removeEventListener('selectionchange', caretMoved);
    // Only the window lost focus, so this isn't the end of typing here.
    if (document.activeElement === input) return;
    const all = input.value;
    const last = addressAt(all, all.length).start;
    if (!last || all.slice(last).trim()) return;
    const kept = all.replace(/[\s,;]+$/, '');
    // Unlike setting the value, this leaves the caret where it was.
    input.setRangeText('', kept.length, all.length, 'preserve');
    // The same addresses, so there's nothing new to save.
    before = kept;
    finished = kept.slice(addressAt(kept, kept.length).start).trim() || null;
  });
  const combo = combobox(input, async () => {
    const text = word()?.text.replace(/^"/, '');
    // Suggestions are best-effort.
    const found = text ? await api.suggestAddresses(text).catch(() => []) : [];
    return found.map(formatAddress).map((a) => ({ label: a, value: a }));
  }, (s) => {
    const w = word();
    if (!w) return;
    const text = `${w.start ? ' ' : ''}${s.value}`;
    const at = caret();
    const space = input.value.slice(at).match(/^\s*/)![0].length;
    write(w.start, at + space, text + (w.ahead ? ', ' : ''), w.start + text.length);
    typed = null;
    before = input.value;
    finished = s.value;
    onInput(input.value);
  }, {
    delay: 150,
    tab: true,
    applies: () => !!word(),
    // A whole address stays as typed unless another is chosen.
    freeText: () => {
      const text = word()?.text ?? '';
      return COMPLETE.test(text) || NAMED.test(text);
    },
  });
  return h('label.field-row', h('span.field-label', label), h('div.field-input', input));
}
