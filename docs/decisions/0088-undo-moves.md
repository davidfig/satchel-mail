# 0088. Undo for delete, archive and move

- **Status:** Accepted
- **Date:** 2026-12-06

## Context
Deleting, archiving or moving a conversation showed a toast with no way back,
and ⌘Z did nothing, unlike Apple Mail. The UI can't undo a move by itself:
the core also moves each message's other copies (`Engine::with_copies`), and
label accounts (Gmail) and folder accounts undo differently.

## Decision
- `Move`, `Archive` and `Trash` return `{ok, undo}`: a `Placement` (message id
  and the mailboxes it was in) for every message they touched, copies included.
- A new `Restore { placements }` command puts each message back in exactly
  those mailboxes: one move per target folder on folder accounts, one label
  change per (add, remove) pair on label accounts. Messages already in place,
  or deleted for good since, are skipped. It isn't open to agents.
- The UI keeps a stack of undoable actions (`ui/src/lib/undo.ts`). Each shows a
  toast with an Undo button; ⌘Z (Ctrl+Z) undoes the newest, except in a text
  field, which keeps its own undo. Undoing puts the cursor back on the
  conversation and reopens it if it was open. Mark all read uses the same stack.
- Deleting from Trash is permanent, so it offers no undo.

## Consequences
Undo is a second command run later, not a rollback: if the first move has not
reached the server yet, the queued ops run in order and the message ends up
back where it was. A label the user added between the action and the undo is
taken off again. Spam and block aren't undoable yet, since they also change
sender rules.
