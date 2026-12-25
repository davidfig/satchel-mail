# 0100. Opening a draft that's waiting to be sent stops the send

- **Status:** Accepted
- **Date:** 2026-12-25

## Context
Send waits five seconds so it can be undone. The draft stays in Drafts
meanwhile, so it could be opened and changed there. Undo, or a failed send,
then opened the older text over the newer, and the next autosave replaced it.
If neither happened, the older text went out and the newer was deleted with
the draft.

## Decision
In one window, a message waiting to be sent has one version. Opening it from
Drafts stops the send, as Undo does, opens the version that was being sent,
and says it wasn't sent.

- **A send waits for a draft that's still opening**, as it may be the same
  one. It says it's waiting and can still be undone. Ten seconds after the
  draft began to load, the message isn't sent: it opens again, and a notice
  names it and says why. If two were waiting, the notice says which one is
  open; the other is in Drafts, or in the bar for unsaved messages. Opening
  something else instead of the slow draft lets the sends go, and a draft that
  has already been loading for ten seconds doesn't hold any.
- **Opened once it's being handed to the core**, it opens again only if that
  fails, and the reason shows at once. The exception is a draft whose message
  in Drafts has changed its id since: which draft it is shows only once it has
  loaded, so if the send finishes first, the draft can still open.
- **The core sends only the version the window knows.** Saving or opening a
  draft returns a hash of what's stored, and Send passes it back. If the
  stored draft differs or is gone (another window changed, discarded or sent
  it, say), the core refuses, and this window's text opens as a separate
  draft. The core can't tell those apart, so the notice names all three. A hash
  rather than the time of the save, as two saves can share a millisecond.
- **A draft changed after its send was queued** (while offline, say) is kept
  when that send completes, and uploaded again. The version sent is the one
  the draft had when Send was pressed.

Rejected: keeping both versions and asking on Undo (a choice between two texts
nobody meant to have); sending the newer text (it may be half written);
refusing to open the draft until it's sent.

## Consequences
- Looking at a draft within five seconds of pressing Send means pressing Send
  again. Not sending is the mistake that can be put right.
- Text typed in another window and not saved yet isn't noticed, so the send
  goes. That text becomes a draft when it's saved.
- Quitting during the five seconds still means the message isn't sent, without
  saying so. An inline reply that was never in Drafts is lost, as before.
