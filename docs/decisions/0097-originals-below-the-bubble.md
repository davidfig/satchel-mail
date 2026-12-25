# 0097. What was typed is a bubble, with the original below it

- **Status:** Accepted
- **Date:** 2026-12-25

## Context
Quoted history opened in a white frame inside the bubble (0096). When it starts
open, as in the first message of a conversation, the frame filled the bubble
and it no longer looked like one. A forward with a table was one big card, with
the note typed above it lost inside.

## Decision
- In a forward or a reply, the bubble holds only what was typed. The mail it
  passes on or answers is below, at full width, looking as it did. Plain text
  mail too, where a reply's original loses its ">".
- A forward's original always shows. A reply's shows in the first message of a
  conversation, where nothing above it says what it answers. In later ones it
  stays behind "•••", which opens it below the bubble. It starts open when the
  text points to answers in it ("below", "in red").
- A forward's files are with the original, a reply's in the bubble.
- Answers typed between or below the quotes stay in one bubble with them, so
  each is beside its question. Those quotes are drawn like the bubble around
  them, unless they're designed or the text points to answers in them, which
  may be told apart only by colour.
- With nothing typed, or a designed note, the message stays whole. So does one
  whose note can't be drawn (only a blocked picture).
- Satchel's own forwards have no marker, so they're told by their first line,
  unless the subject or the text above says it's in a reply's history.

Tried and rejected: drawing a reply's original in the bubble's own style. It
was still one bubble, and what was typed didn't stand out.

## Consequences
- A forward's files are all with the original, including any the sender added.
- Outlook's plain text replies don't mark their history, so they stay whole.
