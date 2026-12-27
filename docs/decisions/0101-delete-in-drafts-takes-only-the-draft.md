# 0101. Delete in Drafts takes only the draft

- **Status:** Accepted
- **Date:** 2026-12-27

## Context
Lists show conversations, and Delete acts on every message in one. In Drafts
that meant deleting an unfinished reply also moved the mail it answered to
Trash. There a row stands for the draft; the rest is only its context.

## Decision
- **In a Drafts folder, Delete moves only the conversation's drafts to
  Trash.** That covers the combined Drafts and an account's own, and every
  way to delete there. Undo brings the drafts back. Everywhere else, searches
  and smart folders included, Delete still takes the whole conversation.
- **The core picks the drafts** (`TrashDrafts`, by conversation), not the UI.
  The UI sees one copy of messages that share a Message-ID, so a draft left
  over after sending can be hidden behind the sent message.
- **Copies stay**, unlike with `Trash`: that sent message is one.
- **It never deletes for good.** Drafts already in Trash are skipped. Deleting
  the conversation afterwards doesn't either: a draft in Trash goes for good
  only when everything deleted with it is in Trash too, on every account (it
  was so only on Gmail).

## Consequences
- A conversation with two drafts loses both, as they share one row.
- The deleted draft still shows inside its conversation, as other mail in
  Trash does.
- In Trash, Delete still acts on the row's whole conversation: on a draft whose
  conversation is elsewhere, that moves the conversation to Trash (with Undo)
  and leaves the draft there. Deleting again, or Empty Trash, deletes it.
- On IMAP the core knows a draft in Trash by its `\Draft` flag. One from an app
  that doesn't set it can still be deleted for good along with its conversation.
- Other actions in Drafts (Archive, Move, Spam) still take the conversation.
