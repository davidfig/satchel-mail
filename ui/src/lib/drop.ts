// Files dragged in from outside the app (0090): places that take them, and
// nothing happening anywhere else.

/** What was dropped. Folders can't be read as files, so they come as names. */
export interface Dropped {
  files: File[];
  folders: string[];
}

/** How long without a `dragover` means the drag left the window or ended.
 *  They repeat (at most 350 ms apart) while a drag is over the page;
 *  `dragleave` also fires between elements, and WebKit doesn't say which. */
const GONE_MS = 500;

type Take = (d: Dropped, e: DragEvent) => void;
const zones = new WeakMap<Element, Take>();
let over: Element | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;

/** Lets files be dropped on `el`, which shows `label` over itself meanwhile.
 *  `el` must be positioned. `take` also gets the event, for where in it they landed. */
export function dropZone(el: HTMLElement, label: string, take: Take) {
  el.dataset.drop = label;
  zones.set(el, take);
}

function highlight(zone: Element | null) {
  if (zone === over) return;
  over?.classList.remove('drop-over');
  zone?.classList.add('drop-over');
  over = zone;
}

function done() {
  clearTimeout(timer);
  highlight(null);
  document.body.classList.remove('file-drag');
}

function elementAt(e: Event): Element | null {
  const t = e.target as Node | null;
  return t instanceof Element ? t : (t?.parentElement ?? null);
}

function zoneAt(e: Event): Element | null {
  const el = elementAt(e)?.closest('[data-drop]') ?? null;
  return el && zones.has(el) ? el : null;
}

const hasFiles = (e: DragEvent) => !!e.dataTransfer && [...e.dataTransfer.types].includes('Files');
const takesText = (e: DragEvent) => !!elementAt(e)?.closest('input, textarea, [contenteditable="true"]');

/** The files and folders in a drop. Only readable during the `drop` event. */
export function dropped(dt: DataTransfer): Dropped {
  const out: Dropped = { files: [], folders: [] };
  const items = [...(dt.items ?? [])].filter((i) => i.kind === 'file');
  if (!items.length) return { files: [...dt.files], folders: [] };
  for (const item of items) {
    const entry = item.webkitGetAsEntry?.();
    if (entry?.isDirectory) out.folders.push(entry.name);
    else {
      const f = item.getAsFile();
      if (f) out.files.push(f);
    }
  }
  return out;
}

/** Handles every drag over the page, or a frame's document. Installed at
 *  startup: without it a file or link dropped anywhere would replace the app
 *  with itself. Frames need it for a drag that enters the window over one
 *  (WebKit runs no listeners in ours; the desktop host refuses to leave the app). */
export function installDrops(doc: Document = document) {
  const onOver = (e: DragEvent) => {
    if (!hasFiles(e)) {
      // Text still drops into text fields.
      if (takesText(e)) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'none';
      return;
    }
    e.preventDefault();
    const zone = zoneAt(e);
    e.dataTransfer!.dropEffect = zone ? 'copy' : 'none';
    highlight(zone);
    // Frames (a message, a PDF) would take the drag for themselves.
    document.body.classList.add('file-drag');
    clearTimeout(timer);
    timer = setTimeout(done, GONE_MS);
  };
  doc.addEventListener('dragenter', onOver, true);
  doc.addEventListener('dragover', onOver, true);
  doc.addEventListener('drop', (e) => {
    if (!hasFiles(e)) {
      if (!takesText(e)) e.preventDefault();
      return;
    }
    e.preventDefault();
    const zone = zoneAt(e);
    done();
    if (zone) zones.get(zone)!(dropped(e.dataTransfer!), e);
  }, true);
}
