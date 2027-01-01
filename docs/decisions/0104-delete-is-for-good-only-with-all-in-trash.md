# 0104. Delete is for good only when everything is in Trash

- **Status:** Accepted
- **Date:** 2027-01-01

## Context
Delete acts on a whole conversation, and deleted for good each message that
was only in Trash. So when a reply came to a conversation already in Trash,
deleting it again moved the reply there and erased the older mail, with a
toast that said "Moved to Trash". Drafts already had a safer rule (0101).

The app asked "Delete forever?" from the row on screen. When that was out of
date, such as after a delete on a phone, the core erased without a question.

## Decision
- **Delete erases mail only when everything being deleted is already in
  Trash**, on every account. Otherwise what's elsewhere moves to Trash and
  what's in Trash stays. Gmail mail in both Trash and the Inbox or Spam is
  still to be moved.
- **The core erases only when told the user agreed** (`Trash` with `forever`).
  Without it, nothing is erased, and the answer says how many would be. The app
  always tries without it first, and asks only on that answer, with the
  conversation still on screen. `forever` never widens the rule above.
- It counts all that one Delete acts on: with two conversations selected, the
  one in Trash stays if the other isn't.
- Undo covers only what moved, and the toast says "Deleted forever" when that
  is what happened.

## Consequences
- Erasing a conversation that is partly in Trash takes two deletes: one to
  bring the rest to Trash, one to erase it.
- Gmail mail in Trash can keep another label, such as Sent on your reply. It
  counts as in Trash, but as before Delete doesn't erase it, and the question
  says it stays.
- Unsubscribe deletes the conversation without `forever`, so it never erases.
