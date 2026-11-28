# 0083. Update automatically once the app is left alone

- **Status:** Accepted
- **Date:** 2026-11-28

## Context

0063 downloads updates in the background but installs nothing until the user
clicks Restart to update, so the user picks the moment. People who leave
Satchel open for days never get to that click, and run old versions long
after a fix ships. Golem Docs added an opt-in "Update automatically" that
waits for the app to go idle; Satchel should behave the same way.

## Decision

- **Settings → General → Update automatically** (desktop app only): Off, or
  after 5, 15, 30 or 60 minutes without activity. **Off by default**, so 0063
  still holds unless the user turns it on.
- Once a minute the window looks: no key, pointer or wheel activity for the
  chosen time, an update downloaded and waiting (`update_ready`), and nothing
  that only lives in memory — no composer open, no reply typed in a reply box,
  no send waiting out its undo window, no dialog open. Then it installs
  (`install_update`) and the app restarts.
- At most one update by itself every 30 minutes, so one that fails to install
  can't loop.
- The choice is kept in the window's `localStorage`, per computer: it isn't an
  engine setting (`satchel serve` doesn't update itself) and doesn't sync
  through 0080.
- The logic is in `ui/src/app/auto-update.ts`, kept free of app imports so it
  is tested on its own; the wiring is in `ui/src/app/updates.ts`.

## Consequences

- A bad release reaches people who turned this on without a click; the
  release checks in 0063 matter more.
- Anything new that holds unsaved work only in memory must be added to the
  busy check, or an update can restart over it.
