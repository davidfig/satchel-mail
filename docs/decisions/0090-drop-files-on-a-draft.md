# 0090. Files dropped on a draft are attached

- **Status:** Accepted
- **Date:** 2026-12-24

## Context
Dragging a file onto a draft did nothing. The composer had no drop handling,
and on the desktop Tauri's own handler took every drop before the page saw it.
A page that ignores drops isn't safe either: the webview's default is to open
the dropped file or link in place of the app.

## Decision
- The main window sets `dragDropEnabled: false`, so the page gets ordinary
  HTML drag events on every platform and in the web version. Tauri's events
  were the alternative; they give the page file paths, which would then need a
  host command that reads any path.
- `ui/src/lib/drop.ts` handles every drag over the page. A view marks an
  element with `dropZone(el, label, take)`; files dropped anywhere else, and
  text or links dropped outside a text field, do nothing. Frames ignore the
  pointer while files are dragged, or they would take the drop.
- The composer is a drop zone. The inline reply box is too, but has no room
  for attachments, so the reply moves to the composer with the file.
- Dropped images are attached, not placed in the text: drafts are plain text.
  Folders are refused.
- Send and Close wait for files still being read. If one can't be read, Send
  stops rather than sending without it.
- `satchel serve` takes UI calls up to 100 MB (axum's default of 2 MB refused
  most attachments), and checks the session before reading the body. Agent
  calls keep the default.

## Consequences
Nothing in the UI can use Tauri's drag events while they're off. A new place
to drop files needs only `dropZone`.
