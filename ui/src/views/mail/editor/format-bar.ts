// The bar over selected text, the same commands as a menu, and the link dialog.

import { type Command, type EditorState, Plugin, TextSelection } from 'prosemirror-state';
import type { EditorView } from 'prosemirror-view';
import { h, icon } from '../../../lib/dom';
import { keyLabel, type MenuItem, modal, popupMenu } from '../../../lib/ui';
import * as cmd from './commands';
import { schema, typedHref } from './schema';

const { nodes, marks } = schema;

interface Format {
  label: string;
  icon: string;
  key: string;
  active: (s: EditorState) => boolean;
  run: (v: EditorView) => void;
}

const runs = (c: Command) => (v: EditorView) => void c(v.state, v.dispatch, v);

const TEXT: Format[] = [
  { label: 'Bold', icon: 'bold', key: 'mod+b', active: (s) => cmd.markActive(s, marks.strong), run: runs(cmd.bold) },
  { label: 'Italic', icon: 'italic', key: 'mod+i', active: (s) => cmd.markActive(s, marks.em), run: runs(cmd.italic) },
  { label: 'Link', icon: 'link', key: 'mod+k', active: (s) => !!cmd.linkAt(s), run: (v) => editLink(v) },
];
const LINES: Format[] = [
  { label: 'Bulleted list', icon: 'bullets', key: 'mod+shift+8', active: (s) => cmd.inList(s, nodes.bullet_list), run: runs(cmd.bulletList) },
  { label: 'Numbered list', icon: 'numbers', key: 'mod+shift+7', active: (s) => cmd.inList(s, nodes.ordered_list), run: runs(cmd.numberedList) },
  { label: 'Quote', icon: 'quote', key: 'mod+shift+9', active: cmd.inQuote, run: runs(cmd.quote) },
];

/** The menu behind the composer's formatting button. */
export function formatMenu(anchor: HTMLElement, v: EditorView, insertPicture: () => void) {
  const items = (list: Format[]): MenuItem[] =>
    list.map((f) => ({ label: f.label, icon: f.active(v.state) ? 'check' : f.icon, hint: keyLabel(f.key), run: () => { v.focus(); f.run(v); } }));
  popupMenu(anchor, [
    ...items(TEXT),
    '-',
    ...items(LINES),
    '-',
    { label: 'Insert picture…', icon: 'image', run: insertPicture },
    { label: 'Remove formatting', icon: 'close', hint: keyLabel('mod+\\'), run: () => { v.focus(); cmd.clearFormatting(v.state, v.dispatch, v); } },
  ]);
}

/** Shows the formatting bar above whatever text is selected. */
export function formatBar(): Plugin {
  return new Plugin({ view: (v) => new Bar(v) });
}

class Bar {
  private buttons = [...TEXT, ...LINES].map((f) => ({
    f,
    el: h('button.icon-btn', {
      type: 'button',
      tabindex: '-1',
      title: `${f.label} (${keyLabel(f.key)})`,
      on: {
        // Keeps the text selected.
        mousedown: (e: MouseEvent) => e.preventDefault(),
        click: () => { f.run(this.view); },
      },
    }, icon(f.icon, 16)),
  }));
  private el = h('div.format-bar', { role: 'toolbar', 'aria-label': 'Formatting', hidden: true },
    this.buttons.slice(0, TEXT.length).map((b) => b.el), h('span.format-sep'), this.buttons.slice(TEXT.length).map((b) => b.el));
  private view: EditorView;
  private dragging = false;
  private onDown = () => { this.dragging = true; };
  private onUp = () => {
    if (!this.dragging) return;
    this.dragging = false;
    // The selection settles after the click does.
    setTimeout(() => this.update());
  };
  private refresh = () => this.update();

  constructor(view: EditorView) {
    this.view = view;
    view.dom.addEventListener('pointerdown', this.onDown);
    view.dom.addEventListener('focus', this.refresh);
    view.dom.addEventListener('blur', this.refresh);
    document.addEventListener('pointerup', this.onUp, true);
    document.addEventListener('scroll', this.refresh, true);
  }

  update() {
    const { view, el } = this;
    if (view.isDestroyed) return;
    const { state } = view;
    const sel = state.selection;
    el.hidden = this.dragging || !view.editable || !view.hasFocus() || !(sel instanceof TextSelection) || sel.empty || !state.doc.textBetween(sel.from, sel.to).trim();
    if (el.hidden) return;
    // In the composer, not the page: it goes when the composer does.
    const panel = view.dom.closest<HTMLElement>('.composer');
    if (!panel) return;
    if (el.parentElement !== panel) panel.append(el);
    for (const { f, el: b } of this.buttons) {
      const on = f.active(state);
      b.classList.toggle('active', on);
      b.setAttribute('aria-pressed', String(on));
    }
    const box = panel.getBoundingClientRect();
    const start = view.coordsAtPos(sel.from);
    const end = view.coordsAtPos(sel.to);
    const area = (view.dom.closest('.composer-scroll') ?? view.dom).getBoundingClientRect();
    if (end.bottom < area.top || start.top > area.bottom) {
      el.hidden = true;
      return;
    }
    const above = start.top - el.offsetHeight - 6;
    const top = above >= area.top - el.offsetHeight ? above : Math.min(end.bottom + 6, area.bottom - el.offsetHeight - 6);
    const left = Math.max(box.left + 8, Math.min(start.left, box.right - el.offsetWidth - 8));
    el.style.top = `${top - box.top}px`;
    el.style.left = `${left - box.left}px`;
  }

  destroy() {
    this.view.dom.removeEventListener('pointerdown', this.onDown);
    this.view.dom.removeEventListener('focus', this.refresh);
    this.view.dom.removeEventListener('blur', this.refresh);
    document.removeEventListener('pointerup', this.onUp, true);
    document.removeEventListener('scroll', this.refresh, true);
    this.el.remove();
  }
}

/** Asks for the selected text's address, or changes or removes the link at the cursor. */
export function editLink(v: EditorView) {
  const link = cmd.linkAt(v.state);
  const { from, to } = link ?? v.state.selection;
  const input = h('input', { type: 'text', value: link?.href ?? '', placeholder: 'example.com', spellcheck: false, autocomplete: 'off', 'aria-label': 'Address' });
  const problem = h('p.small.error', { role: 'alert', hidden: true }, 'Enter a web or email address.');
  const done = () => { m.close(); };
  const apply = () => {
    const href = typedHref(input.value);
    if (!href) {
      problem.hidden = false;
      input.focus();
      return;
    }
    const mark = marks.link.create({ href });
    const { tr } = v.state;
    // Nothing selected: the address is its own text.
    if (from === to) tr.insert(from, schema.text(input.value.trim(), [mark, ...v.state.selection.$from.marks().filter((x) => x.type !== marks.link)]));
    else tr.removeMark(from, to, marks.link).addMark(from, to, mark);
    v.dispatch(tr);
    done();
  };
  const m = modal(link ? 'Change link' : 'Add a link', h('div',
    h('label.link-address-field', h('span.small.muted', 'Web or email address'), input), problem), {
    onClose: () => v.focus(),
    footer: h('div.row.end',
      link && h('button', { title: 'Keep the text without its link', on: { click: () => { v.dispatch(v.state.tr.removeMark(from, to, marks.link)); done(); } } }, 'Remove link'),
      h('button', { title: 'Change nothing', on: { click: done } }, 'Cancel'),
      h('button.primary', { title: 'Save this link (↩)', on: { click: apply } }, link ? 'Save' : 'Add link')),
  });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.isComposing) {
      e.preventDefault();
      apply();
    }
  });
}
