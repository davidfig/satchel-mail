# 0095. A small formatting editor, built on ProseMirror

- **Status:** Accepted
- **Date:** 2026-12-24

## Context
The composer was a plain text box. That's simple, and right for most mail, but
there was no way to add a link, a list or a picture in the text, and drafts
formatted in other apps had to be flattened (0091).

## Decision
- The composer holds text with bold, italic, links, lists, quotes and
  pictures. No fonts, sizes, colours or tables.
- It still looks like a text box. Formatting is on shortcuts, on a bar that
  shows over selected text, and in one menu in the footer.
- HTML is sent only when the message has formatting, pictures or a formatted
  original (0094), and always with the same message as plain text. Plain
  messages go out exactly as before.
- It's built on ProseMirror (0003). Undo, selection, input methods and
  dictation in `contenteditable` differ by browser and are where home-made
  editors lose text. golemdocs' editor was the other candidate, but it's built
  for whole documents, and Satchel would have had to cut most of it away.
- The message is ProseMirror's document, never the page's HTML
  (`ui/src/views/mail/editor/`). HTML coming in, from a paste, a drop or a
  draft, is read by our own parser (`read.ts`) into the kinds above and
  anything else becomes plain text. HTML going out is written from the document
  (`write.ts`), so nothing else can get in. Links are limited to web and mail
  addresses.
- Each line is its own block (`<div>`), as Gmail writes them, so plain text
  comes back out with the same lines.
- Pictures (PNG, JPEG, GIF, WebP) dropped or pasted on the message go where
  they land, shown at most 640 pixels wide. The paperclip always attaches, and
  so does a drop anywhere else on the composer. Other files are attached.
- Drafts from other apps open with their formatting if it's all of these kinds
  (`satchel_mime::editable_draft`). Others still ask first (0091).
- AI agents still draft plain text only (0044).

## Consequences
- Eight ProseMirror packages, about 200 KB of the page before compression.
- A picture in the text is sent at full size, only shown smaller.
- The formatting kinds are listed in three places that must agree: the
  editor's `schema.ts`, `read.ts`, and `formatting.rs` in the core.
- The quick reply box stays plain text. Its button opens the same reply in the
  composer.
