# 0089. Agents see what a forward forwards

- **Status:** Accepted
- **Date:** 2026-12-09

## Context

`thread.md` in the AI folder, and MCP's `get_thread`, show each message
without its quoted history (0075): a reply's quote repeats a message the
thread already shows. `strip_quotes` cut at Outlook's divider and
`From:/Sent:` block, Gmail's "Forwarded message" line and the like, so a
forward lost the very thing it was sent for. A forwarded artist biography
from Outlook came through as "Bio for Artist" and nothing else, and the
folder keeps no `.eml` for an agent to fall back on.

## Decision

`satchel_mime::strip_history(text, subject)` replaces `strip_quotes` for
both agent doors:

- Gmail's and Thunderbird's "Forwarded message" line and Apple Mail's
  "Begin forwarded message:" always start a forwarded part.
- Outlook marks replies and forwards the same way (a rule, then
  `From:/Sent:/To:/Subject:`, or `-----Original Message-----`), so those
  start a forwarded part only when the subject's first prefix is a forward
  (`Fwd:`, `Fw:`, `WG:`, `TR:`, `RV:`). "Re: Fwd: x" is a reply.
- Whatever comes first decides: a quote that starts with "On X wrote:", or
  an Outlook block in a reply, is stripped as before, along with anything
  below it, forwards included.
- The forwarded part is kept whole, under a
  `---------- Forwarded message ----------` label, with its From/Date/
  Subject lines; the client's own divider goes, and one level of `> ` when
  the whole part is quoted that way. The forwarder's own note stays above.
- Every AI folder thread is rewritten once (`ai_folder_text` = `agent-v2`).

A forward has no earlier message in the thread to repeat, so this is the
rule rather than comparing against the thread's other messages.

## Consequences

- Forwards cost more to read, which is the point. A forward of a long
  conversation brings all of it.
- Snippets are unchanged: a forward with a note of its own still previews
  the note; one without already previews the forwarded text.
- The app's own reading view was never affected.
