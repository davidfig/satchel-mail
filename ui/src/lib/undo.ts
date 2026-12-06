// Undo for mail actions: the Undo button on a toast and ⌘Z run the same
// thing. Each undoable action pushes one entry; ⌘Z takes the newest.

import { bind, errorToast, toast } from './ui';
import type { ToastHandle } from './ui';

interface Entry {
  /** What undoing it says when done ("Moved back"). */
  done: string;
  run: () => Promise<unknown>;
  /** Its toast, taken down once it's undone. */
  shown?: ToastHandle;
}

const MAX = 20;
const stack: Entry[] = [];

/** Shows `message` with an Undo button and remembers `run` for ⌘Z. */
export function undoable(message: string, run: () => Promise<unknown>, opts: { done?: string; ms?: number } = {}) {
  const entry: Entry = { done: opts.done ?? 'Undone', run };
  stack.push(entry);
  if (stack.length > MAX) stack.shift();
  entry.shown = toast(message, { ms: opts.ms, action: { label: 'Undo', title: 'Undo (⌘Z)', run: () => void undo(entry) } });
}

/** Undoes `entry`, or the newest action. */
async function undo(entry = stack[stack.length - 1]) {
  if (!entry) return;
  const i = stack.indexOf(entry);
  if (i < 0) return;
  stack.splice(i, 1);
  entry.shown?.dismiss();
  try {
    await entry.run();
    toast(entry.done, { quiet: true });
  } catch (e) {
    errorToast(e);
  }
}

/** Binds ⌘Z (Ctrl+Z) everywhere but text fields, which keep their own undo. */
export function installUndo() {
  bind('mod+z', 'Undo', () => void undo(), 'global', () => stack.length > 0);
}
