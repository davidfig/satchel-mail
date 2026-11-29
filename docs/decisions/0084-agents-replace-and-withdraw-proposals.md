# 0084. Agents can replace or withdraw their own waiting proposals

- **Status:** Accepted
- **Date:** 2026-11-29
- **Amends:** 0006, 0023

## Context

An agent that proposes something and then learns more (the user answered
the thread, a better reply came to mind, the meeting moved) had no way to
fix its proposal. It could only make another one, leaving the user two
items in Review, one of them wrong. In the AI folder, editing or deleting a
file in `proposals/processed/` looked like it should work but did nothing.

## Decision

**Agents may replace or withdraw their own proposals while they're still
waiting** (pending or stale). Once the user has decided, the outcome stands.
Another agent's proposal looks missing, as it does for `GetProposal`. Two
agent commands are added to both allow lists: `ReplaceProposal` and
`WithdrawProposal`. Neither touches mail, events, contacts or settings, so
the hard line in 0006 and 0023 holds: agents only propose.

**A change is a new proposal, never an edit in place.** The user approves a
proposal by id; if an agent could change one in place, the change could land
between the user reading it in Review and clicking Approve, and they'd
approve something they never saw. Instead the new proposal gets a new id and
goes through every check a new one does (rate limit included), and the old
one is marked withdrawn with "Replaced by proposal <id>". If the new one is
refused, the old one stays as it was.

**Withdrawn is a status, not a deleted row.** Proposals sync between
computers (0080) and are never removed by sync, so a deleted row would come
back from another computer. `withdrawn` counts as decided there, so it beats
an older "pending". It also keeps the history: Review lists withdrawn
proposals with the other decided ones, and the audit log records
`proposal_withdrawn`. A withdrawal never overwrites a decision that raced it.

**In the AI folder** (files first, 0022), both go through `proposals/inbox/`
like everything else:

- `replaces: <proposal id>` on an ordinary proposal file makes it a
  replacement.
- A file with only `withdraw: <proposal id>` takes one back.

Editing or deleting files in `proposals/processed/` still changes nothing.
That folder is shared and only a hint (0022); acting on deletions there
would let anything tidying it withdraw proposals by accident.

**Over MCP**, every `propose_*` tool takes an optional `replaces`, and there
is a `withdraw_proposal` tool.

## Consequences

- Agents can keep Review tidy themselves instead of piling up corrections.
- Review's history shows replaced versions as withdrawn; with many
  revisions that could get long. If it does, history could fold a chain of
  replacements into its latest version.
- When auto-apply levels (0023) arrive, a proposal that applies on arrival
  is decided at once and can't be replaced; agents learn that from the
  status, as now.
