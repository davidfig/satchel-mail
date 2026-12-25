# 0096. Bubbles show formatting

- **Status:** Accepted; how quoted history and forwards look changed by 0097
- **Date:** 2026-12-24

## Context
Bubbles (0019) showed a message's plain text. Bold was lost, a picture in the
text was only its name in brackets with no attachment to open, and the original
under a reply was plain too. Now that Satchel sends formatted mail (0094,
0095), your own messages looked as if the formatting had never been sent.

## Decision
- A bubble shows bold, italic, links, lists, quotes and pictures, the same
  kinds the composer writes. Colours, fonts and the rest are left out, so
  bubbles still look alike and follow the theme.
- The sender's HTML never goes on the page. The composer's reader
  (`editor/read.ts`) turns it into its own document, and `html-body.ts` makes
  the elements from that. Links get the same checks as in a card.
- "•••" opens the quoted history as it looked, in the same sandboxed frame
  cards use. It's made when first opened.
- Answers written between or below the quotes stay in view, and a short quote
  between two answers shows, since it's the question. This only works for
  clients that put each quote in a block (Gmail, Apple Mail, Thunderbird,
  Yahoo). Outlook doesn't, so history starts open, in any client, when the
  text above points to it ("below", "in red").
- The first message in a conversation starts with its history open, in bubbles
  and cards: nothing above it shows what it answers (you were added later, or
  the earlier mail is gone). Later messages stay folded, since theirs is above.
- What a forward passes on starts open. Outlook marks forwards like replies, so
  those are told by their subject ("FW:").
- A picture that's left out leaves its description and link, and a blocked one
  a way to the original, where images can be loaded.
- Mail with only plain text, HTML with nothing we can show, or very long HTML
  (300,000 characters without pictures; it could freeze the page) is drawn
  from its text as before. Designed mail is still a card.

Rejected: a sandboxed frame in every bubble. It can't shrink to its text, it
brings the sender's fonts and colours, and long threads would hold dozens.

## Consequences
- Bubbles follow the HTML version of a message, not its text version.
- Underline, strikethrough and colour don't show in a bubble; "Show original
  formatting" has them.
- In Outlook mail, answers typed inside the history stay folded if nothing above
  mentions them. The text view used to show them.
