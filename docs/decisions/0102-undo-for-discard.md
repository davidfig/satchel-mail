# 0102. Undo for Discard

- **Status:** Accepted
- **Date:** 2027-01-01

## Context
Discarding an open draft deleted it with no way back, while deleting the same
draft from the list could be undone (0088). By the time Undo is pressed, the
saved draft, its server copy and its attachments are gone.

## Decision
- **Undo reopens what was on screen, as a new draft.** The composer already
  holds all of it, attachments included, so it's kept in memory with the Undo
  entry. It gets a new id: the old one's delete may still be on its way to the
  server, and would take a draft saved under the same id with it (0099).
- **A draft the composer can't edit goes to Trash instead** (0091). What's open
  is only its text, so reopening that would lose its formatting. Undo moves the
  original back and opens it. `TrashDraft` takes that one message: not its
  copies, as one can be the sent message, and not other drafts in the
  conversation, as `TrashDrafts` would (0101).
- **The confirm stays.** Undo is lost when the app quits or after 20 more
  undoable actions.
- **If the delete fails, the draft opens again,** with what was typed.
- **A local draft follows its copy when that moves.** A move on IMAP gives the
  copy a new UID. Undo reopens the original before the move back has run, so
  without this, saving or sending it would leave the original behind. It stops
  following once the draft is discarded, so retrying a failed delete can't
  reach a copy the user has since filed elsewhere.

Rejected: moving every discarded draft to Trash. One that was never uploaded
has no message to move, and Trash would fill with unfinished mail.

## Consequences
- A draft discarded and brought back has a new server copy. It's saved as it
  opens, but the Drafts list shows it only once the server has it.
- A formatted draft that was converted to plain text and then discarded comes
  back as plain text.
- Discarding a formatted draft leaves it in Trash. Before, it was deleted. It
  still is, with no Undo, on an account with no Trash folder.
- A file that takes more than a few seconds to read isn't brought back, and the
  message says so.
