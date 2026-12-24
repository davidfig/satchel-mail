// The message being answered or forwarded, below the text in the composer.

import { api } from '../../api';
import { h } from '../../lib/dom';
import type { Attachment, Draft, OriginalMessage } from '../../types';
import { htmlFrame } from './message-body';

export function originalBlock(draft: Draft, opts: {
  /** The draft has something to save. */
  changed: () => void;
  /** What a forward carries is known. */
  loaded: () => void;
  /** Puts the original in the text, to edit there. */
  editAsText: (text: string) => void;
}) {
  const forward = !!draft.forward_of;
  const id = draft.forward_of ?? (draft.include_original ? draft.in_reply_to : null);
  const el = h('section.original', { 'aria-label': forward ? 'Forwarded message' : 'Quoted message' });
  let original: OriginalMessage | null = null;

  const leave = () => {
    draft.include_original = false;
    el.remove();
    opts.changed();
  };
  const head = (o: OriginalMessage | null) => h('div.original-head',
    h('span.muted.small.grow', forward ? 'Forwarded message' : 'Quoted message'),
    o && h('button.link.small', {
      type: 'button',
      title: o.html ? 'Move it into your message as plain text, without its formatting' : 'Move it into your message, to change it or answer between its lines',
      on: { click: () => { leave(); opts.editAsText(o.text.replace(/^\n/, '').trimEnd()); } },
    }, 'Edit as text'),
    h('button.link.small', { type: 'button', title: 'Leave this out of your message', on: { click: leave } }, 'Remove'));

  const load = async () => {
    try {
      original = await api.getOriginal(id!, forward);
    } catch (e) {
      if (draft.include_original) {
        el.replaceChildren(head(null), h('p.small.muted', { role: 'alert' }, `This message can’t be shown: ${e instanceof Error ? e.message : String((e as { message?: string })?.message ?? e)}`));
      }
      return;
    }
    opts.loaded();
    if (!draft.include_original) return;
    el.replaceChildren(
      head(original),
      original.remote_images_blocked ? h('p.small.muted', 'Pictures from the internet aren’t shown here, but they’ll be there for whoever you send this to.') : '',
      original.html
        ? htmlFrame(original.html, true, original.remote_images_allowed, [])
        : h('div.original-text', original.text.trim()));
  };
  if (draft.include_original) el.replaceChildren(head(null));
  else el.hidden = true;
  if (id) void load();

  return {
    el,
    /** The files a forward carries: also the pictures, unless the original shows them in place. */
    carried: (): Attachment[] => (forward && original ? original.attachments.filter((a) => !a.inline || !(draft.include_original && original!.html)) : []),
  };
}
