# 0085. Trust Outlook.com's `mx.microsoft.com` results, and read iCloud's per-check headers

- **Status:** Accepted
- **Date:** 2026-11-29

## Context
Trust decisions (link warnings, remote images, sender rules) read only the
topmost Authentication-Results header, and only when its authserv-id belongs
to the account's own receiving server (0042). For Microsoft accounts the
built-in list was `*.protection.outlook.com`, `outlook.com` and the id-less
form.

Around September–October 2026 Outlook.com started writing
`Authentication-Results: mx.microsoft.com 1; …` instead of the id-less form.
In one user's two Outlook.com accounts, 293 of the last 294 incoming messages
carry it. None of that mail counted as verified, so newsletters that pass
DMARC showed "This might be a scam" link warnings and kept their images
blocked.

`mx.microsoft.com` is shared by every Microsoft 365 tenant, so a sender can
write that header too. Trusting it is safe only if Microsoft makes sure the
topmost one is its own. No Microsoft documentation says so, but the same
mailboxes show it: across 6,000 messages, every Authentication-Results header
that arrived with a message, whatever its id (`mx.microsoft.com` from other
tenants, the id-less form, `*.icloud.com`, `mx.cloudflare.net`, …), had been
renamed to `Authentication-Results-Original`. No message carried two plain
Authentication-Results headers. About 1% of external messages (rebuilt by
Exchange, for example some with attachments) carry no plain header at all.
Those also carry no `-Original`, so nothing a sender wrote can end up on top.

iCloud writes each check in its own header (`dkim-verifier.icloud.com`,
`spf.icloud.com`, `dmarc.icloud.com`, `bimi.icloud.com`), so reading only the
topmost one left some iCloud mail unverified (open since 0042). In real iCloud
headers the block sits directly above iCloud's own `Received` line, and the
sender's headers start below that.

## Decision
- Add `mx.microsoft.com` to the built-in Microsoft servers. Keep the id-less
  form: older Outlook.com mail, and some current mail, still uses it, and it
  is protected by the same renaming.
- Read the receiving server's run of headers: the topmost Authentication-Results
  header and any directly below it, with no other header between
  (`Parsed::auth_results`).
  - **Trust** counts from the top while each header's id is trusted and not
    seen before; results from those headers are read together. A server
    writes each id once, so a repeat (a forged `mx.google.com` placed right
    under Gmail's) or an untrusted id is where the sender's headers begin.
  - **Warnings** still come from the topmost header. A DMARC failure anywhere
    in the run also warns. Lower headers can add a failure but never clear
    one, so a header the sender wrote can't hide a warning.

## Consequences
- Outlook.com mail that passes DMARC or aligned DKIM is verified again, so
  link mismatches from those senders are asked about on click (0067), and
  their images load when the sender is allowed.
- The safety rests on Microsoft renaming incoming headers. That behaviour was
  observed, not documented. If Microsoft stops renaming, a forged
  `mx.microsoft.com` header could pass on mail where Exchange adds none.
- iCloud mail is verified when any of iCloud's headers shows DMARC or aligned
  DKIM passing. This was checked against iCloud's header layout preserved in
  forwarded mail, not against a live iCloud account.
- In about 12,000 messages across Gmail and Outlook.com, only 9 had more than
  one header in the run, and none of them changed outcome.
