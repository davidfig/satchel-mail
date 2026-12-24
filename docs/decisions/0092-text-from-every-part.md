# 0092. A message's text comes from all its parts

- **Status:** Accepted
- **Date:** 2026-12-24

## Context
An email's own text can be split over several MIME parts. Apple Mail does it
around a file placed in the middle, and servers and mailing lists add banners
and footers as parts of their own. Satchel read only the first text part and
the first HTML part, so the rest was missing from the reader, previews,
search and the AI folder, with nothing to say so. Behind a banner, that could
be the whole message.

## Decision
- `parse` joins every body part in order (`crates/mime/src/bodies.rs`), for
  text and for HTML. When only some are HTML, the plain ones are shown in the
  HTML as preformatted, escaped text.
- Where a multipart/alternative offers several versions of the same kind,
  only the first with any text is used. If its plain version is blank, the
  text comes from its HTML. Named text files stay attachments.
- The joined HTML is sanitized as a whole, like any other.
- `Parsed::past_first` marks messages where that differs from reading only the
  first part. Once per database, a background pass
  (`engine/split_bodies.rs`) rereads every stored copy and has the preview,
  search entry and AI folder file redone for the marked ones, and for any
  whose stored preview differs from the new one. Nothing is
  downloaded again: stored copies always kept all the text parts. The pass
  works in batches and picks up where it stopped.

## Consequences
- Mailing-list footers and "external sender" banners now show.
- The file isn't shown in its place in the text; it's in the attachment list.
- Text that follows a quoted reply is still folded or left out with the quote.
- The first start after updating reads every stored copy once.
- HTML left open in one part (a comment, say) can affect the parts after it.
