// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which attached pictures a message's HTML shows in place (0093).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts};

use crate::html::{MAX_HTML_BYTES, cap};

/// A Content-ID as [`shown_pictures`] gives it.
pub(crate) fn picture_id(cid: &str) -> String {
    cid.trim_matches(['<', '>']).to_ascii_lowercase()
}

/// The Content-IDs in `<img src="cid:…">`, the only place `sanitize_html`
/// puts a picture. Where the sanitizer might drop one, it isn't counted: a
/// picture listed as well as shown is better than one that's neither. Only
/// splits the HTML into tags, as every message synced comes through here and
/// building the tree takes minutes for HTML nested deeply on purpose.
pub(crate) fn shown_pictures(html: &str) -> HashSet<String> {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(cap(html, MAX_HTML_BYTES).0));
    let tok = Tokenizer::new(Sink::default(), TokenizerOpts::default());
    let _ = tok.feed(&input);
    tok.end();
    tok.sink.shown.take()
}

/// Elements a picture can safely follow or sit in. After any other (SVG,
/// MathML, `<select>`, `<template>`, unknown names) the sanitizer's tree may
/// leave it out, so every picture from there on is listed.
const PLAIN: &[&str] = &[
    "a", "abbr", "acronym", "address", "area", "article", "aside", "b", "base", "bdi", "bdo", "big", "blockquote", "body", "br", "button", "caption",
    "center", "cite", "code", "col", "colgroup", "dd", "del", "details", "dfn", "dir", "div", "dl", "dt", "em", "fieldset", "figcaption", "figure",
    "font", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "head", "header", "hr", "html", "i", "iframe", "img", "input", "ins", "kbd",
    "label", "legend", "li", "link", "main", "map", "mark", "menu", "meta", "nav", "nobr", "noembed", "noframes", "ol", "p", "plaintext", "pre", "q",
    "s", "samp", "script", "section", "small", "span", "strike", "strong", "style", "sub", "summary", "sup", "table", "tbody", "td", "textarea",
    "tfoot", "th", "thead", "time", "title", "tr", "tt", "u", "ul", "var", "wbr", "xmp",
];

#[derive(Default)]
struct Sink {
    shown: RefCell<HashSet<String>>,
    /// Something came up after which the sanitizer might drop a picture.
    unsure: Cell<bool>,
    /// The end of the text so far (styles too), as `url(` may come in pieces.
    tail: RefCell<String>,
}

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        match token {
            Token::TagToken(tag) => return self.tag(&tag),
            Token::CharacterTokens(s) if !self.unsure.get() => {
                let mut tail = self.tail.borrow_mut();
                tail.push_str(&s.to_ascii_lowercase());
                if open_url(&tail) {
                    self.unsure.set(true);
                }
                let keep = tail.char_indices().rev().nth(2).map_or(0, |(i, _)| i);
                tail.drain(..keep);
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

/// Whether lowercase text has a `url(` that isn't closed. The sanitizer
/// removes everything from there to the next `)`, tags included.
fn open_url(s: &str) -> bool {
    s.rfind("url(").is_some_and(|i| !s[i..].contains(')'))
}

impl Sink {
    fn tag(&self, t: &Tag) -> TokenSinkResult<()> {
        let name = &*t.name;
        if t.kind == TagKind::EndTag || self.unsure.get() {
            return TokenSinkResult::Continue;
        }
        // Outlook's own (`<o:p>`) are plain too.
        let plain = PLAIN.contains(&name) || name.contains(':');
        if !plain || t.attrs.iter().any(|a| &*a.name.local != "style" && open_url(&a.value.to_ascii_lowercase())) {
            self.unsure.set(true);
        }
        match name {
            "img" if !self.unsure.get() => {
                let src = t.attrs.iter().find(|a| &*a.name.local == "src").map(|a| a.value.trim().to_ascii_lowercase());
                if let Some(cid) = src.as_deref().and_then(|s| s.strip_prefix("cid:")) {
                    self.shown.borrow_mut().insert(cid.to_string());
                }
                TokenSinkResult::Continue
            }
            "script" => TokenSinkResult::RawData(RawKind::ScriptData),
            "title" | "textarea" => TokenSinkResult::RawData(RawKind::Rcdata),
            "style" | "iframe" | "noembed" | "noframes" | "xmp" => TokenSinkResult::RawData(RawKind::Rawtext),
            "plaintext" => TokenSinkResult::Plaintext,
            _ => TokenSinkResult::Continue,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{inline_data_urls, parse, sanitize_html, strip_attachments};

    fn part(head: &str, body: &str) -> String {
        format!("--b\r\nContent-Type: {head}\r\n\r\n{body}\r\n")
    }

    /// Names of the files a message lists; checks its stored copy agrees.
    fn listed(parts: &[String]) -> Vec<String> {
        let raw = format!("Subject: x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n{}--b--\r\n", parts.concat()).into_bytes();
        let names = |raw: &[u8]| parse(raw).unwrap().attachments.into_iter().filter(|a| !a.inline).map(|a| a.filename).collect::<Vec<_>>();
        if let Some(slim) = strip_attachments(&raw) {
            assert_eq!(names(&slim), names(&raw));
        }
        names(&raw)
    }

    fn picture(name: &str, cid: &str) -> String {
        part(&format!("image/png; name=\"{name}\"\r\nContent-Disposition: inline; filename=\"{name}\"\r\nContent-ID: <{cid}>"), "PNG")
    }

    #[test]
    fn only_what_the_message_shows_is_left_out() {
        let html = |h: &str| part("text/html", h);
        let pdf = part("application/pdf; name=\"a.pdf\"\r\nContent-Disposition: inline; filename=\"a.pdf\"\r\nContent-ID: <pdf>", "PDF");
        assert_eq!(listed(&[part("text/plain", "Hi"), pdf.clone()]), ["a.pdf"]);
        assert_eq!(listed(&[html("<img src=cid:pdf>"), pdf]), ["a.pdf"], "only pictures show in place");
        let shown = html("<p><IMG SRC=\" CID:Logo@x&#46;test \"></p>");
        assert!(listed(&[shown, picture("l.png", "logo@X.test")]).is_empty());
        for h in ["<p>Hi</p>", "<!-- <img src=cid:l> -->", "<style><img src=cid:l></style>", "<p>cid:l</p>", "<img src=cid:l2>", "<div style=\"background:url(cid:l)\">x</div>"] {
            assert_eq!(listed(&[html(h), picture("l.png", "l")]), ["l.png"], "{h}");
        }
        assert_eq!(listed(&[part("text/plain", "Hi"), picture("l.png", "l")]), ["l.png"], "no HTML to show it");
        // The HTML shows the first of two with one id.
        assert_eq!(listed(&[html("<img src=cid:l>"), picture("one.png", "l"), picture("two.png", "l")]), ["two.png"]);
        // Marked as a file: listed even when it's also shown.
        let file = part("image/png\r\nContent-Disposition: attachment; filename=\"f.png\"\r\nContent-ID: <l>", "PNG");
        assert_eq!(listed(&[html("<img src=cid:l>"), file]), ["f.png"]);
        let email = part("message/rfc822\r\nContent-Disposition: inline", "Subject: inner\r\n\r\nHi");
        assert_eq!(listed(&[part("text/plain", "Hi"), email]).len(), 1);
    }

    #[test]
    fn a_picture_left_out_is_always_shown() {
        for h in ["<img src=cid:l>", "<image src=cid:l>", "<img src='cid:%6c'>", "<noscript><img src=cid:l></noscript>", "<svg><img src=cid:l></svg>", "<title><img src=cid:l></title>", "<textarea><img src=cid:l></textarea>", "<table><img src=cid:l></table>", "<iframe><img src=cid:l></iframe>", "<select><img src=cid:l></select>", "<template><img src=cid:l></template>", "<a href=x><img alt=y src=cid:l></a>", "<xmp><img src=cid:l></xmp>", "<math><img src=cid:l></math>", "<object><img src=cid:l></object>", "<plaintext><img src=cid:l>", "<noembed><img src=cid:l></noembed>", "<svg></p><img src=cid:l>", "<template><template></template><img src=cid:l></template>", "<img src=x src=cid:l>", "<![CDATA[<img src=cid:l>]]>", "<head><img src=cid:l></head>", "<p>data:image/x-shown;0;</p><!--cid:l-->", "<p>use url( here</p><img src=cid:l>", "<p>ur&#108;<!-- -->&#40; </p><img src=cid:l>", "<b title='url('>x</b><img src=cid:l>", "<img alt='url(' src=cid:l>", "<mi><img src=cid:l>", "<desc><img src=cid:l></desc>", "<template></svg><img src=cid:l>", "<svg><![CDATA[></svg><img src=cid:l>", "<g><img src=cid:l>", "<mrow><img src=cid:l>", "<path><img src=cid:l>"] {
            let parts = [part("text/html", h), picture("l.png", "l")];
            let raw = format!("MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n{}--b--\r\n", parts.concat()).into_bytes();
            let shows = sanitize_html(&parse(&raw).unwrap().html.unwrap(), false, &inline_data_urls(&raw)).html.contains("data:image/png");
            assert!(shows || !listed(&parts).is_empty(), "neither shown nor listed: {h}");
        }
    }

    #[test]
    fn a_picture_is_never_lost_in_random_html() {
        const BITS: &[&str] = &[
            "<img src=cid:l>", "<div>", "</div>", "<p>", "</p>", "<table>", "<tr>", "<td>", "</td>", "</table>", "<a href=x>", "</a>", "<style>", "</style>", "<title>", "</title>", "<select>", "</select>", "<svg>", "</svg>", "<math>",
            "<mtext>", "<g>", "<o:p>", "</o:p>", "<template>", "</template>", "<noscript>", "</noscript>", "<textarea>", "</textarea>", "<button>", "<form>", "<head>", "<body>", "<frameset>", "<!--", "-->", "<![CDATA[", "]]>", "url(", ")", "'", "\"", ">", "<b title='", "<script>", "</script>", "<li>", "<h1>", "<br>",
        ];
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut counted = 0;
        for _ in 0..20_000 {
            let mut h = String::new();
            for _ in 0..next(9) {
                h.push_str(BITS[next(BITS.len())]);
            }
            h.push_str("<img src=cid:l>");
            if super::shown_pictures(&h).contains("l") {
                counted += 1;
                let html = sanitize_html(&h, false, &[("l".into(), "data:image/png;base64,UE5H".into())]).html;
                assert!(html.contains("data:image/png"), "neither shown nor listed: {h}");
            }
        }
        assert!(counted > 5_000, "{counted}");
    }

    #[test]
    fn ordinary_mail_leaves_its_pictures_out() {
        for h in ["<table><tr><td><a href=x><img width=1 src=\"cid:l\"></a></td></tr></table>", "<html><head><title>x</title><style>p{}</style></head><body><blockquote><img src='CID:L'/></blockquote>", "<style>p{background:url(x)} b{</style><p>curl(1) url(x) :) <img src=cid:l>", "<p style=\"background:url('x')\">x</p><img src=cid:l>", "<p class=MsoNormal>Hi<o:p></o:p></p><img src=cid:l>"] {
            assert!(listed(&[part("text/html", h), picture("l.png", "l")]).is_empty(), "{h}");
        }
    }

    #[test]
    fn deeply_nested_html_is_read_quickly() {
        let html = format!("<img src=cid:l>{}", "<div>".repeat(200_000));
        let start = std::time::Instant::now();
        assert!(listed(&[part("text/html", &html), picture("l.png", "l")]).is_empty());
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "{:?}", start.elapsed());
    }

    #[test]
    fn only_an_amp_version_is_left_out() {
        assert!(listed(&[part("text/plain", "Hi"), part("text/x-amp-html", "<p>x</p>")]).is_empty());
        assert_eq!(listed(&[part("text/plain", "Hi"), part("text/x-amp-html\r\nContent-Disposition: attachment; filename=\"n.html\"", "<p>x</p>")]), ["n.html"]);
    }
}
