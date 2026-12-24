// The composer's files: ones being attached, and those a forward carries.

import { h, icon } from '../../lib/dom';
import type { Dropped } from '../../lib/drop';
import { humanSize } from '../../lib/format';
import { toast } from '../../lib/ui';
import type { Attachment, Draft, OutgoingAttachment } from '../../types';

const MAX_FILE_MB = 25;

async function fileToAttachment(f: File): Promise<OutgoingAttachment> {
  const buf = new Uint8Array(await f.arrayBuffer());
  let bin = '';
  for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
  return { filename: f.name, mime_type: f.type || 'application/octet-stream', data_base64: btoa(bin) };
}

export function composerFiles(draft: Draft, opts: {
  status: HTMLElement;
  /** The draft has something to save. */
  changed: () => void;
  /** Asks to convert a read-only draft first; false if it stays as it is. */
  unlock: () => Promise<boolean>;
  /** What a forward carries as files. */
  carried: () => Attachment[];
  /** Puts a picture in the text; false if it can't go there. */
  addPicture: (a: OutgoingAttachment) => Promise<boolean>;
}) {
  const { status } = opts;
  /** Files still being read, and how many couldn't be. */
  let reading: Promise<void> | null = null;
  let unreadable = 0;
  const el = h('div.attach-list');
  const chip = (name: string, size: number, remove: () => void) =>
    h('span.chip', icon('paperclip', 14), `${name} (${humanSize(size)})`,
      h('button.icon-btn', { title: `Remove ${name}`, on: { click: remove } }, icon('close', 12)));

  const render = () =>
    el.replaceChildren(
      ...opts.carried().filter((a) => !draft.leave_out?.includes(a.id)).map((a) =>
        chip(a.filename, a.size, () => void change(() => { draft.leave_out = [...(draft.leave_out ?? []), a.id]; }))),
      ...draft.attachments.map((a) =>
        chip(a.filename, Math.round((a.data_base64.length * 3) / 4), () => void change(() => { draft.attachments = draft.attachments.filter((x) => x !== a); }))),
    );
  const change = async (f: () => void) => {
    if (!(await opts.unlock())) return;
    f();
    opts.changed();
    render();
  };

  /** Attaches files. With `inText`, pictures go in the message instead. */
  const add = async ({ files, folders }: Dropped, inText = false) => {
    if (!(await opts.unlock())) return;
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
        status.textContent = `${inText ? 'Adding' : 'Attaching'} ${f.name}…`;
        try {
          const a = await fileToAttachment(f);
          if (inText && (await opts.addPicture(a))) continue;
          // Read after the wait: removing a file meanwhile replaces the list.
          draft.attachments.push(a);
          opts.changed();
          render();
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

  const picker = (accept?: string) => {
    const input = h('input', { type: 'file', multiple: true, hidden: true, accept });
    input.addEventListener('change', () => {
      const files = [...(input.files ?? [])];
      input.value = '';
      void add({ files, folders: [] }, !!accept);
    });
    return input;
  };
  const any = picker();
  const pictures = picker('image/png,image/jpeg,image/gif,image/webp');

  render();
  return {
    el: h('div', el, any, pictures),
    render,
    add,
    /** Opens the file picker; with `inText`, for pictures to put in the message. */
    choose: (inText = false) => (inText ? pictures : any).click(),
    reading: () => reading !== null,
    /** Waits for files being read; false if one of them couldn't be. */
    settled: async () => {
      const before = unreadable;
      while (reading) await reading;
      return unreadable === before;
    },
  };
}
