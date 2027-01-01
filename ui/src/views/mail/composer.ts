// Message composer (new, reply, forward, AI-proposed drafts).

import { api } from '../../api';
import { imeKey } from '../../lib/combobox';
import { h, icon } from '../../lib/dom';
import { type Dropped, dropZone } from '../../lib/drop';
import { formatAddress, parseAddresses } from '../../lib/format';
import { confirmDialog, errorToast, toast } from '../../lib/ui';
import { store } from '../../state';
import type { Draft } from '../../types';
import { addrField } from './address-field';
import { composerFiles } from './composer-files';
import { draftSaver } from './draft-saver';
import { discardDraft, discardOriginal } from './discarding';
import { createEditor, formatMenu, isInPlace } from './editor/index';
import { originalBlock } from './original';
import { holdSends, releaseSends, sendsWaiting, sendWithUndo, stopSend } from './sending';
import { closedSaved, drop, hold, holdsUnsaved, holdUnlessSaved, reopen, unsaved, type Unsaved, unsavedName } from './unsaved';

/** The open composer. `keep` saves its draft and closes it, holding on to a
 *  message that can't be saved; `save` saves it with any files still being read;
 *  `dirty` says whether anything is left to save; `has` whether it's this
 *  draft, by its id or its message in Drafts. */
let open: { keep: () => void; save: () => Promise<boolean>; dirty: () => boolean; has: (source: string, id?: string | null) => boolean } | null = null;
/** How often a message has been opened (or asked for) and closed, so a draft
 *  that loads slowly can tell what it read is out of date. */
let opens = 0;
let closes = 0;
/** How long Discard waits for files still being read. */
const DISCARD_WAIT_MS = 5000;

/** Why the app shouldn't restart now, for updating by itself: a message being written, not saved, or about to send. */
export function composing(): string | null {
  return open ? 'composer open' : holdsUnsaved() ? 'message not saved' : sendsWaiting() ? 'send waiting' : null;
}

/** What restarting now would lose, once what can be saved is: a sentence for
 *  each. A save that takes longer than `limit` counts as not saved. */
export async function atRisk(limit = 10_000): Promise<string[]> {
  let late = false;
  const settle = async () => {
    let seen, saved;
    do {
      seen = opens + closes;
      saved = !open || (await open.save());
      await closedSaved();
      // Something may have been typed, opened or closed meanwhile.
    } while (!late && (seen !== opens + closes || (saved && open?.dirty())));
  };
  let timer: number | undefined;
  await Promise.race([settle(), new Promise((r) => (timer = window.setTimeout(r, limit)))]);
  clearTimeout(timer);
  late = true;
  return [
    open?.dirty() && 'The message you’re writing isn’t saved to Drafts.',
    unsaved().length > 0 ? 'A message you closed couldn’t be saved to Drafts. You can reopen it from the bar at the top.'
      : holdsUnsaved() && 'A message you closed is still being saved.',
    sendsWaiting() && 'A message is about to be sent, and may not go out.',
  ].filter((s) => typeof s === 'string');
}

const reopenUnsaved = (m: Unsaved) => reopen(m, ({ draft, title, source, version }) => openComposer(draft, { title, source, version, unsaved: true }));

/** Whether this draft is open, or was closed unsaved and now reopened: either is newer than what's in Drafts. */
function resume(source: string, id?: string | null): boolean {
  if (open?.has(source, id)) return true;
  const newer = unsaved().find((m) => m.source === source || (!!id && m.draft.id === id));
  if (newer) reopenUnsaved(newer);
  return !!newer;
}

/** One banner per message that couldn't be saved. They stay until it's opened again. */
export function unsavedBanners(): HTMLElement[] {
  return unsaved().map((m) =>
    h('div.banner.warn', { role: 'status' },
      icon('warning', 16),
      h('span.grow', h('span.unsaved-name', unsavedName(m)), ' couldn’t be saved to Drafts, and will be lost if you quit.'),
      h('button', { title: 'Open this message again, to save or send it', on: { click: () => reopenUnsaved(m) } }, 'Reopen')));
}

/** Open a message from Drafts in the composer, to finish and send it. */
export async function editDraft(messageId: string) {
  const turn = ++opens;
  const release = holdSends();
  try {
    if (await stopSend(messageId)) return;
    if (resume(messageId)) return;
    // It may be the draft already open: read it with its latest changes.
    const saved = !open || (await open.save());
    const refuse = () => toast('Couldn’t save the message you’re writing, so the draft wasn’t opened.', { kind: 'error', ms: 7000 });
    // Unless it may be one waiting to be sent, which reading it shows.
    if (!saved && !sendsWaiting()) return void refuse();
    let read, seen;
    do {
      seen = closes;
      await closedSaved();
      read = await api.editDraft(messageId);
      // Another message was opened meanwhile: that's the one wanted now.
      if (turn !== opens) return;
      // One closed meanwhile may have been this draft, saved after it was read.
    } while (seen !== closes);
    const { loses_formatting, version, ...draft } = read;
    if (await stopSend(messageId, draft.id)) return;
    if (resume(messageId, draft.id)) return;
    if (!saved) return void refuse();
    openComposer(draft, { title: 'Draft', source: messageId, version, losesFormatting: loses_formatting });
  } catch (e) {
    errorToast(e);
  } finally {
    release();
  }
}

export function openComposer(initial: Partial<Draft> & { account_id?: string }, opts: {
  title?: string;
  /** The message in Drafts it's opened from. */
  source?: string;
  /** What the core calls the draft as it's saved, to send only that (0100). */
  version?: string;
  /** The original has formatting this can't keep: read-only until converted (0091). */
  losesFormatting?: boolean;
  /** What it opens with isn't saved anywhere yet, so closing it must save. */
  unsaved?: boolean;
  /** Save it as it opens, not at the next autosave, so it's in Drafts right away. */
  saveNow?: boolean;
  /** Files to attach once it's open. */
  dropped?: Dropped;
} = {}) {
  // Another composer (a reply, a mailto link) saves this one's draft first.
  opens++;
  releaseSends();
  open?.keep();
  const accounts = store.state.accounts;
  // The account may have been removed since the message was written.
  const account = accounts.find((a) => a.id === initial.account_id) ?? accounts[0];
  const draft: Draft = {
    id: initial.id ?? null,
    account_id: account?.id ?? initial.account_id ?? '',
    from: initial.account_id && initial.account_id !== account?.id ? null : initial.from ?? null,
    to: initial.to ?? [],
    cc: initial.cc ?? [],
    bcc: initial.bcc ?? [],
    subject: initial.subject ?? '',
    // Kept by the editor once it's open, like the pictures in the text.
    body_text: initial.body_text ?? '',
    body_html: initial.body_html ?? null,
    in_reply_to: initial.in_reply_to ?? null,
    forward_of: initial.forward_of ?? null,
    include_original: initial.include_original ?? false,
    leave_out: [...(initial.leave_out ?? [])],
    // Its own list: the caller may keep the draft it passed (the reply box does).
    attachments: [...(initial.attachments ?? [])],
  };
  if (!account) {
    if (opts.unsaved) hold({ draft, title: opts.title, source: opts.source, version: opts.version });
    toast('Add an account in Settings first.', { kind: 'error' });
    return;
  }
  let to = draft.to.map(formatAddress).join(', ');
  let cc = draft.cc.map(formatAddress).join(', ');
  let bcc = draft.bcc.map(formatAddress).join(', ');
  /** Discarded or sent: there's nothing left to save. */
  let gone = false;
  /** This message in the unsaved list, once closed without being saved. */
  let held: Unsaved | null = null;
  let locked = !!opts.losesFormatting;
  let closed = false;
  let { version } = opts;
  /** A file being read when it was saved couldn't be, which its own message says. */
  let unreadable = false;

  const collect = (): Draft => {
    const { pictures, ...body } = editor.value();
    return { ...draft, ...body, attachments: [...draft.attachments, ...pictures], to: parseAddresses(to), cc: parseAddresses(cc), bcc: parseAddresses(bcc) };
  };

  const saver = draftSaver({
    write: async () => { ({ draft_id: draft.id, version } = await api.saveDraft(collect())); },
    gone: () => gone,
    status: (text) => { status.textContent = text; },
    unsaved: !!opts.unsaved,
  });
  const { touch } = saver;
  /** Whether anything is left to save, files still being read included. */
  const dirty = () => saver.dirty() || (!gone && files.reading());

  // Every account's address, each followed by its send-as addresses (0072).
  const fromEmail = draft.from?.email.toLowerCase();
  const accountSelect = h(
    'select',
    {
      'aria-label': 'From',
      on: {
        change: () => {
          const [account, email] = accountSelect.value.split('\n');
          draft.account_id = account;
          draft.from = email ? { name: null, email } : null;
          touch();
        },
      },
    },
    accounts.flatMap((a) => [
      h('option', { value: a.id, selected: a.id === draft.account_id && (!fromEmail || fromEmail === a.email.toLowerCase()) }, `${a.display_name || a.email} <${a.email}>`),
      ...(a.send_as ?? []).map((s) =>
        h('option', { value: `${a.id}\n${s.email}`, selected: a.id === draft.account_id && fromEmail === s.email.toLowerCase() }, `${s.display_name || a.display_name || s.email} <${s.email}>`)),
    ]),
  );
  const subject = h('input.subject', {
    type: 'text',
    value: draft.subject,
    placeholder: 'Subject',
    'aria-label': 'Subject',
    on: { input: () => { draft.subject = subject.value; touch(); } },
  });
  const editor = createEditor(draft, {
    locked,
    onChange: touch,
    onFiles: (list) => void files.add({ files: list, folders: [] }, true),
  });
  draft.attachments = draft.attachments.filter((a) => !isInPlace(draft, a));
  const showCc = cc || bcc;
  const ccRow = addrField('Cc', cc, (v) => { cc = v; touch(); });
  const bccRow = addrField('Bcc', bcc, (v) => { bcc = v; touch(); });
  if (!showCc) {
    ccRow.hidden = true;
    bccRow.hidden = true;
  }
  const status = h('span.muted.small');
  const original = originalBlock(draft, {
    changed: () => { touch(); files.render(); },
    loaded: () => files.render(),
    editAsText: (text) => { editor.append(text); editor.view.focus(); },
  });
  const files = composerFiles(draft, {
    status,
    changed: touch,
    unlock: async () => {
      if (sending) {
        toast('This message is being sent or discarded, so nothing was added to it.', { kind: 'error' });
        return false;
      }
      return (await convert()) && !closed;
    },
    carried: original.carried,
    addPicture: editor.addPicture,
  });

  // Read-only until converted, so there are never edits that can't be saved.
  const formatted = locked
    ? h('div.banner.warn.composer-formatted', { role: 'status' },
        h('span.grow', 'This draft has formatting or pictures Satchel can’t edit. Converting it keeps only the text and attachments; your next change then replaces the original.',
          draft.body_text.includes('[This message was too long to show in full.]') && ' It’s also too long, so the end of its text would be lost.'),
        h('button', { title: 'Edit this draft as plain text', on: { click: () => { unlock(); editor.view.focus(); } } }, 'Convert to plain text'))
    : null;
  const unlock = () => {
    locked = false;
    formatted?.remove();
    fields.inert = false;
    editor.setLocked(false);
  };
  /** Asks before something that needs a formatted draft converted; true if it can go ahead. */
  const convert = async () => {
    if (!locked) return true;
    if (!(await confirmDialog('Convert to plain text?', 'This draft has formatting or pictures Satchel can’t keep. Only its text and attachments stay.', 'Convert'))) return false;
    unlock();
    return true;
  };

  /** Sent or discarded, so no copy of it should stay behind. */
  const forget = () => {
    gone = true;
    if (held) drop(held);
  };
  const close = () => {
    if (closed) return;
    closed = true;
    closes++;
    saver.stop();
    editor.destroy();
    // Removing a focused field doesn't blur it everywhere, and its
    // suggestions close on blur.
    if (panel.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
    panel.remove();
    document.removeEventListener('keydown', onKey, true);
    open = null;
  };
  /** Saves what's there, files still being read included. */
  const finish = async () => {
    if (files.reading() && !(await files.settled())) unreadable = true;
    return saver.save();
  };
  /** Closes it once it's saved; stays open if it can't be. */
  const leave = async () => {
    do {
      if (!(await finish())) {
        // Another message may have closed it meanwhile, and holds on to it.
        if (closed) return;
        toast('Couldn’t save this draft, so it’s still open.', { kind: 'error', ms: 7000 });
        return;
      }
      // Typing or dropping more while it saved needs another go.
    } while (dirty());
    close();
  };
  const discard = async () => {
    const written = locked || files.reading() || draft.attachments.length || editor.value().body_text.trim() || draft.subject.trim();
    if (written && !(await confirmDialog('Discard draft?', 'This draft will be deleted.', 'Discard', true))) return;
    if (sending) return;
    // Nothing more can be typed or sent while it goes. Another message may
    // have closed it behind the question; it's still discarded.
    sending = true;
    if (!closed) freeze();
    // A save still on its way must not bring it back.
    forget();
    saver.stop();
    // Undo brings back a file still being read too, unless it takes too long.
    if (files.reading()) await Promise.race([files.settled(), new Promise((r) => window.setTimeout(r, DISCARD_WAIT_MS))]);
    const missing = files.reading();
    await saver.settled();
    const d = collect();
    const { title, source } = opts;
    let done = true;
    if (locked && source) done = await discardOriginal(d, source, editDraft);
    else if (written || d.id || d.to.length || d.cc.length || d.bcc.length || d.attachments.length) {
      done = await discardDraft(d, (again) => openComposer(again, { title, unsaved: true, saveNow: true }), { missing });
    }
    close();
    if (done) return;
    // Never over another message opened meanwhile. A formatted one is still in Drafts as it was.
    if (!open) openComposer(d, { title, source, version, losesFormatting: locked, unsaved: !locked });
    else if (!locked) hold({ draft: d, title, source, version });
  };
  // Send awaits a save (and maybe a confirm) before closing; a second
  // Cmd+Enter or click in that time must not send another copy.
  let sending = false;
  /** Lets nothing in the composer be changed or pressed. Its parts are made
   *  inert, not the panel, or clicks would reach what's behind it; the panel
   *  takes the focus, so keys typed meanwhile aren't shortcuts. Returns the way back. */
  const freeze = () => {
    const focus = document.activeElement as HTMLElement | null;
    const inert = (on: boolean) => { for (const el of panel.children) (el as HTMLElement).inert = on; };
    inert(true);
    panel.tabIndex = -1;
    panel.focus();
    return () => {
      if (closed) return;
      inert(false);
      const { activeElement } = document;
      panel.removeAttribute('tabindex');
      // Unless they've moved on to something else.
      if (activeElement && activeElement !== panel && activeElement !== document.body) return;
      if (focus && focus !== editor.view.dom && panel.contains(focus)) focus.focus();
      else editor.view.focus();
    };
  };
  const send = async () => {
    if (sending) return;
    sending = true;
    let thaw = () => {};
    try {
      if (locked && !(await convert())) return;
      thaw = freeze();
      // A file dropped just before Send goes with it. If it can't, don't
      // send without it.
      if (files.reading() && !(await files.settled())) return;
      if (closed) return;
      const checked = collect();
      if (!checked.to.length && !checked.cc.length && !checked.bcc.length) {
        toast('Add at least one recipient.', { kind: 'error' });
        return;
      }
      if (!checked.subject.trim() && !(await confirmDialog('Send without a subject?', 'This message has no subject.', 'Send'))) return;
      await saver.save();
      // Another message may have closed it meanwhile, which saves it too.
      await saver.settled();
      const notSaved = saver.dirty();
      // To the addresses that were checked, whatever changed since.
      const d = { ...collect(), to: checked.to, cc: checked.cc, bcc: checked.bcc };
      forget();
      close();
      const { title, source } = opts;
      sendWithUndo(d, (separate) => openComposer(d, separate ? { title, unsaved: true } : { title, source, version, unsaved: notSaved }), { source, version });
    } finally {
      sending = false;
      thaw();
    }
  };
  const onKey = (e: KeyboardEvent) => {
    if (sending && document.activeElement === panel) {
      e.stopPropagation();
      return;
    }
    if (imeKey(e)) return;
    // Only from the composer (or nowhere in particular): Cmd+Enter in another
    // text box, like the inline reply, belongs to that box.
    const focus = document.activeElement;
    const here = panel.contains(focus) || focus === document.body || focus === null;
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && here) {
      e.preventDefault();
      void send();
    } else if (e.key === 'Escape' && panel.contains(document.activeElement) && !document.querySelector('.menu')) {
      // An open menu or suggestion list closes first.
      e.preventDefault();
      void leave();
    }
  };
  document.addEventListener('keydown', onKey, true);

  /** A click in the empty space under a short message goes to its last line. */
  const belowText = (e: MouseEvent) => {
    if (e.target !== e.currentTarget) return;
    e.preventDefault();
    editor.pointAt(e.clientX, e.clientY);
    editor.view.focus();
  };

  const fields = h('div.composer-fields',
    h('label.field-row', h('span.field-label', 'From'), h('div.field-input', accountSelect)),
    h('div.field-row-wrap',
      addrField('To', to, (v) => { to = v; touch(); }),
      !showCc && h('button.link.small', { type: 'button', on: { click: (e: MouseEvent) => { ccRow.hidden = false; bccRow.hidden = false; (e.target as HTMLElement).remove(); } } }, 'Cc/Bcc')),
    ccRow,
    bccRow,
    h('label.field-row', h('span.field-label', 'Subject'), h('div.field-input', subject)));
  fields.inert = locked;

  const panel = h(
    'section.composer',
    { role: 'dialog', 'aria-label': opts.title ?? 'New message' },
    h('header.composer-head',
      h('h2', opts.title ?? (draft.in_reply_to ? 'Reply' : draft.forward_of ? 'Forward' : 'New message')),
      h('button.icon-btn', { 'aria-label': 'Close (keeps draft)', title: 'Close (keeps draft)', on: { click: () => void leave() } }, icon('close'))),
    formatted,
    fields,
    h('div.composer-scroll', { on: { mousedown: belowText } }, editor.view.dom, original.el),
    files.el,
    h('footer.composer-foot',
      h('button.primary', { on: { click: () => void send() }, title: 'Send (⌘↩)' }, icon('send', 16), 'Send'),
      h('button.icon-btn', { 'aria-label': 'Attach files', title: 'Attach files', on: { click: () => files.choose() } }, icon('paperclip')),
      h('button.icon-btn', { 'aria-label': 'Formatting', title: 'Formatting', on: { click: async (e: MouseEvent) => {
        const button = e.currentTarget as HTMLElement;
        if (await convert()) formatMenu(button, editor.view, () => files.choose(true));
      } } }, icon('format')),
      status,
      h('span.spacer'),
      h('button.icon-btn', { 'aria-label': 'Discard draft', title: 'Discard', on: { click: () => void discard() } }, icon('trash'))),
  );
  // Pictures dropped on the message go where they're dropped.
  dropZone(panel, 'Drop to add', (d, e) => {
    const inText = !!(e.target as Element | null)?.closest?.('.composer-scroll');
    if (inText && !locked) editor.pointAt(e.clientX, e.clientY);
    void files.add(d, inText);
  });
  document.body.appendChild(panel);
  open = {
    save: finish,
    dirty,
    has: (source, id) => opts.source === source || (!!id && draft.id === id),
    keep: () => {
      const kept = dirty() || draft.id !== null;
      const saved = holdUnlessSaved(finish(), () => (gone ? null : (held = { draft: collect(), title: opts.title, source: opts.source, version })));
      close();
      void saved.then((ok) => {
        // Another toast would replace the one about the file.
        if (gone || !kept || unreadable) return;
        if (ok) toast('Your other message was saved to Drafts.', { quiet: true });
        else toast('Couldn’t save your other message to Drafts. You can reopen it from the bar at the top.', { kind: 'error', ms: 7000 });
      });
    },
  };
  if (opts.saveNow) void saver.save();
  requestAnimationFrame(() => {
    if (closed) return;
    if (!to && !locked) (panel.querySelector('.field-input input') as HTMLInputElement | null)?.focus();
    else {
      // Below what's typed, unless quoted text follows it.
      if (draft.include_original) editor.toEnd();
      editor.view.focus();
    }
  });
  if (opts.dropped) void files.add(opts.dropped, true);
}
