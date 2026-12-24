// SPDX-License-Identifier: MIT OR Apache-2.0
//! Text helpers: quoting, snippets and subjects.

use super::*;

pub(crate) fn is_attribution_line(line: &str) -> bool {
    let l = line.trim();
    (l.starts_with("On ") && l.ends_with("wrote:"))
        || (l.starts_with("Le ") && l.ends_with("a écrit :"))
        || (l.starts_with("Am ") && l.ends_with("schrieb:"))
        || l == "-----Original Message-----"
        || l.starts_with("---------- Forwarded message")
}

/// Where quoted history starts at line `i`, beyond what one line shows: an
/// "On X wrote:" wrapped over two or three lines, an Outlook rule (a line of
/// underscores) or an Outlook header block ("From: …" then "Sent: …").
pub(crate) fn quote_starts_at(lines: &[&str], i: usize) -> bool {
    let l = lines[i].trim();
    if l.len() >= 20 && l.chars().all(|c| c == '_') {
        return true;
    }
    let next = || lines[i + 1..].iter().map(|l| l.trim()).filter(|l| !l.is_empty()).take(2);
    if l.starts_with("On ") && !l.ends_with('.') {
        let mut joined = l.to_string();
        for n in lines[i + 1..].iter().take(2) {
            joined.push(' ');
            joined.push_str(n.trim());
            if is_attribution_line(&joined) {
                return true;
            }
        }
    }
    let l = l.trim_start_matches('*');
    (l.starts_with("From:") || l.starts_with("De :") || l.starts_with("Von:"))
        && next().any(|n| {
            let n = n.trim_start_matches('*');
            n.starts_with("Sent:") || n.starts_with("Date:") || n.starts_with("Envoyé :") || n.starts_with("Gesendet:")
        })
}

/// Remove quoted history ("> ..." lines, "On X wrote:" attributions and
/// Outlook header blocks) and trailing signatures, leaving what this message
/// actually added.
pub fn strip_quotes(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<&str> = vec![];
    for (i, &line) in lines.iter().enumerate() {
        if is_attribution_line(line) || quote_starts_at(&lines, i) {
            break;
        }
        if line.trim_start().starts_with('>') {
            continue;
        }
        if line == "-- " {
            break;
        }
        out.push(line);
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

pub fn make_snippet(text: &str) -> String {
    let stripped = strip_quotes(text);
    let source = if stripped.trim().is_empty() { text } else { &stripped };
    truncate_chars(&preview_text(source), 200)
}

/// One line of readable text for a preview. Plain-text parts and server
/// previews can hold literal HTML character references (`&zwnj;`, `&#847;`),
/// so they're decoded with the full HTML table, invisible padding is dropped
/// and whitespace collapsed. `<` is kept as text, unless the whole thing is
/// HTML markup some sender put in the plain-text part.
pub fn preview_text(text: &str) -> String {
    /// A preview needs only the start, even of a very long message.
    const MAX_SCANNED: usize = 64 * 1024;
    let start = &text[..text.floor_char_boundary(MAX_SCANNED)];
    let text = if looks_like_html(start) { html_to_text(start) } else { html_to_text(&start.replace('<', "&lt;")) };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether "plain text" is really HTML markup: it opens with a doctype, a
/// comment or a common HTML tag. Some senders put their HTML in the
/// text/plain part, which would otherwise show as raw tags.
pub fn looks_like_html(text: &str) -> bool {
    const TAGS: &[&str] = &[
        "html", "head", "body", "meta", "style", "table", "tbody", "tr", "td", "div", "p", "span", "center", "font", "br", "a", "b", "i",
        "img", "h1", "h2", "h3", "h4", "ul", "ol", "li", "section", "header",
    ];
    let t = text.trim_start_matches(|c: char| c.is_whitespace() || is_hidden_char(c));
    let Some(rest) = t.strip_prefix('<') else { return false };
    let lower = rest.get(..9).unwrap_or(rest).to_ascii_lowercase();
    if lower.starts_with("!doctype") || lower.starts_with("!--") {
        return true;
    }
    let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    let after = rest[name.len()..].chars().next();
    TAGS.contains(&name.as_str()) && matches!(after, Some('>' | '/') | Some(' ' | '\t' | '\r' | '\n')) && t.contains('>')
}

pub fn truncate_chars(s: &str, n: usize) -> String {
    match s.char_indices().nth(n) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// Strip leading Re:/Fwd:/AW:/etc for thread grouping.
pub fn normalize_subject(s: &str) -> String {
    let mut s = s.trim();
    loop {
        let lower = s.to_ascii_lowercase();
        let mut changed = false;
        for p in ["re:", "fwd:", "fw:", "aw:", "wg:", "sv:", "vs:", "re :", "fwd :"] {
            if lower.starts_with(p) {
                s = s[p.len()..].trim_start();
                changed = true;
                break;
            }
        }
        if lower.starts_with("re[")
            && let Some(i) = s.find("]:") {
                s = s[i + 2..].trim_start();
                changed = true;
            }
        if !changed {
            break;
        }
    }
    s.to_string()
}

pub fn reply_subject(s: &str) -> String {
    let n = normalize_subject(s);
    format!("Re: {n}")
}

pub fn forward_subject(s: &str) -> String {
    let n = normalize_subject(s);
    format!("Fwd: {n}")
}

pub fn quote_for_reply(text: &str, from: Option<&Address>, date: Option<DateTime<Utc>>) -> String {
    let mut out = format!("\n\n{}\n", reply_line(from, date));
    for line in text.lines() {
        if line.starts_with('>') {
            out.push('>');
        } else {
            out.push_str("> ");
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// "On …, Bob wrote:", the line above a reply's quote.
pub(crate) fn reply_line(from: Option<&Address>, date: Option<DateTime<Utc>>) -> String {
    let who = from.map(|a| a.display()).unwrap_or_else(|| "someone".into());
    let when = date
        .map(|d| d.format("%a, %b %-d, %Y at %-I:%M %p UTC").to_string())
        .unwrap_or_default();
    format!("On {when}, {who} wrote:")
}

pub fn forward_body(p: &Parsed) -> String {
    format!("\n\n{}\n{}", forward_header(p), p.text)
}

/// The divider and From/Date/Subject/To lines above a forwarded message.
pub(crate) fn forward_header(p: &Parsed) -> String {
    let mut out = String::from("---------- Forwarded message ---------\n");
    if let Some(f) = &p.from {
        out.push_str(&format!("From: {}\n", f.display()));
    }
    if let Some(d) = p.date {
        out.push_str(&format!("Date: {}\n", d.to_rfc2822()));
    }
    out.push_str(&format!("Subject: {}\n", p.subject));
    if !p.to.is_empty() {
        out.push_str(&format!(
            "To: {}\n",
            p.to.iter().map(|a| a.display()).collect::<Vec<_>>().join(", ")
        ));
    }
    out
}
