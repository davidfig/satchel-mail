// What the formatting bar, menu and shortcuts do.

import { lift, toggleMark, wrapIn } from 'prosemirror-commands';
import type { MarkType, NodeType } from 'prosemirror-model';
import { liftListItem, wrapInList } from 'prosemirror-schema-list';
import type { Command, EditorState } from 'prosemirror-state';
import { schema } from './schema.ts';

const { nodes, marks } = schema;

export const bold = toggleMark(marks.strong);
export const italic = toggleMark(marks.em);
export const bulletList = toggleList(nodes.bullet_list);
export const numberedList = toggleList(nodes.ordered_list);

const isList = (t: NodeType) => t === nodes.bullet_list || t === nodes.ordered_list;

/** The depth of the closest ancestor `is` accepts, or -1. */
function depthOf(state: EditorState, is: (t: NodeType) => boolean): number {
  const { $from } = state.selection;
  for (let d = $from.sharedDepth(state.selection.to); d > 0; d--) if (is($from.node(d).type)) return d;
  return -1;
}

/** Into a list, from one kind to the other, or back to lines. */
function toggleList(type: NodeType): Command {
  return (state, dispatch, view) => {
    const d = depthOf(state, isList);
    if (d < 0) return wrapInList(type)(state, dispatch, view);
    const { $from } = state.selection;
    if ($from.node(d).type === type) return liftListItem(nodes.list_item)(state, dispatch, view);
    dispatch?.(state.tr.setNodeMarkup($from.before(d), type));
    return true;
  };
}

/** Into a quote, or out of it. */
export const quote: Command = (state, dispatch, view) =>
  depthOf(state, (t) => t === nodes.blockquote) < 0 ? wrapIn(nodes.blockquote)(state, dispatch, view) : unquote(state, dispatch, view);

const unquote: Command = (state, dispatch) => {
  const d = depthOf(state, (t) => t === nodes.blockquote);
  if (d < 0) return false;
  const { $from } = state.selection;
  const at = $from.before(d);
  dispatch?.(state.tr.replaceWith(at, at + $from.node(d).nodeSize, $from.node(d).content).scrollIntoView());
  return true;
};

/** Back to plain lines: no marks, lists or quotes on what's selected. */
export const clearFormatting: Command = (state, dispatch, view) => {
  const { from, to, empty } = state.selection;
  if (dispatch && !empty) dispatch(state.tr.removeMark(from, to));
  if (!view) return true;
  // Each lift takes off one level.
  for (let i = 0; i < 50; i++) {
    const s = view.state;
    const list = depthOf(s, isList) >= 0;
    if (!list && depthOf(s, (t) => t === nodes.blockquote) < 0) break;
    if (!(list ? liftListItem(nodes.list_item)(s, view.dispatch) || lift(s, view.dispatch) : lift(s, view.dispatch))) break;
  }
  return true;
};

export function markActive(state: EditorState, type: MarkType): boolean {
  const { from, to, empty, $from } = state.selection;
  return empty ? !!type.isInSet(state.storedMarks ?? $from.marks()) : state.doc.rangeHasMark(from, to, type);
}

export const inList = (state: EditorState, type: NodeType) => {
  const d = depthOf(state, isList);
  return d >= 0 && state.selection.$from.node(d).type === type;
};
export const inQuote = (state: EditorState) => depthOf(state, (t) => t === nodes.blockquote) >= 0;

/** The link at the cursor or start of the selection: where it runs, and its address. */
export function linkAt(state: EditorState): { from: number; to: number; href: string } | null {
  const { $from, from, to, empty } = state.selection;
  const parent = $from.parent;
  const near = [parent.childAfter($from.parentOffset), ...(empty ? [parent.childBefore($from.parentOffset)] : [])];
  const mark = near.map((c) => c.node && marks.link.isInSet(c.node.marks)).find(Boolean);
  if (!mark) return null;
  // Every neighbouring piece with the same link, as bold may split it.
  let start = -1;
  let end = -1;
  parent.forEach((n, offset) => {
    if (!mark.isInSet(n.marks)) {
      if (end < $from.parentOffset) start = end = -1;
      return;
    }
    if (start < 0) start = offset;
    if (end < 0 || end === offset) end = offset + n.nodeSize;
  });
  if (start < 0) return null;
  const base = $from.start();
  return { from: Math.min(base + start, from), to: Math.max(base + end, to), href: mark.attrs.href };
}
