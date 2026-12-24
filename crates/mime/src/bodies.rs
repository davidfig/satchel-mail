// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message's own text, from every part that holds some of it (0092). Mail
//! apps split the text around a file placed in the middle, and servers and
//! mailing lists add banners and footers as parts of their own.

use mail_parser::{Message, MessagePart, MimeHeaders, PartType};

use crate::{escape_html, html_to_text, looks_like_html};

/// The body parts to show, in order, as text and as HTML.
pub(crate) struct Bodies<'a> {
    text: Vec<&'a MessagePart<'a>>,
    html: Vec<&'a MessagePart<'a>>,
    past_first: bool,
}

impl<'a> Bodies<'a> {
    pub fn of(msg: &'a Message<'a>) -> Self {
        let in_html = readable(msg, &msg.html_body);
        let html = chosen(msg, &in_html, None);
        let text = chosen(msg, &readable(msg, &msg.text_body), Some(&html));
        let ids = |keep: &[bool]| (0..keep.len() as u32).filter(|i| keep[*i as usize]).collect::<Vec<_>>();
        let (text, html) = (ids(&text), ids(&html));
        let past = |ids: &[u32], listed: &[u32]| !ids.is_empty() && ids != listed.get(..1).unwrap_or_default();
        Self {
            past_first: past(&text, &msg.text_body) || past(&html, &msg.html_body),
            text: text.into_iter().filter_map(|id| msg.part(id)).collect(),
            html: html.into_iter().filter_map(|id| msg.part(id)).collect(),
        }
    }

    /// Whether any of it comes from a part other than the first one listed.
    pub fn past_first(&self) -> bool {
        self.past_first
    }

    /// The HTML, if any part is HTML. Plain parts among several are kept as
    /// preformatted text.
    pub fn html(&self) -> Option<String> {
        if !self.html.iter().any(|p| p.is_text_html()) {
            return None;
        }
        if let [only] = self.html[..] {
            return only.text_contents().map(String::from);
        }
        let part = |p: &&MessagePart| {
            let t = p.text_contents().unwrap_or_default();
            if p.is_text_html() || looks_like_html(t) {
                format!("<div>{t}</div>")
            } else {
                format!("<pre style=\"font:inherit;white-space:pre-wrap;overflow-wrap:anywhere\">{}</pre>", escape_html(t.trim()))
            }
        };
        Some(self.html.iter().map(part).collect::<Vec<_>>().join("\n"))
    }

    /// The text, read from `html` where there is no usable plain part.
    pub fn text(&self, html: Option<&str>) -> String {
        match self.text[..] {
            [] => html.map(html_to_text).unwrap_or_default(),
            // HTML sent as the plain-text part: read the real HTML part if
            // there is one, or else this one as HTML.
            [only] => match only.text_contents().unwrap_or_default() {
                t if only.is_text_html() => html_to_text(t),
                t if looks_like_html(t) => html_to_text(html.unwrap_or(t)),
                t => t.to_string(),
            },
            _ => {
                let part = |p: &&MessagePart| match p.text_contents().unwrap_or_default() {
                    t if p.is_text_html() || looks_like_html(t) => html_to_text(t),
                    t => t.trim_end().to_string(),
                };
                self.text.iter().map(part).filter(|t| !t.trim().is_empty()).collect::<Vec<_>>().join("\n\n")
            }
        }
    }
}

/// Which of the message's parts, by id, are in `listed` and hold text.
fn readable(msg: &Message, listed: &[u32]) -> Vec<bool> {
    let mut out = vec![false; msg.parts.len()];
    for id in listed {
        if let Some(PartType::Text(t) | PartType::Html(t)) = msg.part(*id).map(|p| &p.body) {
            out[*id as usize] = !t.trim().is_empty();
        }
    }
    out
}

/// The `readable` parts to show: only the first version where an alternative
/// offers several. An alternative with none takes its parts from `instead`,
/// so a blank plain version gives way to the HTML one. A multipart comes
/// before its parts, so one pass each way does, however many there are.
fn chosen(msg: &Message, readable: &[bool], instead: Option<&[bool]>) -> Vec<bool> {
    let sub = |id: usize| match &msg.parts[id].body {
        PartType::Multipart(sub) => &sub[..],
        _ => &[],
    };
    // Whether a part, or any part inside it, is readable.
    let mut holds = readable.to_vec();
    for id in (0..holds.len()).rev() {
        holds[id] |= sub(id).iter().any(|s| holds[*s as usize]);
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Use {
        Own,
        Instead,
        Skip,
    }
    let mut use_ = vec![Use::Own; holds.len()];
    for id in 0..holds.len() {
        let alternative = msg.parts[id].is_content_type("multipart", "alternative");
        if alternative && !holds[id] && use_[id] == Use::Own && instead.is_some() {
            use_[id] = Use::Instead;
        }
        let mut found = false;
        for s in sub(id) {
            let s = *s as usize;
            use_[s] = if alternative && use_[id] == Use::Own && found { Use::Skip } else { use_[id] };
            found |= holds[s];
        }
    }
    (0..holds.len())
        .map(|id| match use_[id] {
            Use::Own => readable[id],
            Use::Instead => instead.is_some_and(|i| i[id]),
            Use::Skip => false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::{Parsed, parse, sanitize_html, strip_attachments};

    fn part(head: &str, body: &str) -> String {
        format!("Content-Type: {head}\r\n\r\n{body}\r\n")
    }

    fn multi(kind: &str, b: &str, parts: &[String]) -> String {
        let parts: String = parts.iter().map(|p| format!("--{b}\r\n{p}")).collect();
        format!("Content-Type: multipart/{kind}; boundary={b}\r\n\r\n{parts}--{b}--\r\n")
    }

    fn pdf() -> String {
        part("application/pdf; name=\"a.pdf\"\r\nContent-Disposition: inline; filename=\"a.pdf\"", &"PDF".repeat(99))
    }

    fn read(body: &str) -> Parsed {
        let raw = format!("Subject: x\r\nMIME-Version: 1.0\r\n{body}").into_bytes();
        let p = parse(&raw).unwrap();
        if let Some(slim) = strip_attachments(&raw) {
            let s = parse(&slim).unwrap();
            assert_eq!((&s.text, &s.html), (&p.text, &p.html), "the stored copy reads the same");
        }
        p
    }

    #[test]
    fn text_after_a_file_is_kept() {
        let p = read(&multi("mixed", "m", &[part("text/plain", "BEFORE"), pdf(), part("text/plain", "AFTER")]));
        assert_eq!((p.text.as_str(), p.snippet.as_str(), p.html, p.past_first), ("BEFORE\n\nAFTER", "BEFORE AFTER", None, true));
        assert_eq!(p.attachments.len(), 1);

        let p = read(&multi("mixed", "m", &[part("text/html", "<html><body><b>BEFORE</b></body></html>"), pdf(), part("text/html", "<html><body>AFTER</body></html>")]));
        assert_eq!(p.text, "BEFORE\n\nAFTER");
        let shown = sanitize_html(&p.html.unwrap(), false, &[]).html;
        assert!(shown.contains("<b>BEFORE</b>") && shown.contains("AFTER"), "{shown}");
    }

    #[test]
    fn apple_mails_alternative_shows_every_html_part_once() {
        let html = multi("mixed", "m", &[part("text/html", "<div>BEFORE</div>"), pdf(), part("text/html", "<div>AFTER</div>")]);
        let p = read(&multi("alternative", "a", &[part("text/plain", "BEFORE\r\n\r\nAFTER"), html]));
        assert_eq!(p.text.split_whitespace().collect::<Vec<_>>(), ["BEFORE", "AFTER"]);
        let html = p.html.unwrap();
        assert_eq!((html.matches("BEFORE").count(), html.matches("AFTER").count()), (1, 1), "{html}");
    }

    #[test]
    fn banners_and_footers_join_the_message() {
        let both = multi("alternative", "a", &[part("text/plain", "Hello"), part("text/html", "<p>Hello</p>")]);
        let p = read(&multi("mixed", "m", &[part("text/plain", "EXTERNAL SENDER"), both, part("text/plain", "-- list <list@x.test>\r\nLeave: a & b")]));
        assert_eq!(p.text, "EXTERNAL SENDER\n\nHello\n\n-- list <list@x.test>\r\nLeave: a & b");
        let shown = sanitize_html(&p.html.unwrap(), false, &[]).html;
        assert!(shown.contains("EXTERNAL SENDER") && shown.contains("<p>Hello</p>"), "{shown}");
        assert!(shown.contains("&lt;list@x.test&gt;\r\nLeave: a &amp; b") || shown.contains("&lt;list@x.test&gt;\nLeave: a &amp; b"), "{shown}");
    }

    #[test]
    fn a_picture_first_does_not_hide_the_text() {
        let p = read(&multi("mixed", "m", &[part("image/png", "PNG"), part("text/plain", "Hello")]));
        assert_eq!((p.text.trim(), p.past_first), ("Hello", true));
        assert_eq!(p.attachments.len(), 1);
        let p = read(&multi("mixed", "m", &[part("text/plain", " "), part("image/png", "PNG"), part("text/plain", "AFTER")]));
        assert_eq!((p.text.trim(), p.past_first), ("AFTER", true));
    }

    #[test]
    fn a_blank_plain_version_gives_way_to_the_html_one() {
        let both = multi("alternative", "a", &[part("text/plain", " "), part("text/html", "<p>THE MESSAGE</p>")]);
        let p = read(&multi("mixed", "m", &[both.clone(), part("text/plain", "-- list footer")]));
        assert_eq!(p.text, "THE MESSAGE\n\n-- list footer");
        let p = read(&multi("mixed", "m", &[part("text/plain", "EXTERNAL"), both.clone()]));
        assert_eq!(p.text, "EXTERNAL\n\nTHE MESSAGE");
        assert_eq!(read(&both).text, "THE MESSAGE");
    }

    #[test]
    fn many_parts_are_read_in_linear_time() {
        let parts = vec![part("text/plain", "x"); 40_000];
        let start = std::time::Instant::now();
        assert_eq!(read(&multi("alternative", "a", &parts)).text.trim(), "x");
        assert!(read(&multi("mixed", "a", &parts)).text.len() > 80_000);
        let nested = (0..3000).fold(part("text/plain", "deep"), |inner, i| multi("alternative", &format!("n{i}x"), &[inner]));
        assert_eq!(read(&nested).text.trim(), "deep");
        assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
    }

    #[test]
    fn versions_of_the_same_text_show_once() {
        let p = read(&multi("alternative", "a", &[part("text/plain", "One"), part("text/plain", "Uno"), part("text/html", "<p>One</p>"), part("text/html", "<p>Uno</p>")]));
        assert_eq!((p.text.trim(), p.html.as_deref().map(str::trim), p.past_first), ("One", Some("<p>One</p>"), false));
    }

    #[test]
    fn attached_text_files_stay_attachments() {
        let file = part("text/plain; name=\"notes.txt\"\r\nContent-Disposition: attachment; filename=\"notes.txt\"", "NOTES");
        let p = read(&multi("mixed", "m", &[part("text/plain", "Hello"), file]));
        assert_eq!((p.text.trim(), p.past_first, p.attachments.len()), ("Hello", false, 1));
    }
}
