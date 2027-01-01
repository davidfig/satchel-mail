# Changelog

What's new in each release of satchel.email. The newest is first.

<!--
How to add a release: add a section headed `## X.Y.Z (YYYY-MM-DD)` above the
others before you tag it. Write each line for the people who use the app (what
they'll notice), not as a commit list. Then run
`python3 scripts/changelog.py html` to update site/changelog.html. The release
workflow uses the section as the GitHub release notes and fails if it's missing
or the page is out of date. See docs/RELEASING.md.
-->

## 0.1.40 (2027-01-01)

- Fixed: deleting a conversation again after a new reply came no longer erases the messages already in Trash. Mail is deleted for good only when all of it is in Trash, and Satchel always asks first.
- Fixed: unsubscribing from a message that's already in Trash no longer deletes it for good.

## 0.1.39 (2027-01-01)

- PDF attachments now open in Satchel's own document viewer, with pages, zoom and search (⌘F, or Ctrl+F on Windows and Linux). They look the same on every computer.
- A PDF locked with a password asks for it when you open it.
- Print a PDF with the new Print button or ⌘P (Ctrl+P on Windows and Linux). The desktop app opens it in your PDF app, ready to print. On the web, Chrome opens its print window, and Safari downloads the PDF for you to print.
- Word files and other documents in Traditional Chinese now show their text instead of small boxes. Simplified Chinese, and some Traditional characters used in names and in Hong Kong, can still show as boxes. The fonts make the download about 24 MB bigger.
- Fixed: deleting a message, undoing, and deleting it again within a few seconds could hide the message, leave it in Trash after Undo said "Moved back", or delete it for good. Gmail accounts weren't affected.

## 0.1.38 (2027-01-01)

- Discarding a draft now shows an Undo button, and ⌘Z (Ctrl+Z on Linux) works too. The message opens again as a draft, with its attachments, and goes back in Drafts.
- After you undo deleting a draft from the list, editing or discarding it no longer leaves the old copy in Drafts.
- Highlighted text in Markdown attachments now shows as highlighted.
- In document attachments, a character Satchel's fonts don't have now shows as a small box. Before, it was left out with no sign that it was missing.
- A PDF or picture attached under another document type's name now opens as what it really is.
- On the Mac, the About window now always shows the current year.

## 0.1.37 (2027-01-01)

- Deleting a draft from the Drafts list now works on Gmail. Before, the draft disappeared for a moment and then came back.
- You can now delete a Gmail draft for good from Trash, and Empty Trash no longer puts it back in Drafts.
- Deleting an unfinished reply from Drafts now deletes only the reply. Before, the mail you were answering went to Trash with it. Undo still brings the draft back.
- A deleted draft no longer shows in its conversation as "Draft, not sent", and your Inbox no longer counts it or previews its text. You can still find it in Trash.
- Deleting a conversation no longer permanently deletes a draft of it that was already in Trash.

## 0.1.36 (2026-12-25)

- Opening a draft that's still counting down to send now stops the send, so your newer text is never replaced by the older version. If the draft was changed in another window, Satchel doesn't send it, and keeps both versions.
- If a message can't be saved, a bar at the top now lets you reopen it, and stays until you do. Before, sending another message could make it disappear.
- Discarding a draft now removes it from your mail server too, even if it was still uploading.
- Pressing Tab in To, Cc or Bcc fills in the suggested address, and there's no longer a comma after the last one. You can also add someone before an address that's already there.
- Spelling and autocorrect no longer change what you type in To, Cc and Bcc.
- Satchel now asks before removing formatting from a draft that another app styled in a less common way.
- When you type above or below a quoted message, more of what you wrote now stays in the bubble, such as lines that look like an email header or end in "wrote:".

## 0.1.35 (2026-12-25)

- You can now format what you write: bold, italic, links, lists, quotes, and pictures in the text. Select some text to see the formatting bar, or use the menu at the bottom of the composer. Mail without formatting still goes out as plain text.
- Replies and forwards now keep the original as it looked, with its layout, tables and pictures. You see it below your text as you write, and can remove it or turn it into plain text to answer between its lines.
- A forward now lists the files it will send, and you can take any of them out.
- Bubbles in a conversation now show formatting and pictures. Before, they showed only the text.
- When you read a forward or a reply, the bubble holds just what the person wrote, with the original below it at full width. In later replies the original stays folded behind "•••".
- Drafts started in another mail app now open with their formatting, if it's a kind Satchel can edit. For anything else, Satchel still asks first.
- Some formatted emails were missing text after "url(". It shows now.
- Replying from a different account now marks the original as answered.

## 0.1.34 (2026-12-24)

- PDFs and other files that a sender's app marks "inline", as Apple Mail often does, now show as attachments, with a paperclip in the list. Before, nothing in Satchel showed they were there.
- Forwarding a message now sends those files too, along with any pictures shown inside the message, logos included. They arrive as attachments.
- If a forwarded message's files can't be downloaded, or the original has been deleted, Satchel now tells you instead of sending the forward without them.
- An AI agent that isn't allowed to send attachments can no longer forward a message with an inline file or picture.
- Mail you already have is corrected the first time you open Satchel after updating, without downloading anything again.

## 0.1.33 (2026-12-24)

- Emails now show all of their text. When a sender put a file in the middle of a message, as Apple Mail can, Satchel showed only the text before it. When a mail server added a warning banner at the top, it could hide the whole message.
- Mail you already have is corrected too. After updating, Satchel goes through it once in the background and fixes the previews, search and the AI folder, without downloading anything again.
- Mailing-list footers and server banners that were hidden before now show.

## 0.1.32 (2026-12-24)

- Drag files onto a message you're writing to attach them. Dropping them on the reply box under a conversation works too: your reply opens in the full composer with the files attached. Folders can't be attached, so zip them first.
- A draft you started in another app, such as Gmail, no longer loses its bold, lists or pictures without warning. Satchel writes plain text, so it now asks before converting a draft like that, and leaves the original alone if you don't.
- Sending or closing a message right after attaching a large file now waits for the file, so it's never left out.
- Closing a reply you'd moved to the full composer now keeps it in Drafts. If a draft can't be saved, the message stays open instead of closing.
- In the web version, files over about 1.5 MB can now be attached.

## 0.1.31 (2026-12-15)

- Pausing partway through typing an address no longer shows a "Save draft failed: Invalid To header" error. The draft saved to your mail server leaves out an address until you finish typing it; the draft on your computer keeps everything you typed.

## 0.1.30 (2026-12-09)

- AI agents reading your Satchel folder now see the whole of a forwarded email, not just the note added on top. Before, a forward from Outlook, Gmail or Apple Mail was trimmed like a reply's quoted history, so the forwarded message was missing. Every conversation in the folder is rewritten once after you update.

## 0.1.29 (2026-12-06)

- ⌘Z (Ctrl+Z) now undoes deleting, archiving or moving a conversation, and so does a new Undo button on the message that confirms it. Your mail goes back where it was and opens again if it was open. Press ⌘Z again to undo earlier actions too. Mark all read can be undone the same way. In a text field, ⌘Z still undoes your typing.

## 0.1.28 (2026-12-05)

- Emails whose plain-text version is really HTML (such as SignUpGenius reminders) now show readable text in the message list instead of raw HTML tags. Summaries already shown that way are fixed the next time Satchel starts.

## 0.1.27 (2026-12-05)

- HTML messages now show in full after you switch to Calendar, Contacts or Settings and back to Mail. Before, the message you had open was cut off after its first few lines.

## 0.1.26 (2026-12-04)

- You can now change or delete just one occurrence of a repeating event. When you save an edit or delete a repeating event, Satchel asks whether it's for this event, this and following events, or all events. Editing an occurrence opens it at its own date, and moving the time for all events moves every occurrence by as much.
- AI agents can propose the same changes to one occurrence of a repeating event, or to it and the ones after it. Review shows which occurrences a proposal touches.

## 0.1.25 (2026-12-04)

- Smart folders now have Mark all as read in their right-click menu, like other folders. It marks the conversations the folder lists as read, and Undo puts them back.

## 0.1.24 (2026-12-04)

- A conversation you open in an unread smart folder (or any view searching for unread or flagged mail) now stays in the list while you're in that folder, instead of disappearing as soon as it's marked read. It goes once you leave the folder.
- Dismissing or snoozing a calendar alert now does so on all your devices, not just the one you clicked it on.
- Discarding a draft takes it off the list and the Drafts count right away, instead of a minute or two later.

## 0.1.23 (2026-11-29)

- Newsletters and other mail in Outlook.com and Hotmail accounts no longer get "This might be a scam" link warnings when the sender is genuine. Outlook.com changed how it marks verified mail, and Satchel now recognizes the new form, so images from senders you allow load again too.
- Mail in iCloud accounts is recognized as verified more often: Satchel now reads all of the sender checks iCloud records, not just the first.
- Clicking a new-mail notification in the desktop app opens that message.
- AI agents can now replace or take back a proposal that's still waiting for your review, instead of piling a new one on top.

## 0.1.22 (2026-11-28)

- Marking a conversation as unread marks only the latest message someone else sent, not the whole conversation, so your own replies stay read.
- New in Settings → General: Update automatically. Choose how long Satchel should go unused (5 to 60 minutes) before it installs a downloaded update and restarts by itself. It waits while you're writing or sending a message. Off unless you turn it on.
- Web pages saved as .mht now open in the attachment viewer, and its toolbar is tidier.

## 0.1.21 (2026-11-27)

- Plain-text mail that the sender's app broke into short lines now flows as normal paragraphs, instead of breaking twice and leaving ragged gaps.
- Right-clicking a conversation reliably opens Satchel's menu, even when text is selected in the message you're reading.
- On a Mac, Ctrl+click only opens the menu. It no longer also opens the folder (so right-clicking Inbox to mark it all read doesn't reload the list) or selects the conversation.
- Escape closes an open menu without also closing the conversation.
- Selecting several conversations no longer pushes the list down: the actions for them float at the bottom of the list.

## 0.1.20 (2026-11-23)

- Some newsletters no longer slide down the message window as you read them; they open at the top at their real height.
- A newsletter's title no longer shows up as a stray line above it.

## 0.1.19 (2026-11-15)

- Unsubscribing also moves the mail to Trash. To keep it instead, turn off "Move mail to Trash when you unsubscribe from it" in Settings → General.
- Help → What's New opens inside the app, and works offline. When an update is ready to install, its What's new button shows what's in it before you restart.

## 0.1.18 (2026-11-15)

- Help → What's New opens a real changelog at satchel.email/changelog, instead of an almost empty GitHub page.
- The "ready to install" toast has a What's new button, and after an update the app says which version you're on, with a link to what changed.

## 0.1.17 (2026-11-15)

- The app checks for updates every hour instead of every six hours, so fixes reach you sooner.
- The update-check toast fits its text.

## 0.1.16 (2026-11-14)

- Fewer reply warnings: a different Reply-To address is flagged only on mail from people you've written to, where a reply could be hijacked, not on everyday newsletters and notifications.
- The update-check toast keeps the same width while an update downloads.

## 0.1.15 (2026-11-14)

- Alerts have a Dismiss button.
- The app says when you're offline.

## 0.1.14 (2026-11-11)

- Settings and AI proposals can sync between your computers through a shared folder, such as iCloud Drive or Dropbox.
- Each message is stored once, compressed, so the app's data takes less space.
- The AI folder (`~/Satchel`) is smaller, fills in your older mail over time, and costs less to keep up to date. Threads missing from it are repaired.

## 0.1.13 (2026-11-10)

- Right-clicking a conversation in the Mac app opens satchel.email's menu again, instead of the system's.

## 0.1.12 (2026-11-08)

- All-day events show on their own days in the calendar.
- No scam warning for people you've written to.
- When a folder opens, the cursor is on its first conversation (or where you left it), so j/k and Enter work right away.

## 0.1.11 (2026-11-08)

- Check for Updates says what it's doing.

## 0.1.10 (2026-11-08)

- Add send-as addresses to an account and choose which one to send from.
- Replies proposed by AI agents go out from the send-as address the conversation reached, like yours do.

## 0.1.9 (2026-11-07)

- The "Sending" toast counts down, and has a Send now button.

## 0.1.8 (2026-11-07)

- The unread count shows on the app icon on Windows and Linux too.

## 0.1.7 (2026-11-07)

- The Mac app's Dock icon shows how many inbox messages are unread.

## 0.1.6 (2026-11-06)

- A fuller Help menu: Send Feedback, What's New, Check for Updates, and links to the website, privacy policy and terms.

## 0.1.5 (2026-11-06)

- A signed-out account is hard to miss: a banner with a Sign in button, and a notification if it stays signed out. Password accounts can enter a new password without being removed.
- Gmail mail shows up sooner, and the app checks for mail when you come back to the window.
- A link that goes somewhere other than it shows now asks when you click it. Mail from verified senders no longer gets a scam banner for this.

## 0.1.4 (2026-11-05)

- Smart folders: save a search and it appears under Mail.
- Deleted mail stays deleted, and the next conversation opens.
- A Google sign-in that doesn't allow Gmail access is refused with an explanation, instead of half working.

## 0.1.3 (2026-11-04)

- A conversation shows which of your addresses it reached.
- Moving the open conversation away opens the next one.
- Message previews show real text, not HTML codes like `&amp;`.

## 0.1.2 (2026-11-04)

- Accounts whose sign-in was revoked can sign in again.
- The Mac download itself is notarized by Apple, not only the app inside it.

## 0.1.1 (2026-11-03)

The first public release.

- HTML messages show right away, instead of waiting for every remote image to load.
- Sync no longer undoes changes that are still on their way to the server.

## 0.1.0 (2026-11-03)

A test build, not released to the public. What the first version can do:

- Mail, calendar and contacts for Gmail, Microsoft, and any IMAP/SMTP, JMAP, CalDAV or CardDAV account, kept on your computer.
- AI agents read your mail through the `~/Satchel` folder or MCP and can only propose changes, which you review.
- Attachments open in the app, and links that try to deceive are flagged.
- Calendar alerts, a reworked event editor with place suggestions, and favorite senders.
- Mail that expects a reply is told apart from lists and automated mail.
- Select conversations with Shift+click, Shift+Arrow or Cmd+A, and copy a conversation for AI.
- Installed apps update themselves from new releases.
