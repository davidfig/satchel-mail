# 0093. One rule for what counts as an attachment

- **Status:** Accepted; 0094 shows a forward's pictures in place instead of carrying them as files
- **Date:** 2026-12-24

## Context
Apple Mail and others mark the files they attach "inline". The reader, the
paperclip, `has:attachment`, forwarding, and the check that stops an agent
forwarding files without permission all skipped anything marked that way. A
PDF sent like that couldn't be seen at all, and forwarding dropped it without
a word. Search by kind and the AI folder had a better rule (0077), but it was
written twice, and it still hid a picture the message never shows.

## Decision
- `Attachment.inline` now means "part of the message as shown", and `parse`
  (`crates/mime/src/parse.rs`) decides it. It's true only for:
  - a picture marked inline, or with a Content-ID and no name, that the HTML
    shows in place (`pictures.rs`). Of two pictures with one Content-ID,
    that's the first. Where the sanitizer might drop a picture (after
    `<svg>` or an unknown element, say) it's listed, so it may be both shown and
    listed but never neither. Asking the sanitizer itself would be exact, but
    it takes over a minute on 1 MB of HTML nested deeply on purpose, and
    every message synced is parsed.
  - Gmail's AMP version of the message, unless marked "attachment".
- Everything else is an attachment. Every user of the list checks only
  `!inline`: reader, viewer, paperclip, `has:` and `filename:` search,
  forwarding, the agent check, the AI folder, and drafts from other apps.
- Migration 12 corrects stored lists from their type and Content-ID, as 0077
  did. Whether a picture is shown takes the message itself, so a background
  pass (`engine/reread.rs`), once per database, rereads the stored copies
  that have an inline part. Nothing is downloaded.
- Forwards are plain text and can't show a picture in place, so they carry
  those as files too (`Attachment::forwarded`): everything but the AMP
  version. The agent check counts what a forward carries.
- An agent without attachment permission can't forward a message that has no
  stored copy, since its files aren't known until it's downloaded.
- Sending a forward downloads the message first if its files aren't stored,
  and fails if it can't, or if the original was deleted, instead of going out
  without them. The server's copy of a forward draft gets them
  too, but is saved without them if they can't be downloaded, so it doesn't
  hold up other changes.
- The migration and the pass give a corrected message a new version, so a
  proposal to forward it that was already waiting goes out of date instead of
  sending a file nobody was told about.

## Consequences
- `has:attachment` and `has:pdf` agree, which 0077 left for later.
- A photo with no place in the text shows as an attachment.
- A picture in a message with no stored copy stays hidden until it's opened.
- Signature logos arrive as small files on a forward. Leaving some out by size
  would silently lose a photo now and then.
- A forward saved as a draft or proposed before this can carry files and
  pictures it used to skip, and the composer doesn't list what a forward
  carries.
- A picture marked "attachment" is listed even when the HTML also shows it.
