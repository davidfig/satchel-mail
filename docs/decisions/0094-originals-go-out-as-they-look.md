# 0094. Replies and forwards keep the original as it looks

- **Status:** Accepted
- **Date:** 2026-12-24

## Context
A reply or forward put the original in the message as quoted plain text. A
designed email lost its layout, tables and pictures, and forwarded pictures
arrived as loose files (0093). The composer didn't show what files a forward
carried either.

## Decision
- A draft can carry its original by reference: `Draft.include_original`, with
  `in_reply_to` or `forward_of` saying which. `body_text` and `body_html` hold
  only what was typed. The core adds the original when it builds the message
  (`core/src/mail/original.rs`), so a draft never holds email HTML that came
  back through the page.
- The original's HTML goes through the reader's sanitizer, and must not be able
  to restyle or cover what was typed above it. Its `<style>` rules are limited
  to a class around it, declarations that move things (`position`, transforms,
  upward margins) go, and so do at-rules other than `@media` and `@supports`
  (`mime/src/css.rs`). A box around the quote, out of reach of its CSS, clips
  the rest.
- Pictures it shows travel with it under new Content-IDs. Pictures on the web
  stay links, and the composer says when they aren't shown here. The
  reader's own setting decides that.
- An original without formatting goes out as quoted plain text, as before,
  even when what's typed has some. A message's text and HTML versions can say
  different things, so only the one the composer showed is sent, and the plain
  part of a formatted one is made from its HTML, without what's hidden in it.
- A reply may quote mail from another of the user's accounts, since From can be
  changed while writing. A forward still can't.
- The composer shows the original under the text, in the same sandboxed frame
  as the reader. "Edit as text" moves it into the text, to answer between its
  lines; "Remove" leaves it out.
- A forward's files are listed with the draft's own, and each can be removed
  (`leave_out`). Pictures the original shows in place aren't listed, unless it
  goes out as text or not at all; then they're files.
- Forwards don't use Gmail's `gmail_quote` class: Gmail folds it, and the
  original is the point of a forward. Replies do, so they fold.
- If the original can't be read (deleted, or not downloaded and offline),
  sending fails and says so, as in 0093. The server's copy of the draft is
  saved without it.
- Agents don't get any of this. Their drafts have these fields cleared, and
  the MCP reply tool still writes quoted text, so Review shows all of what's
  sent.

## Consequences
- Every autosave uploads the draft's server copy with the original and its
  pictures in it, as forwards with files already did.
- Text hidden by a style sheet, not a `style` attribute, is still in the plain
  part.
- The sender sees the original as the reader would show it. What other apps
  do with its CSS is up to them, as with any forwarded email.
- A draft reopened on another computer comes from the server's copy, where the
  original is part of the text. A designed one then asks before converting
  (0091).
- Changes 0093: a forward shows its pictures in place, instead of carrying
  them as files.
