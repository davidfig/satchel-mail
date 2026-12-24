// Message composer (new, reply, forward, AI-proposed drafts).

import { api } from '../../api';
import { h, icon } from '../../lib/dom';
import { type Dropped, dropZone } from '../../lib/drop';
import { formatAddress, humanSize, parseAddresses } from '../../lib/format';
import { confirmDialog, errorToast, toast } from '../../lib/ui';
import { store } from '../../state';
import type { Draft, OutgoingAttachment } from '../../types';
import { addrField } from './address-field';

const UNDO_SECONDS = 5;
const MAX_FILE_MB = 25;

/** The open composer. `keep` saves its draft, closes it, and says whether
 *  there was a draft to keep; `save` saves it with any files still being read. */
let open: { keep: () => boolean; save: () => Promise<boolean> } | null = null;
/** Sends waiting out their undo window: they live only in memory until then. */
let waiting = 0;

/** Why the app shouldn't restart now, for updating by itself: a message being written or about to send. */
export function composing(): string | null {
  return open ? 'composer open' : waiting ? 'send waiting' : null;
}

async function fileToAttachment(f: File): Promise<OutgoingAttachment> {
  const buf = new Uint8Array(await f.arrayBuffer());
  let bin = '';
  for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
  return { filename: f.name, mime_type: f.type || 'application/octet-stream', data_base64: btoa(bin) };
}

/** Sends after a short undo window, counting down, with Send now to skip the wait;
 *  `restore` reopens the message for editing on undo or failure. */
export function sendWithUndo(d: Draft, restore: () => void) {
  let left = UNDO_SECONDS;
  let settled = false;
  const message = () => `Sending in ${left} second${left === 1 ? '' : 's'}…`;
  waiting++;
  const settle = () => {
    if (settled) return false;
    settled = true;
    waiting--;
    clearInterval(tick);
    clearTimeout(timer);
    return true;
  };
  const send = async () => {
    if (!settle()) return;
    try {
      await api.send(d);
      toast('Sent', { kind: 'success' });
    } catch (e) {
      errorToast(e);
      restore();
    }
  };
  const shown = toast(message(), {
    ms: UNDO_SECONDS * 1000,
    action: [
      { label: 'Send now', title: 'Send it without waiting', run: () => void send() },
      { label: 'Undo', title: 'Don’t send; reopen the message', run: () => settle() && restore() },
    ],
  });
  const tick = window.setInterval(() => {
    if (--left > 0) shown.setMessage(message());
  }, 1000);
  const timer = window.setTimeout(() => void send(), UNDO_SECONDS * 1000);
}

/** Open a message from Drafts in the composer, to finish and send it. */
export async function editDraft(messageId: string) {
  try {
    // It may be the draft already open: read it with its latest changes.
    if (open && !(await open.save())) {
      toast('Couldn’t save the message you’re writing, so the draft wasn’t opened.', { kind: 'error', ms: 7000 });
      return;
    }
    const { loses_formatting, ...draft } = await api.editDraft(messageId);
    openComposer(draft, { title: 'Draft', losesFormatting: loses_formatting });
  } catch (e) {
    errorToast(e);
  }
}

export function openComposer(initial: Partial<Draft> & { account_id?: string }, opts: {
  title?: string;
  /** The original has formatting this can't keep: read-only until converted (0091). */
  losesFormatting?: boolean;
  /** What it opens with isn't saved anywhere yet, so closing it must save. */
  unsaved?: boolean;
  /** Files to attach once it's open. */
  dropped?: Dropped;
} = {}) {
  // Another composer (a reply, a mailto link) saves this one's draft first.
  if (open?.keep()) toast('Your other message was saved to Drafts.');
  const accounts = store.state.accounts;
  if (!accounts.length) {
    toast('Add an account in Settings first.', { kind: 'error' });
    return;
  }
  const draft: Draft = {
    id: initial.id ?? null,
    account_id: initial.account_id ?? accounts[0].id,
    from: initial.from ?? null,
    to: initial.to ?? [],
    cc: initial.cc ?? [],
    bcc: initial.bcc ?? [],
    subject: initial.subject ?? '',
    body_text: initial.body_text ?? '',
    body_html: null,
    in_reply_to: initial.in_reply_to ?? null,
    forward_of: initial.forward_of ?? null,
    // Its own list: the caller may keep the draft it passed (the reply box does).
    attachments: [...(initial.attachments ?? [])],
  };
  let to = draft.to.map(formatAddress).join(', ');
  let cc = draft.cc.map(formatAddress).join(', ');
  let bcc = draft.bcc.map(formatAddress).join(', ');
  let dirty = !!opts.unsaved;
  let discarded = false;
  /** The last save failed: autosave waits for a change before trying again. */
  let saveFailed = false;
  let saving: Promise<boolean> | null = null;
  /** Files still being read, and how many couldn't be. */
  let reading: Promise<void> | null = null;
  let unreadable = 0;
  let locked = !!opts.losesFormatting;
  let closed = false;

  const collect = (): Draft => ({ ...draft, to: parseAddresses(to), cc: parseAddresses(cc), bcc: parseAddresses(bcc) });

  /** Whether everything is saved. What couldn't be stays unsaved, to try again. */
  const save = async (): Promise<boolean> => {
    // One save at a time: a second one before the first returns the draft's
    // id would create another draft.
    while (saving) await saving;
    if (!dirty || discarded) return true;
    dirty = false;
    saving = (async () => {
      try {
        const r = await api.saveDraft(collect());
        draft.id = r.draft_id;
        saveFailed = false;
        status.textContent = 'Draft saved';
        return true;
      } catch (e) {
        dirty = saveFailed = true;
        status.textContent = 'Could not save draft';
        console.warn(e);
        return false;
      } finally {
        saving = null;
      }
    })();
    return saving;
  };
  const autosave = window.setInterval(() => void (saveFailed || save()), 4000);
  const touch = () => {
    dirty = true;
    saveFailed = false;
    status.textContent = '';
  };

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
  const body = h('textarea.body', {
    'aria-label': 'Message',
    spellcheck: true,
    on: { input: () => { draft.body_text = body.value; touch(); } },
  });
  body.value = draft.body_text;
  const showCc = cc || bcc;
  const ccRow = addrField('Cc', cc, (v) => { cc = v; touch(); });
  const bccRow = addrField('Bcc', bcc, (v) => { bcc = v; touch(); });
  if (!showCc) {
    ccRow.hidden = true;
    bccRow.hidden = true;
  }
  const attachList = h('div.attach-list');
  const renderAttachments = () =>
    attachList.replaceChildren(
      ...draft.attachments.map((a) =>
        h('span.chip', icon('paperclip', 14), `${a.filename} (${humanSize(Math.round((a.data_base64.length * 3) / 4))})`,
          h('button.icon-btn', { title: `Remove ${a.filename}`, on: { click: () => void removeFile(a) } }, icon('close', 12))),
      ),
    );
  renderAttachments();
  const removeFile = async (a: OutgoingAttachment) => {
    if (!(await convert())) return;
    draft.attachments = draft.attachments.filter((x) => x !== a);
    touch();
    renderAttachments();
  };
  const addFiles = async ({ files, folders }: Dropped) => {
    // No await unless it's needed: Close or Send may come right behind.
    if (locked && (!(await convert()) || closed)) return;
    const large = files.filter((f) => f.size > MAX_FILE_MB * 1024 * 1024);
    // One message for all of them: a second toast would replace the first.
    const refused = [
      large.length && `${large.map((f) => f.name).join(', ')}: larger than ${MAX_FILE_MB} MB.`,
      folders.length && `${folders.join(', ')}: folders can’t be attached. Zip ${folders.length > 1 ? 'them' : 'it'} first.`,
    ].filter(Boolean);
    if (refused.length) toast(refused.join(' '), { kind: 'error', ms: 7000 });
    const ok = files.filter((f) => !large.includes(f));
    if (!ok.length) return;
    const before = reading;
    const job = (async () => {
      await before;
      const failed: string[] = [];
      for (const f of ok) {
        status.textContent = `Attaching ${f.name}…`;
        try {
          const a = await fileToAttachment(f);
          // Read after the wait: removing a file meanwhile replaces the list.
          draft.attachments.push(a);
          touch();
          renderAttachments();
        } catch (e) {
          console.warn(e);
          failed.push(f.name);
        }
      }
      status.textContent = '';
      unreadable += failed.length;
      if (failed.length) toast(`Couldn’t read ${failed.join(', ')}, so it isn’t attached.`, { kind: 'error', ms: 7000 });
    })();
    reading = job;
    await job;
    if (reading === job) reading = null;
  };
  /** Waits for files being read; false if one of them couldn't be. */
  const filesRead = async () => {
    const before = unreadable;
    while (reading) await reading;
    return unreadable === before;
  };
  const fileInput = h('input', { type: 'file', multiple: true, hidden: true });
  fileInput.addEventListener('change', () => {
    const files = [...(fileInput.files ?? [])];
    fileInput.value = '';
    void addFiles({ files, folders: [] });
  });
  const status = h('span.muted.small');

  // Read-only until converted, so there are never edits that can't be saved.
  const formatted = locked
    ? h('div.banner.warn.composer-formatted', { role: 'status' },
        h('span.grow', 'This draft has formatting or pictures Satchel can’t edit. Converting it keeps only the text and attachments; your next change then replaces the original.'),
        h('button', { title: 'Edit this draft as plain text', on: { click: () => { unlock(); body.focus(); } } }, 'Convert to plain text'))
    : null;
  const unlock = () => {
    locked = false;
    formatted?.remove();
    fields.inert = false;
    body.readOnly = false;
  };
  /** Asks before something that needs a formatted draft converted; true if it can go ahead. */
  const convert = async () => {
    if (!locked) return true;
    if (!(await confirmDialog('Convert to plain text?', 'This draft has formatting or pictures Satchel can’t keep. Only its text and attachments stay.', 'Convert'))) return false;
    unlock();
    return true;
  };

  const close = () => {
    if (closed) return;
    closed = true;
    clearInterval(autosave);
    panel.remove();
    document.removeEventListener('keydown', onKey, true);
    open = null;
  };
  /** Saves what's there, files still being read included. */
  const finish = async () => {
    if (reading) await filesRead();
    return save();
  };
  /** Closes it once it's saved; stays open if it can't be. */
  const leave = async () => {
    do {
      if (!(await finish())) {
        toast('Couldn’t save this draft, so it’s still open.', { kind: 'error', ms: 7000 });
        return;
      }
      // Typing or dropping more while it saved needs another go.
    } while ((dirty || reading) && !discarded);
    close();
  };
  const discard = async () => {
    if ((locked || reading || draft.attachments.length || draft.body_text.trim() || draft.subject.trim()) && !(await confirmDialog('Discard draft?', 'This draft will be deleted.', 'Discard', true))) return;
    // A save or file still on its way must not bring it back.
    discarded = true;
    clearInterval(autosave);
    if (saving) await saving;
    if (draft.id) await api.deleteDraft(draft.id).catch(() => {});
    close();
  };
  // Send awaits a save (and maybe a confirm) before closing; a second
  // Cmd+Enter or click in that time must not send another copy.
  let sending = false;
  const send = async () => {
    if (sending) return;
    sending = true;
    try {
      if (!(await convert())) return;
      // A file dropped just before Send goes with it. If it can't, don't
      // send without it.
      if (reading && !(await filesRead())) return;
      if (closed) return;
      const d = collect();
      if (!d.to.length && !d.cc.length && !d.bcc.length) {
        toast('Add at least one recipient.', { kind: 'error' });
        return;
      }
      if (!d.subject.trim() && !(await confirmDialog('Send without a subject?', 'This message has no subject.', 'Send'))) return;
      await saving;
      if (dirty) await save();
      d.id = draft.id;
      const unsaved = dirty;
      close();
      sendWithUndo(d, () => openComposer(d, { title: opts.title, unsaved }));
    } finally {
      sending = false;
    }
  };
  const onKey = (e: KeyboardEvent) => {
    // Only from the composer (or nowhere in particular): Cmd+Enter in another
    // text box, like the inline reply, belongs to that box.
    const focus = document.activeElement;
    const here = panel.contains(focus) || focus === document.body || focus === null;
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && here) {
      e.preventDefault();
      void send();
    } else if (e.key === 'Escape' && panel.contains(document.activeElement)) {
      e.preventDefault();
      void leave();
    }
  };
  document.addEventListener('keydown', onKey, true);

  const fields = h('div.composer-fields',
    h('label.field-row', h('span.field-label', 'From'), h('div.field-input', accountSelect)),
    h('div.field-row-wrap',
      addrField('To', to, (v) => { to = v; touch(); }),
      !showCc && h('button.link.small', { type: 'button', on: { click: (e: MouseEvent) => { ccRow.hidden = false; bccRow.hidden = false; (e.target as HTMLElement).remove(); } } }, 'Cc/Bcc')),
    ccRow,
    bccRow,
    h('label.field-row', h('span.field-label', 'Subject'), h('div.field-input', subject)));
  fields.inert = locked;
  body.readOnly = locked;

  const panel = h(
    'section.composer',
    { role: 'dialog', 'aria-label': opts.title ?? 'New message' },
    h('header.composer-head',
      h('h2', opts.title ?? (draft.in_reply_to ? 'Reply' : draft.forward_of ? 'Forward' : 'New message')),
      h('button.icon-btn', { 'aria-label': 'Close (keeps draft)', title: 'Close (keeps draft)', on: { click: () => void leave() } }, icon('close'))),
    formatted,
    fields,
    body,
    attachList,
    h('footer.composer-foot',
      h('button.primary', { on: { click: () => void send() }, title: 'Send (⌘↩)' }, icon('send', 16), 'Send'),
      h('button.icon-btn', { 'aria-label': 'Attach files', title: 'Attach files', on: { click: () => fileInput.click() } }, icon('paperclip')),
      fileInput,
      status,
      h('span.spacer'),
      h('button.icon-btn', { 'aria-label': 'Discard draft', title: 'Discard', on: { click: () => void discard() } }, icon('trash'))),
  );
  dropZone(panel, 'Drop to attach', (d) => void addFiles(d));
  document.body.appendChild(panel);
  open = {
    save: finish,
    keep: () => {
      const kept = dirty || reading !== null || draft.id !== null;
      void finish().then((ok) => {
        if (ok) return;
        toast('Couldn’t save your other message to Drafts.', {
          kind: 'error',
          persist: true,
          action: { label: 'Reopen', title: 'Open it again', run: () => openComposer(collect(), { title: opts.title, unsaved: true }) },
        });
      });
      close();
      return kept;
    },
  };
  requestAnimationFrame(() => {
    if (!to && !locked) (panel.querySelector('.field-input input') as HTMLInputElement | null)?.focus();
    else {
      body.focus();
      body.setSelectionRange(0, 0);
      body.scrollTop = 0;
    }
  });
  if (opts.dropped) void addFiles(opts.dropped);
}
