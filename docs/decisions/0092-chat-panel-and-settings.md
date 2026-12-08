# 0092. The chat panel's shape: one aside, one adapter, and safe defaults

- **Status:** Proposed
- **Date:** 2026-12-09
- **Amends:** 0090 (the chat's own design record, still in draft)

## Context

0090 decides *what* the embedded chat may do. This record decides *how the
front end is built* around it, because those choices are hard to change once
T1–T5 land and the panel is in daily use:

- the chat could be a sidebar view (like Mail, Calendar, Review) or a panel
  beside the current view;
- the backend is still being written, so the front end must be able to run
  against mock data without absorbing a half-finished command shape;
- v1 is not streaming, but v1.1 will be, and the front end must not have to be
  rewritten for it;
- the safety note is a code constant (0090 §5), so the UI must not carry a
  copy of it that can drift.

## Decision

**The chat is a collapsible `<aside>` beside the view, not a sidebar view.**
It sits inside the main column, right of the view, so opening it narrows the
view rather than replacing it. Its width is `clamp(320px, 28vw, 440px)` with a
drag grip, saved in `localStorage` (`satchel.chatOpen`, `satchel.chatWidth`)
alongside the sidebar's own state (`app/location.ts`). The entry is a sparkle
button in the sidebar's nav and `mod+j`; the nav's five views are untouched, so
the `View` union, the palette and every view shortcut stay as they are.

**All backend calls go through `ui/src/views/chat/api.ts`.** Command names,
argument shapes, and the fields T1/T4 may not send yet (the hard caps, the
safety note, the write allow-list) live only there; the views see nothing but
`ui/src/types/chat.ts`. When the network lands, a changed field name is one
file's problem, and its tests cover the mapping in one place.

**`chat_send` is treated as non-streaming.** The panel appends the user's
message optimistically, shows a working state with a Stop button, and when the
command resolves it reloads the conversation from `get_chat_conversation` and
renders that. There is no SSE parsing, no delta state, and no event
subscription. T5 can add `chat_*` events later — the panel already reconciles
by message id, which is what a streaming reconciliation needs.

**The safety note and the hard caps are optional with fallbacks.** The settings
dialog shows whatever `ChatConfigView.safety_note` says, in a read-only block,
and falls back to a short line saying the note comes from the app. No full copy
of the note is written in the UI. The limit inputs validate against
`hard_limits`, falling back to 0090 §9's table; a value over a cap marks the
field and blocks the section's Save, so it is never sent at all.

**Dangerous capabilities are switches, and turning one on asks once.** `send`
and `settings_write` start off. The first time either is turned on, a
confirmation states plainly what the model can then do; cancelling leaves it
off. Resetting the chat's settings turns both back off.

## Consequences

- The chat needs no changes to `View`, the command palette, or any view's
  shortcut scope; it adds one global shortcut.
- A backend shape change is a change to `chat/api.ts` and its test, nothing
  else.
- When T5 ships streaming, `panel.ts` gains an event handler and keeps its
  reload-after-turn; nothing else moves.
- The UI can't drift from the backend's safety note, because it never holds a
  copy.
- The panel is hidden below 900px behind a drawer, so a phone-width window
  keeps a usable Mail view.
- `ui/src/lib/i18n.ts` exists for the chat's Chinese copy now; the UI-wide
  localization work in flight (main's uncommitted diff) has the same module
  name and the same `zh`/`isUiText` shape, so the two merge by extending one
  table.
