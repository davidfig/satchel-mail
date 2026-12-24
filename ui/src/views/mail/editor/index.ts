// The message editor (0095): it looks like a plain text box, and plain text
// is what goes out until something is formatted. Built on ProseMirror.
//
// schema.ts   what a message can hold
// read.ts     text and HTML in: drafts, and what's pasted
// write.ts    HTML and text out
// commands.ts bold, lists and the rest
// format-bar.ts the bar over selected text, the menu, and the link dialog

import { baseKeymap, chainCommands, createParagraphNear, liftEmptyBlock, newlineInCode, splitBlockKeepMarks } from 'prosemirror-commands';
import { history, redo, undo } from 'prosemirror-history';
import { keydownHandler } from 'prosemirror-keymap';
import { type Node, Slice } from 'prosemirror-model';
import { liftListItem, sinkListItem, splitListItem } from 'prosemirror-schema-list';
import { AllSelection, EditorState, Selection } from 'prosemirror-state';
import { EditorView } from 'prosemirror-view';
import type { Draft, OutgoingAttachment } from '../../../types';
import * as cmd from './commands';
import { editLink, formatBar } from './format-bar';
import { docFromHtml, docFromText, linesFromText, newPictureId } from './read';
import { isPictureUrl, schema } from './schema';
import { sliceText, type Written, written } from './write';

export { formatMenu } from './format-bar';
export type { Written } from './write';

/** Wider pictures are sent at this width, so a photo doesn't fill the reader's screen. */
const PICTURE_WIDTH = 640;

export interface Editor {
  view: EditorView;
  value(): Written;
  setLocked(locked: boolean): void;
  /** Adds plain text on lines of its own at the end. */
  append(text: string): void;
  /** Puts a picture where the cursor is; false if it can't be shown. */
  addPicture(a: OutgoingAttachment): Promise<boolean>;
  /** Puts the cursor after the last line. */
  toEnd(): void;
  /** Puts the cursor at a point on screen, for something dropped there. */
  pointAt(x: number, y: number): void;
  destroy(): void;
}

export function createEditor(draft: Draft, opts: { locked: boolean; onChange: () => void; onFiles: (files: File[]) => void }): Editor {
  let { locked } = opts;
  let plainPaste = false;
  const keys = keydownHandler({
    ...baseKeymap,
    Enter: chainCommands(splitListItem(schema.nodes.list_item), newlineInCode, createParagraphNear, liftEmptyBlock, splitBlockKeepMarks),
    'Shift-Enter': splitBlockKeepMarks,
    // Outside a list Tab moves on to the next control, as in any text box.
    Tab: sinkListItem(schema.nodes.list_item),
    'Shift-Tab': liftListItem(schema.nodes.list_item),
    'Mod-z': undo,
    'Shift-Mod-z': redo,
    'Mod-y': redo,
    'Mod-b': cmd.bold,
    'Mod-i': cmd.italic,
    'Mod-k': (_state, _dispatch, v) => { if (v) editLink(v); return true; },
    'Mod-Shift-7': cmd.numberedList,
    'Mod-Shift-8': cmd.bulletList,
    'Mod-Shift-9': cmd.quote,
    'Mod-\\': cmd.clearFormatting,
  });

  const insert = (v: EditorView, doc: Node, tr = v.state.tr) =>
    v.dispatch(tr.replaceSelection(Slice.maxOpen(doc.content)).scrollIntoView().setMeta('paste', true));
  /** Puts in what a paste or drop from elsewhere holds; false if nothing of use. */
  const take = (v: EditorView, data: DataTransfer, plain: boolean, tr = v.state.tr): boolean => {
    const files = [...data.files];
    const html = plain ? '' : data.getData('text/html');
    const doc = html ? docFromHtml(html) : null;
    // A copied picture comes with HTML that only points at it; Word's text
    // comes with a picture of itself.
    if (files.length && !doc?.textContent.trim()) {
      opts.onFiles(files);
      return true;
    }
    const empty = !doc || (!doc.textContent && doc.childCount === 1 && !doc.firstChild!.childCount);
    const text = data.getData('text/plain');
    if (!empty) insert(v, doc, tr);
    else if (text) insert(v, docFromText(text), tr);
    else return false;
    return true;
  };

  const view: EditorView = new EditorView(null, {
    state: EditorState.create({ doc: open(draft), plugins: [history(), formatBar()] }),
    editable: () => !locked,
    attributes: { class: 'body', role: 'textbox', 'aria-multiline': 'true', 'aria-label': 'Message', spellcheck: 'true' },
    dispatchTransaction(tr) {
      view.updateState(view.state.apply(tr));
      if (tr.docChanged) opts.onChange();
    },
    handleKeyDown(v, e) {
      plainPaste = e.shiftKey && (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'v';
      const handled = keys(v, e);
      // The app's own shortcuts (⌘K) must not run as well.
      if (handled) e.stopPropagation();
      return handled;
    },
    handleDOMEvents: {
      // The Edit menu's own Undo and Redo.
      beforeinput(v, e) {
        const run = e.inputType === 'historyUndo' ? undo : e.inputType === 'historyRedo' ? redo : null;
        if (!run) return false;
        e.preventDefault();
        return run(v.state, v.dispatch) || true;
      },
      paste(v, e) {
        if (!v.editable || !e.clipboardData) return false;
        const plain = plainPaste;
        plainPaste = false;
        take(v, e.clipboardData, plain);
        e.preventDefault();
        return true;
      },
    },
    clipboardTextSerializer: sliceText,
    handleDrop(v, e, _slice, moved) {
      if (moved || !e.dataTransfer) return false;
      const at = v.posAtCoords({ left: e.clientX, top: e.clientY });
      const tr = v.state.tr;
      if (at) tr.setSelection(Selection.near(tr.doc.resolve(at.pos)));
      take(v, e.dataTransfer, false, tr);
      return true;
    },
  });

  return {
    view,
    value: () => written(view.state.doc),
    setLocked(l) {
      locked = l;
      view.setProps({});
    },
    append(text) {
      const { state } = view;
      // Undoing it would lose the quote, as its block is gone by then.
      view.dispatch(state.tr.insert(state.doc.content.size, linesFromText(text)).setMeta('addToHistory', false));
    },
    async addPicture(a) {
      const src = `data:${a.mime_type.toLowerCase()};base64,${a.data_base64}`;
      if (!isPictureUrl(src)) return false;
      const natural = await pictureWidth(src);
      if (!natural || view.isDestroyed) return false;
      const image = schema.nodes.image.create({ src, id: newPictureId(), name: a.filename || 'picture', width: Math.min(natural, PICTURE_WIDTH) });
      const { tr } = view.state;
      // After a selection, not over it: it may have been made while this loaded.
      const at = (tr.selection instanceof AllSelection ? Selection.atEnd(tr.doc) : tr.selection).to;
      tr.insert(at, image);
      view.dispatch(tr.setSelection(Selection.near(tr.doc.resolve(at + 1))).scrollIntoView());
      return true;
    },
    pointAt(x, y) {
      const at = view.posAtCoords({ left: x, top: y });
      const { tr } = view.state;
      view.dispatch(tr.setSelection(at ? Selection.near(tr.doc.resolve(at.pos)) : Selection.atEnd(tr.doc)));
    },
    toEnd: () => view.dispatch(view.state.tr.setSelection(Selection.atEnd(view.state.doc))),
    destroy: () => view.destroy(),
  };
}

/** A draft's text, or its HTML with the pictures that came with it. */
function open(d: Draft): Node {
  if (!d.body_html) return docFromText(d.body_text);
  const held = new Map(d.attachments.filter((a) => a.content_id).map((a) => [`cid:${a.content_id}`, a]));
  return docFromHtml(d.body_html, (src) => {
    const a = held.get(src);
    if (a) return { src: `data:${a.mime_type};base64,${a.data_base64}`, id: a.content_id!, name: a.filename };
    return isPictureUrl(src) ? { src, id: newPictureId() } : null;
  });
}

/** Whether the draft's HTML shows this file in place. */
export const isInPlace = (d: Pick<Draft, 'body_html'>, a: OutgoingAttachment) => !!a.content_id && !!d.body_html?.includes(`"cid:${a.content_id}"`);

/** A picture's width in pixels, or 0 if it can't be shown. */
function pictureWidth(src: string): Promise<number> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => resolve(img.naturalWidth);
    img.onerror = () => resolve(0);
    img.src = src;
  });
}
