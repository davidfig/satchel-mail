// Printing a PDF from the web version, through the browser's own PDF viewer.

/** How long the frame stays once print() returns: where that doesn't wait for the dialog, nothing says when it closes. */
const KEEP = 5 * 60_000;
let last: (() => void) | null = null;

/** Opens the browser's print dialog for a PDF, in a frame nobody sees.
 *  `onRefused` is called if the browser won't show it there: Safari won't,
 *  since Satchel's page (and so its blobs) may not be framed (server.rs). */
export function printPdf(pdf: ArrayBuffer, onRefused: () => void) {
  last?.();
  // The type is ours: whatever the bytes are, the browser takes them for a PDF and runs nothing.
  const url = URL.createObjectURL(new Blob([pdf], { type: 'application/pdf' }));
  const frame = document.createElement('iframe');
  frame.className = 'print-frame';
  frame.setAttribute('aria-hidden', 'true');
  frame.tabIndex = -1;
  const remove = () => {
    frame.remove();
    URL.revokeObjectURL(url);
    if (last === remove) last = null;
  };
  last = remove;
  frame.addEventListener('load', () => {
    try {
      // An error page isn't ours to read, and throws.
      if (frame.contentWindow?.location.href !== url) throw new Error('refused');
      frame.contentWindow.print();
      window.setTimeout(remove, KEEP);
    } catch {
      remove();
      onRefused();
    }
  }, { once: true });
  frame.src = url;
  document.body.append(frame);
}
