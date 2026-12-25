# 0099. A draft's server copy goes with it, wherever its upload has got to

- **Status:** Accepted
- **Date:** 2026-12-25

## Context
Deleting a draft could leave its copy in the server's Drafts, in three ways:

- The copy to delete was looked up when the user pressed Discard. While the
  first upload was still running there was none on record, so nothing was
  queued; during a later one, the id on record was the copy being replaced.
- With the id on record, the delete still did nothing until a sync had
  brought the copy down.
- An upload whose answer never came (dropped connection, quit) left a copy
  whose id Satchel never learned. Sending the draft left it too. 0030 put
  this off, as it doesn't reach other people.

## Decision
- **When it's unclear whether the user still wants a copy, it stays.** A
  leftover draft is a nuisance; a deleted one is a loss.
- **The delete names the draft, not the copy.** Ops for an account run one at
  a time and in order, so by the time it runs, any upload queued before it has
  finished and recorded its id, or finds the draft gone and does nothing.
- **The delete does nothing if its draft exists again** (saved again, then a
  failed delete retried). So the op and the local delete commit together, or
  a real discard could be taken for that.
- **A copy opened again since the discard stays.** Opening ties a new local
  draft to the copy, in one commit. If that happens while the server is
  deleting the copy, the draft is uploaded again. Drafts tied to it from
  before the discard don't count: opening a server draft and closing it leaves
  one behind, and Discard has to work the next time.
- **An upload is noted before it starts and forgotten once confirmed**, under
  the Message-ID made for that one upload (a `draft-upload:` cursor, so no
  schema change). When a sync brings down a noted copy whose draft was deleted
  or sent, it's judged once: deleted if it is still a draft, in Drafts and no
  other folder, with no draft opened from it; otherwise left for good. Notes
  with nothing to show for them are dropped after a week.
- **Microsoft and JMAP check that it's still a draft first**, as they keep a
  message's id when another app sends it. IMAP needs no such check: a UID
  never comes to mean another message, and sending or moving a draft gives
  the result a new one. Checking `\Draft` there would also stop Discard from
  working on drafts from apps that don't set it.

Rejected: matching copies by their `X-Satchel-Draft-Id` header. Satchel on
another computer uploads drafts this one has never heard of, and they would
look deleted.

## Consequences
- Discarding a draft that was never uploaded queues a delete that does nothing.
- A repeated upload can still show a draft twice while the draft exists. The
  extra copy goes when the draft does.
- Finding an unconfirmed copy relies on the server keeping its Message-ID.
- Changing From to another account still leaves the copy on the old account's
  server, as before.
