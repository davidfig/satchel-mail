# 0103. PDFs in golemdocs' viewer

- **Status:** Accepted
- **Date:** 2027-01-01
- **Partly supersedes:** [0054](0054-attachment-viewer.md) and [0062](0062-golemdocs-viewer.md) (which viewer shows PDFs)

## Context
PDFs were shown by the platform's viewer, which can't be put in a sandbox, and
in Chromium a link clicked in one replaced Satchel's tab without asking. 0062
left them there until golemdocs' viewer could search a PDF. It now can, asks
for a locked PDF's password in Chromium too, and has a Print button for a host
that asks for one.

## Decision
- **PDFs are a `document`** like Word files: drawn by golemdocs in the frame
  sandboxed to `allow-scripts`, with links going through Satchel's
  ask-before-opening dialog. Nothing shows a PDF in the platform viewer.
- **No falling back** to the platform viewer for a PDF golemdocs can't open: a
  sender could make one that fails on purpose. It gets the usual panel with
  Open and Save.
- **Print** is offered for PDFs only. Printing other kinds needs golemdocs'
  font programs, about 7 MB more.
  - **Web:** the frame sends the PDF (unlocked, if it was opened with a
    password), and Satchel prints it from a hidden frame (`lib/print.ts`). It's
    taken only if it has a PDF's header, and is always given the type `application/pdf`. Safari refuses
    that frame, because `frame-ancestors 'none'` holds for blobs too, so there
    the PDF is downloaded with a word on why. The same rule kept Safari from
    showing PDFs at all before this.
  - **Desktop:** the Mac web view can't print a PDF, so Print opens the original
    file in its own app, on every desktop platform.
  - **Only after a press** in the viewer (the browser's own record of one), and
    once in two seconds at most, so a frame gone bad can't keep opening dialogs
    or apps.

## Consequences
- A PDF looks the same on every platform and can't reach the app.
- **Needs golemdocs 1739aac6 or later,** the first with PDF search, `print` and
  the password fix in the embedded viewer.
- A PDF is as good as golemdocs' reader. A PDF form can't be filled in there,
  as it could in some platform viewers; Open still gives an app that can.
