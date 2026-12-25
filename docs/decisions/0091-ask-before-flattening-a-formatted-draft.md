# 0091. Ask before flattening a formatted draft

- **Status:** Accepted; since 0095 only drafts with formatting the composer can't edit ask; style blocks are read since 0098
- **Date:** 2026-12-24

## Context
The composer writes plain text. A draft started in Gmail or Apple Mail opened
as its text alone, and the first autosave replaced the server's copy, so its
formatting and pictures were lost without a word. Dropping a file on a draft
(0090) made that one gesture away.

## Decision
- `edit_draft` builds the draft with `satchel_mime::plain_draft`, which keeps
  all the text (mail apps split it around files placed in the middle) and every
  file except pictures the HTML shows.
- It also returns `loses_formatting`: there are such pictures, or HTML that
  says more than its text (`has_formatting`). Gmail and Apple Mail write every
  draft as HTML, so having an HTML part isn't enough; unknown elements count,
  which errs towards asking. Styles set by class in a `<style>` block aren't
  read, so formatting done only that way is missed.
- Such a draft opens read-only, with a notice and a "Convert to plain text"
  button. Sending it or attaching a file asks the same question first. Closing
  it unconverted leaves the original alone.

Read-only, rather than editable but unsaved, so there are never edits that
can't be kept.

## Consequences
Ends when the composer can write HTML; drafts too complex for it would still
need asking about.
