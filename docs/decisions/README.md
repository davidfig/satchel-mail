# Decisions

One file per decision. Copy `template.md`, use the next number, and add it here. When a decision is replaced, mark the old record "Superseded by NNNN".

| # | Decision | Status |
|---|---|---|
| 0001 | [Local-first desktop app around a shared core](0001-local-first-shared-core.md) | Accepted |
| 0002 | [Rust core and a vanilla TypeScript UI](0002-rust-core-vanilla-ts-ui.md) | Accepted |
| 0003 | [Build from scratch; depend only where it pays](0003-dependencies.md) | Accepted |
| 0004 | [SQLite as the local store, all SQL in one module](0004-sqlite-store.md) | Accepted |
| 0005 | [Content-addressed raw message storage](0005-content-addressed-blobs.md) | Accepted |
| 0006 | [AI agents can only read and propose](0006-agents-propose-only.md) | Accepted, amended by 0023 |
| 0007 | [MCP over stdio as the agent interface, plus an AI folder](0007-mcp-and-ai-folder.md) | Superseded by 0022 |
| 0008 | [Optimistic local changes with a durable op queue](0008-ops-queue.md) | Accepted |
| 0009 | [IMAP message identity and move re-identification](0009-imap-identity.md) | Accepted |
| 0010 | [Gmail labels as mailboxes, with a virtual All Mail](0010-gmail-labels.md) | Accepted |
| 0011 | [Microsoft Graph calendars synced as instances](0011-graph-calendar-instances.md) | Accepted |
| 0012 | [Native local test servers, no Docker](0012-native-test-servers.md) | Accepted |
| 0013 | [Windowed thread list and stable paging](0013-windowed-thread-list.md) | Accepted |
| 0014 | [Full-text search with SQLite FTS5](0014-sqlite-fts5-search.md) | Accepted (supersedes the tantivy index) |
| 0015 | [Credentials in the OS keychain](0015-secrets.md) | Accepted |
| 0016 | [Name: Satchel Mail](0016-name.md) | Superseded by 0055 |
| 0017 | [OAuth with PKCE and a loopback redirect](0017-oauth.md) | Accepted |
| 0018 | [Hosted (cloud) version](0018-hosted-version.md) | Proposed — on hold |
| 0019 | [Conversations as a chat-style stream](0019-conversation-stream.md) | Accepted; what bubbles show changed by 0096 |
| 0020 | [Logo: a leather satchel with an envelope flap](0020-logo.md) | Accepted |
| 0021 | [Shared UI components and our own tooltips](0021-shared-ui-components.md) | Accepted |
| 0022 | [Files are the main way agents work with Satchel](0022-files-first-agents.md) | Accepted |
| 0023 | [Users choose how much agents may do on their own](0023-agent-autonomy-levels.md) | Accepted |
| 0024 | [Spam: sender rules outrank the server, and the core warns about phishing](0024-spam-handling.md) | Accepted |
| 0025 | [New-mail notifications in the system notification center](0025-new-mail-notifications.md) | Accepted |
| 0026 | [Contacts: generated from mail, edited by you, synced with your accounts](0026-contacts.md) | Accepted |
| 0027 | [A person view built on `with:` search](0027-person-view.md) | Accepted |
| 0028 | [Folders: managed in Satchel, pushed through the op queue](0028-folders.md) | Accepted |
| 0029 | [Agents edit contacts by editing their files](0029-editable-contact-files.md) | Accepted |
| 0030 | [Sends go out at most once](0030-sends-go-out-at-most-once.md) | Accepted |
| 0031 | [Versioned schema with ordered migrations](0031-schema-migrations.md) | Accepted |
| 0032 | [Local attackers: the web session and AI-folder symlinks](0032-local-attack-surface.md) | Accepted |
| 0033 | [Writes to the server change only what the user changed](0033-writes-change-only-what-changed.md) | Accepted |
| 0034 | [Sender rules act on the server only for mail they're sure about](0034-sender-rules-act-only-on-authentic-mail.md) | Accepted |
| 0035 | [Code layout: folders by domain, files under ~400 lines](0035-code-layout.md) | Accepted |
| 0036 | [Download all mail without attachments, within a storage limit](0036-message-content-and-storage-limit.md) | Accepted |
| 0037 | [The user's requests go before background sync](0037-user-requests-before-sync.md) | Accepted |
| 0038 | [Background reads use their own connection](0038-separate-read-connections.md) | Accepted |
| 0039 | [Newer mail first; older mail syncs over time](0039-newer-mail-first.md) | Accepted (per-pass budgets updated by 0047) |
| 0040 | [Hardening after the October security review](0040-security-review-hardening.md) | Accepted |
| 0041 | [Changing the AI folder's location moves it](0041-moving-the-ai-folder.md) | Accepted |
| 0042 | [Hardening after the second security pass](0042-second-security-pass.md) | Accepted |
| 0043 | [Convert HTML mail to text ourselves](0043-html-to-text-in-tree.md) | Accepted |
| 0044 | [Approved drafts can be sent straight from Review](0044-send-from-review.md) | Accepted |
| 0045 | [Agents can propose merging contacts](0045-agents-propose-contact-merges.md) | Accepted |
| 0046 | [Views that redraw on their own use `patch`, not a framework](0046-redraw-with-patch.md) | Accepted |
| 0046 | [Opt-in setting loads remote images, except in spam](0046-always-load-remote-images.md) | Accepted |
| 0047 | [Short sync passes while older mail fills in](0047-short-sync-passes.md) | Accepted |
| 0048 | [The command palette is built from the shortcuts](0048-command-palette-from-shortcuts.md) | Accepted |
| 0049 | [Events move between calendars, unless they have guests](0049-move-events-between-calendars.md) | Accepted |
| 0050 | [Location suggestions: history first, place lookups opt-in](0050-location-suggestions.md) | Accepted |
| 0051 | [One sidebar: fixed mode rows, each view's own section below](0051-one-sidebar.md) | Accepted |
| 0052 | [All credentials in one keychain item](0052-one-keychain-item.md) | Accepted |
| 0053 | [Favorite senders: a local list of addresses, highlighted everywhere](0053-favorite-senders.md) | Accepted |
| 0054 | [View attachments in the app; Open and Save beside it](0054-attachment-viewer.md) | Partly superseded by 0062, 0103 |
| 0055 | [Name: satchel.email](0055-name-satchel-email.md) | Accepted |
| 0056 | [Calendar alerts: VALARMs in the stored event, fired by the core](0056-calendar-alerts.md) | Accepted; partly superseded by 0086 |
| 0057 | [Calendar alerts scheduled with macOS](0057-calendar-alerts-in-macos.md) | Accepted |
| 0058 | [Licensing: AGPL app, MIT/Apache libraries, a CLA](0058-licensing.md) | Accepted |
| 0059 | [Signed releases from CI: Developer ID, Artifact Signing, attestations](0059-signing-releases.md) | Accepted |
| 0060 | [Full Google verification, with a yearly CASA assessment](0060-google-verification-and-casa.md) | Accepted |
| 0061 | [Check DKIM ourselves when no server is trusted](0061-checking-dkim-ourselves.md) | Accepted |
| 0062 | [Documents and web pages through golemdocs' sandboxed viewer](0062-golemdocs-viewer.md) | Accepted; partly superseded by 0103 |
| 0063 | [Automatic updates from GitHub Releases, offered with a toast](0063-automatic-updates.md) | Accepted |
| 0064 | [Release Mac and Linux first; Windows joins when it's signed](0064-mac-and-linux-first.md) | Accepted |
| 0065 | [Smart folders: saved searches under Mail](0065-smart-folders.md) | Accepted |
| 0066 | [A change on screen stays there: commit it with its op, and hold list reads](0066-changes-that-stick.md) | Accepted |
| 0067 | [A verified sender's link mismatch asks on click, not with a banner](0067-link-mismatches-ask-on-click.md) | Accepted |
| 0068 | [Gmail new-mail signal over IMAP IDLE, and a check on window focus](0068-gmail-idle-and-sync-on-focus.md) | Accepted |
| 0069 | [A signed-out account is loud until it's fixed](0069-signed-out-accounts-are-loud.md) | Accepted |
| 0070 | [The Dock badge is set by the host, not the UI](0070-dock-badge-from-the-host.md) | Accepted |
| 0071 | [The unread badge on Windows and Linux](0071-taskbar-and-launcher-badges.md) | Accepted |
| 0072 | [Send-as addresses, typed in per account](0072-send-as-addresses.md) | Accepted |
| 0073 | [A known sender's link mismatch asks on click, not with a banner](0073-known-senders-link-mismatches-ask-on-click.md) | Accepted |
| 0074 | [One stored copy of each message, compressed; everything else is derived](0074-one-compressed-copy-of-each-message.md) | Accepted |
| 0075 | [Message text for agents is cleaned of tracking and padding](0075-message-text-for-agents.md) | Accepted |
| 0076 | [The AI folder lists every message's metadata, for all history](0076-ai-folder-history-index.md) | Accepted |
| 0077 | [Search finds attachments by kind and name, and MCP says how many match](0077-search-by-attachment-kind-and-name.md) | Accepted |
| 0078 | [The AI folder keeps to its date limits over time, and holds the only copy of recent attachments](0078-ai-folder-windows-attachments-and-aging.md) | Accepted |
| 0079 | [An idle AI folder pass writes only what changed](0079-ai-folder-writes-only-what-changed.md) | Accepted |
| 0080 | [Settings sync between computers through a shared folder](0080-settings-sync-through-a-folder.md) | Accepted |
| 0081 | [Reply warnings only where a reply could go astray](0081-fewer-reply-warnings.md) | Accepted |
| 0082 | [A hand-written changelog, published as the site's What's New page](0082-changelog.md) | Accepted |
| 0083 | [Update automatically once the app is left alone](0083-update-automatically-when-idle.md) | Accepted |
| 0084 | [Agents can replace or withdraw their own waiting proposals](0084-agents-replace-and-withdraw-proposals.md) | Accepted |
| 0085 | [Trust Outlook.com's `mx.microsoft.com` results, and read iCloud's per-check headers](0085-trust-outlook-mx-microsoft-com.md) | Accepted |
| 0086 | [Alert dismissals and snoozes are shared through the calendar account](0086-shared-alert-dismissals.md) | Accepted |
| 0087 | [Change or delete one occurrence of a repeating event](0087-change-one-occurrence-of-a-repeating-event.md) | Accepted |
| 0088 | [Undo for delete, archive and move](0088-undo-moves.md) | Accepted |
| 0089 | [Agents see what a forward forwards](0089-forwards-keep-what-they-forward.md) | Accepted |
| 0090 | [Files dropped on a draft are attached](0090-drop-files-on-a-draft.md) | Accepted |
| 0091 | [Ask before flattening a formatted draft](0091-ask-before-flattening-a-formatted-draft.md) | Accepted; narrowed by 0095; style blocks read since 0098 |
| 0092 | [A message's text comes from all its parts](0092-text-from-every-part.md) | Accepted |
| 0093 | [One rule for what counts as an attachment](0093-one-rule-for-attachments.md) | Accepted; pictures in forwards changed by 0094 |
| 0094 | [Replies and forwards keep the original as it looks](0094-originals-go-out-as-they-look.md) | Accepted |
| 0095 | [A small formatting editor, built on ProseMirror](0095-a-small-formatting-editor.md) | Accepted |
| 0096 | [Bubbles show formatting](0096-bubbles-show-formatting.md) | Accepted; quoted history and forwards changed by 0097 |
| 0097 | [What was typed is a bubble, with the original below it](0097-originals-below-the-bubble.md) | Accepted |
| 0098 | [Read style blocks before opening a draft as plain text](0098-read-style-blocks-in-drafts.md) | Accepted |
| 0099 | [A draft's server copy goes with it](0099-a-drafts-server-copy-goes-with-it.md) | Accepted; refines 0030 |
| 0100 | [Opening a draft that's waiting to be sent stops the send](0100-opening-a-draft-stops-its-send.md) | Accepted |
| 0101 | [Delete in Drafts takes only the draft](0101-delete-in-drafts-takes-only-the-draft.md) | Accepted |
| 0102 | [Undo for Discard](0102-undo-for-discard.md) | Accepted |
| 0103 | [PDFs in golemdocs' viewer](0103-pdfs-in-golemdocs-viewer.md) | Accepted; partly supersedes 0054, 0062 |
| 0104 | [Delete is for good only when everything is in Trash](0104-delete-is-for-good-only-with-all-in-trash.md) | Accepted |
