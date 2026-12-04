# 0087. Change or delete one occurrence of a repeating event

- **Status:** Accepted
- **Date:** 2026-12-04

## Context
A repeating event could only be changed or deleted as a whole: Edit changed
every occurrence, and Delete took the whole series ("Delete all
occurrences"). Changed occurrences synced from other apps showed correctly,
but you couldn't make one. Every other calendar app asks whether a change is
for this event, this and following events, or all events.

Servers keep a series differently:

- **CalDAV** keeps it in one resource: the master VEVENT (with RRULE and
  EXDATEs) plus a VEVENT per changed occurrence, each with a RECURRENCE-ID.
- **Google** keeps each changed or deleted occurrence as an event of its own
  (`recurringEventId`), with the id `<series id>_<original start>`. We
  already store those as rows of their own, joined to the master by UID.
- **Outlook** (Graph) sync stores every occurrence as an event of its own,
  with no RRULE, so each already changes and deletes alone.

## Decision
`UpdateEvent` and `DeleteEvent` take an optional `occurrence:
{ recurrence_id, scope }`, with scope `this`, `following` or `all`. Without
it they act on the event as before, so agents and older clients are
unchanged. `ListEvents` gives each occurrence of a series its
`recurrence_id` (where the series first put it) so the UI can name it.

- **This event:** a change becomes an override with that RECURRENCE-ID; a
  delete becomes an EXDATE (CalDAV) or a cancelled override (Google, which
  deletes that instance). For CalDAV the override goes into the series'
  text; for Google (`ProviderKind::Gmail`) into a row of its own, which the
  provider writes to the series' instance. `CalendarOp::Put` carries the
  series' remote id for that.
- **This and following:** the series ends before the occurrence (RRULE
  `UNTIL`, COUNT dropped; EXDATEs and overrides from then on removed), and a
  change creates a new series from it, with what's left of an unchanged
  COUNT. From the first occurrence it's the same as All. Only the organizer
  can split a meeting: the new series is a new invitation.
- **All events:** the series changes as before, and a changed time moves
  every occurrence by as much as this one moved, so editing the third
  occurrence doesn't move the series to the third week.

The series' text is edited line by line (`satchel_ical::series`), not
rebuilt, so properties we don't model survive.

The editor opens an occurrence at its own time and asks how far the change
reaches when you save, as Google and Apple do. If you changed how it
repeats, "This event" isn't offered.

## Consequences
- Outlook series created in Satchel can't change one occurrence until sync
  brings in its occurrences; the core refuses with a message rather than
  sending a change Graph would ignore.
- Agents can propose the same: `update_event` and `cancel_event` proposals
  take the same optional `occurrence`, applied through the same paths when
  the user approves. They name it by the `recurrence_id` from `list_events`
  (MCP) or the `occurrence` time in AGENDA.md (AI folder); `get_event` with
  a `recurrence_id` gives that occurrence at its own time, so fields an
  agent leaves out keep the occurrence's values. The core checks the
  occurrence exists when the proposal arrives, and Review says which
  occurrences it touches.
- Splitting a series loses changed occurrences after the split, as in other
  apps.
