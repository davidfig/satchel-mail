// SPDX-License-Identifier: MIT OR Apache-2.0
//! Forwarded mail: what a forward passes on is the point of it, not history
//! to strip. A reply's quote repeats an earlier message in the thread; a
//! forward's usually has nothing earlier to repeat.

use crate::text::{is_attribution_line, quote_starts_at};

/// The label the forwarded part is shown under, whatever the client wrote.
pub const FORWARD_LABEL: &str = "---------- Forwarded message ----------";

/// Whether the subject says the message is a forward: its first prefix is
/// Fwd:/Fw: (or the German WG:, French TR:, Spanish RV:). "Re: Fwd: x" is a
/// reply to a forward.
pub fn is_forward_subject(subject: &str) -> bool {
    let lower = subject.trim_start().to_ascii_lowercase();
    ["fwd:", "fw:", "fwd :", "fw :", "wg:", "tr:", "rv:"].iter().any(|p| lower.starts_with(p))
}

/// Lines that open a forwarded message in any client: Gmail's, Apple
/// Mail's, Thunderbird's.
fn is_forward_marker(line: &str) -> bool {
    let l = line.trim().trim_matches('-').trim().to_ascii_lowercase();
    l == "forwarded message" || l == "begin forwarded message:"
}

/// What a message added, like [`crate::strip_quotes`], but a forward keeps
/// what it forwards, under [`FORWARD_LABEL`] with its From/Date/Subject.
/// Quotes before the forward (a reply's) are still stripped, and so is
/// quoted history after an Outlook header block unless the subject says
/// it's a forward: Outlook marks replies and forwards the same way.
pub fn strip_history(text: &str, subject: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let Some(start) = forward_start(&lines, is_forward_subject(subject)) else { return crate::strip_quotes(text) };
    let own = crate::strip_quotes(&lines[..start].join("\n"));
    let fwd = forwarded(&lines[start..]);
    if own.trim().is_empty() { fwd } else { format!("{own}\n\n{fwd}") }
}

/// The line the forwarded part starts on, if the message forwards one
/// before any quoted reply starts.
fn forward_start(lines: &[&str], forward_subject: bool) -> Option<usize> {
    for i in 0..lines.len() {
        if is_forward_marker(lines[i]) {
            return Some(i);
        }
        if is_attribution_line(lines[i]) || quote_starts_at(lines, i) {
            // "On X wrote:" (and its translations) only ever starts a reply's
            // quote; Outlook's dividers and header blocks start either.
            let l = lines[i].trim();
            let reply = l.starts_with("On ") || (is_attribution_line(l) && l != "-----Original Message-----");
            return (forward_subject && !reply).then_some(i);
        }
    }
    None
}

/// The forwarded part: the label, then its header lines and text. The
/// client's own divider goes, and so does one level of "> " when the whole
/// part is quoted that way (as some clients send it).
fn forwarded(lines: &[&str]) -> String {
    let first = lines[0].trim();
    let divider = is_forward_marker(first) || first == "-----Original Message-----" || (first.len() >= 20 && first.chars().all(|c| c == '_'));
    let rest = if divider { &lines[1..] } else { lines };
    let quoted = rest.iter().filter(|l| !l.trim().is_empty()).all(|l| l.trim_start().starts_with('>'));
    let mut out = vec![FORWARD_LABEL.to_string()];
    for l in rest.iter().skip_while(|l| l.trim().is_empty()) {
        let l = if quoted { l.trim_start().strip_prefix('>').map(|r| r.strip_prefix(' ').unwrap_or(r)).unwrap_or(l) } else { l };
        out.push(l.to_string());
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "Andrew Villeneuve is a Redmond-based photographer.\n\nHis favorite subjects are the Southern Alps.";

    #[test]
    fn outlook_forwards_keep_what_they_forward() {
        let text = format!(
            "Bio for Artist\n________________________________\nFrom: Andrew <av@x.test>\nSent: Tuesday, December 8, 2026 5:12 PM\nTo: Julie <j@x.test>\nSubject: Biography\n\n{BODY}\n"
        );
        assert_eq!(
            strip_history(&text, "Fw: Biography"),
            format!("Bio for Artist\n\n{FORWARD_LABEL}\nFrom: Andrew <av@x.test>\nSent: Tuesday, December 8, 2026 5:12 PM\nTo: Julie <j@x.test>\nSubject: Biography\n\n{BODY}")
        );
        // Outlook's HTML part, as text: bold headers after a rule.
        let html_text = format!("FYI\n\n**From:** Andrew <av@x.test>\n**Sent:** Tuesday\n**Subject:** Biography\n\n{BODY}");
        assert!(strip_history(&html_text, "FW: Biography").ends_with(BODY));
        // Old Outlook.
        let old = format!("See below.\n\n-----Original Message-----\nFrom: Andrew\nSent: Tuesday\n\n{BODY}");
        assert_eq!(strip_history(&old, "FW: Biography"), format!("See below.\n\n{FORWARD_LABEL}\nFrom: Andrew\nSent: Tuesday\n\n{BODY}"));
    }

    #[test]
    fn gmail_forwards_keep_what_they_forward() {
        let text = format!(
            "Have a look.\n\n---------- Forwarded message ---------\nFrom: Andrew <av@x.test>\nDate: Tue, Dec 8, 2026 at 5:12 PM\nSubject: Biography\nTo: <j@x.test>\n\n\n{BODY}\n\n-- \nJulie\n"
        );
        let out = strip_history(&text, "Fwd: Biography");
        assert!(out.starts_with(&format!("Have a look.\n\n{FORWARD_LABEL}\nFrom: Andrew <av@x.test>\nDate:")), "{out}");
        assert!(out.contains(BODY), "{out}");
        // No note of its own, and a subject that doesn't say Fwd.
        let bare = format!("---------- Forwarded message ---------\nFrom: Andrew\n\n{BODY}");
        assert_eq!(strip_history(&bare, "Biography"), format!("{FORWARD_LABEL}\nFrom: Andrew\n\n{BODY}"));
    }

    #[test]
    fn apple_mail_forwards_keep_what_they_forward() {
        let text = format!("For the site\n\nBegin forwarded message:\n\nFrom: Andrew <av@x.test>\nSubject: Biography\nDate: December 8, 2026 at 5:12:00 PM PST\nTo: Julie <j@x.test>\n\n{BODY}\n");
        assert_eq!(
            strip_history(&text, "Fwd: Biography"),
            format!("For the site\n\n{FORWARD_LABEL}\nFrom: Andrew <av@x.test>\nSubject: Biography\nDate: December 8, 2026 at 5:12:00 PM PST\nTo: Julie <j@x.test>\n\n{BODY}")
        );
        // Sent quoted.
        let quoted = "Begin forwarded message:\n\n> From: Andrew\n> Subject: Biography\n> \n> Line one.\n> Line two.\n";
        assert_eq!(strip_history(quoted, "Fwd: Biography"), format!("{FORWARD_LABEL}\nFrom: Andrew\nSubject: Biography\n\nLine one.\nLine two."));
    }

    #[test]
    fn replies_are_still_stripped() {
        let outlook = "Works for me.\n\n________________________________\nFrom: Bob <bob@x.test>\nSent: Monday\nTo: Alice\n\nOld text\n";
        assert_eq!(strip_history(outlook, "RE: Lunch"), "Works for me.");
        let gmail = "Thanks!\n\nOn Tue, Dec 8, 2026 at 5:12 PM Julie <j@x.test> wrote:\n> Bio for Artist\n>\n> ---------- Forwarded message ---------\n> From: Andrew\n";
        assert_eq!(strip_history(gmail, "Re: Fwd: Biography"), "Thanks!", "a reply to a forward quotes it");
        // A reply quoting a forward, with Outlook's block first.
        let outlook_fwd = "Got it.\n\nFrom: Julie <j@x.test>\nSent: Tuesday\nSubject: Fw: Biography\n\nBio for Artist\n";
        assert_eq!(strip_history(outlook_fwd, "RE: Fw: Biography"), "Got it.");
        assert!(!is_forward_subject("Re: Fwd: x") && is_forward_subject("FW: x") && is_forward_subject("Fwd: x"));
    }
}
