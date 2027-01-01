// Discarding an open draft, with Undo (0102).

import { api } from '../../api';
import { toast } from '../../lib/ui';
import { undoable } from '../../lib/undo';
import { store } from '../../state';
import type { Draft, Placement } from '../../types';

/** Deletes a draft, and offers to bring it back. `reopen` opens it as a new
 *  draft, files included, since the old one is gone. False, having said so, if
 *  it couldn't be deleted. */
export async function discardDraft(d: Draft, reopen: (d: Draft) => void, opts: { missing?: boolean } = {}): Promise<boolean> {
  try {
    if (d.id) await api.deleteDraft(d.id);
  } catch (e) {
    return failed(e, opts.missing);
  }
  undoable(opts.missing ? 'Draft discarded. Undo won’t bring back the file that was still being read.' : 'Draft discarded',
    async () => reopen({ ...d, id: null }), { done: 'Draft reopened', ms: opts.missing ? 7000 : undefined });
  return true;
}

/** The same for one with formatting the composer can't keep (0091). What's open
 *  is only its text, so the original goes to Trash, and Undo puts it back. */
export async function discardOriginal(d: Draft, messageId: string, reopen: (messageId: string) => Promise<void>): Promise<boolean> {
  let undo: Placement[];
  try {
    if (!store.state.mailboxes.some((m) => m.account_id === d.account_id && m.role === 'trash')) {
      // With no Trash to keep it in, it's deleted for good.
      if (d.id) await api.deleteDraft(d.id);
      toast('Draft deleted');
      return true;
    }
    ({ undo } = await api.trashDraft(messageId));
  } catch (e) {
    return failed(e);
  }
  if (undo.length) {
    undoable('Draft discarded', async () => {
      await api.restore(undo);
      await reopen(messageId);
    }, { done: 'Draft reopened' });
  } else toast('This draft is already in Trash or deleted.');
  return true;
}

function failed(e: unknown, missing = false): false {
  toast(`Couldn’t discard the draft: ${e instanceof Error ? e.message : String(e)}${missing ? '. The file that was still being read isn’t attached.' : ''}`, { kind: 'error', ms: 7000 });
  return false;
}
