# 0086. Alert dismissals and snoozes are shared through the calendar account

- **Status:** Accepted
- **Date:** 2026-12-03

## Context

Calendar alerts (0056, 0057) went off on every Mac running Satchel, and
dismissing one only dismissed it on that Mac. 0056 chose this on purpose:
sharing would cost a server write per alert. With Satchel on several Macs,
and a phone app planned, the same reminder now has to be dismissed once per
device.

Satchel has no server of its own. The only thing all of a person's devices
share is the calendar account. Settings sync (0080) does go through a
shared folder, but only between computers that have it turned on, and a
phone can't use it.

## Decision

**The state lives on the alarm, in the stored event.** Alarm state is
stored in the event's iCalendar, as in 0056. Each alarm that shows can
carry:

- `ACKNOWLEDGED` (RFC 9074). Alerts of this alarm that went off at or before
  this time were dismissed. Recording a time rather than a flag per
  occurrence covers every occurrence of a repeating event without the list
  growing.
- `X-SATCHEL-SNOOZE:<went off>/<until>`, both in UTC. The occurrence whose
  alert went off at the first time is snoozed until the second.

`satchel_ical::AlarmState` reads and writes both, and `set_alarm_state`
changes them on the master without touching anything else.

**Dismissing or snoozing writes it.** `SnoozeAlert` and `DismissAlert` save
the state into the stored event. This is not an edit, so the event isn't
marked pending. They then queue a `cal_alert` op, unless the calendar is
read-only or the event hasn't reached the server. The op runs
`CalendarOp::Alert`. It is best effort: if it fails for any reason other
than a dropped connection, the failure is logged, and there's no warning and
no resync.

**Each provider carries it in its own way:**

- **CalDAV** PUTs the event as stored, with If-Match. Only the VALARMs
  change, so a server that handles scheduling sends nothing to attendees.
  Apple Calendar reads `ACKNOWLEDGED` too.
- **Google** has no reminder state in its API. Satchel patches one private
  extended property, `satchelAlerts`, with `sendUpdates=none`. It holds
  `{"<minutes>": {"ack": ms, "snooze": [ms, ms]}}`. Private properties
  belong to the user's own copy of the event, so other guests never see it.
  Syncing turns it back into the alarm's properties. Ordinary edits don't
  send it, so they leave it alone.
- **Outlook** has its own reminder state. Satchel calls `dismissReminder` or
  `snoozeReminder` on the occurrence, so Outlook's own apps stop reminding
  too. Graph has no event field that says a reminder was dismissed. Instead,
  after each sync Satchel lists Outlook's pending reminders (`reminderView`)
  for the alerts showing on this device. A missing reminder counts as
  dismissed, and one that fires later than its trigger counts as snoozed.
  It's matched by event id, or by start time and subject when the reminder
  names the series. The result is written into the stored event like the
  others.

**Firing honours it.** The alerts worker reads each event's alarm states
during a pass:

- An alert that is due but was dismissed elsewhere is recorded as dismissed
  and doesn't go off. One snoozed elsewhere is recorded as snoozed.
- An alert showing here, or whose snooze just ended, closes when it was
  dismissed elsewhere, or re-snoozes when it was snoozed elsewhere. It's
  listed in `AlertsChanged.closed`, so the system notification comes down.
- `ListUpcomingAlerts` leaves out alerts already dismissed, so the macOS
  schedule (0057) drops them.

Shared state only ever closes or holds back alerts. It never brings back
one dismissed here. A snooze set here isn't overridden while it runs.

## Consequences

- Each dismissal or snooze costs one server write, and one more GET on
  Outlook to keep the event's changeKey.
- Another device learns about it at its next calendar sync. Until then, its
  copy of the alert keeps showing.
- An alert that goes off on two devices at once still shows on both. Acting
  on either one clears the other after a sync.
- Outlook's `reminderView` isn't documented in detail: the docs don't say
  whether it lists reminders before they fire, or which id a series
  occurrence's reminder carries. So it's consulted only for alerts already
  showing here. If it leaves a reminder out, the worst case is that an alert
  that already went off closes early. An alert is never kept from going
  off.
- Google's own apps and notifications don't know about `satchelAlerts`.
  Only Satchel does. Outlook's and Apple's apps do follow Satchel's
  dismissals.
- Alerts of all-day events go off at local midnight on each device, so the
  snooze of one only matches on devices in the same time zone.
- Changing an event's alerts replaces its DISPLAY alarms (0056), and their
  shared state goes with them. That state belonged to the old alerts anyway.
- Part of 0056 ("Dismissing here doesn't tell other devices") no longer
  holds.
