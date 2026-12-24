// SPDX-License-Identifier: MIT OR Apache-2.0
//! The message a reply or forward passes on, with its layout and pictures
//! (0094).

use std::borrow::Cow;

use mail_parser::{MessageParser, MimeHeaders};
use satchel_api::Attachment;

use crate::html::{map_style_blocks, sanitize};
use crate::pictures::picture_id;
use crate::text::{forward_header, reply_line};
use crate::{Parsed, Picture, css, escape_html, has_formatting, new_message_id, parse, text_to_html};

/// The class around a quoted original; its CSS applies only inside.
const SCOPE: &str = "satchel-original";

/// On the box around that, which its CSS can't reach: whatever it draws stays
/// off what was typed above, and wide layouts scroll.
const CLIP: &str = "overflow-x:auto;overflow-y:hidden";
/// The original's CSS may size its `<body>`, which would now cut it short.
const WHOLE: &str = "height:auto!important;max-height:none!important";

/// An original's HTML, ready to go inside a message.
#[derive(Debug, Clone, Default)]
pub struct Quoted {
    pub html: String,
    /// Its style blocks, limited to the quote. For the document's `<head>`:
    /// Gmail ignores them anywhere else.
    pub css: String,
    pub pictures: Vec<QuotedPicture>,
}

#[derive(Debug, Clone)]
pub struct QuotedPicture {
    /// Which of the original's attachments it is.
    pub attachment_id: String,
    pub picture: Picture,
}

/// Whether passing this HTML on as plain text would lose something. Counts
/// any style block, as what it does isn't read (see `has_formatting`).
pub fn needs_html(html: &str) -> bool {
    has_formatting(html) || html.to_ascii_lowercase().contains("<style")
}

/// `p`'s HTML (or its text, if it has none), cleaned up and with new ids for
/// the pictures it shows, taken from `raw`. Pictures on other servers stay
/// where they are. The caller puts it in a [`reply_block`] or [`forward_block`].
pub fn quote_original(raw: &[u8], p: &Parsed) -> Quoted {
    let Some(html) = &p.html else { return Quoted { html: text_to_html(&p.text), ..Default::default() } };
    let (clean, pictures) = with_pictures(raw, p, |inline| sanitize(html, true, inline, true).html);
    let mut css = String::new();
    let body = map_style_blocks(&clean, |block| {
        css.push_str(&css::scoped(block, SCOPE));
        Cow::Borrowed("")
    });
    Quoted { html: body.replace("<style></style>", ""), css, pictures }
}

/// Whether a stored copy lacks a picture its HTML may show, where the HTML
/// would be quoted.
pub fn lacks_pictures(raw: &[u8]) -> bool {
    let Some(html) = parse(raw).and_then(|p| p.html).filter(|h| needs_html(h)) else { return false };
    let html = html.to_ascii_lowercase();
    MessageParser::default().parse(raw).is_some_and(|m| {
        m.attachments().any(|a| {
            a.contents().is_empty()
                && a.content_type().is_some_and(|c| c.ctype().eq_ignore_ascii_case("image"))
                && a.content_id().is_some_and(|c| html.contains(&format!("cid:{}", picture_id(c))))
        })
    })
}

/// `p`'s HTML as `clean` makes it, given a new `cid:` address for each
/// attached picture's Content-ID, and the pictures the result shows.
pub(crate) fn with_pictures(raw: &[u8], p: &Parsed, clean: impl FnOnce(&[(String, String)]) -> String) -> (String, Vec<QuotedPicture>) {
    let mut found: Vec<(&Attachment, String, String)> = vec![];
    for a in p.attachments.iter().filter(|a| a.mime_type.starts_with("image/")) {
        // Of two with one Content-ID, the first is shown.
        if let Some(cid) = a.content_id.as_deref().map(|c| c.trim_matches(['<', '>']))
            && !found.iter().any(|(_, c, _)| c.eq_ignore_ascii_case(cid))
        {
            found.push((a, cid.to_string(), new_message_id(&format!("{}.satchel", a.id))));
        }
    }
    let inline: Vec<(String, String)> = found.iter().map(|(_, old, new)| (old.clone(), format!("cid:{new}"))).collect();
    let html = clean(&inline);
    let msg = MessageParser::default().parse(raw);
    let pictures = found
        .into_iter()
        .filter(|(_, _, new)| html.contains(&format!("\"cid:{new}\"")))
        .filter_map(|(a, _, new)| {
            let data = msg.as_ref()?.attachments().nth(a.id.parse().ok()?)?.contents().to_vec();
            if data.is_empty() {
                return None;
            }
            let (filename, mime_type) = (a.filename.clone(), a.mime_type.clone());
            Some(QuotedPicture { attachment_id: a.id.clone(), picture: Picture { content_id: new, filename, mime_type, data } })
        })
        .collect();
    (html, pictures)
}

/// `html` under "On …, Bob wrote:", as mail apps mark a reply's quote.
pub fn reply_block(p: &Parsed, html: &str) -> String {
    format!(
        "<br><div class=\"gmail_quote\"><div class=\"gmail_attr\">{}</div><blockquote type=\"cite\" class=\"gmail_quote\" style=\"margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex\"><div style=\"{CLIP}\"><div class=\"{SCOPE}\" style=\"{WHOLE}\">{html}</div></div></blockquote></div>",
        escape_html(&reply_line(p.from.as_ref(), p.date))
    )
}

/// `html` under a forward's divider and From/Date/Subject/To lines.
pub fn forward_block(p: &Parsed, html: &str) -> String {
    format!("<br><div>{}</div><br><div style=\"{CLIP}\"><div class=\"{SCOPE}\" style=\"{WHOLE}\">{html}</div></div>", text_to_html(&forward_header(p)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Outgoing, build, html_document};

    fn mail(html: &str) -> Vec<u8> {
        format!("From: Bob <bob@x.test>\r\nSubject: x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=b\r\n\r\n--b\r\nContent-Type: text/html\r\n\r\n{html}\r\n--b\r\nContent-Type: image/png; name=\"logo.png\"\r\nContent-ID: <Logo@1>\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: inline\r\n\r\nUE5H\r\n--b--\r\n").into_bytes()
    }

    #[test]
    fn an_original_goes_out_with_its_layout_and_pictures() {
        let raw = mail("<style>p{color:red}</style><p style=\"position:fixed;color:blue\">Hi <img src=\"cid:logo@1\"></p><script>x()</script>");
        let p = parse(&raw).unwrap();
        let q = quote_original(&raw, &p);
        assert_eq!(q.css, ".satchel-original p{color:red}");
        assert!(!q.html.contains("script") && !q.html.contains("position") && !q.html.contains("<style") && q.html.contains("color:blue"), "{}", q.html);
        let block = forward_block(&p, &q.html);
        let out = build(&Outgoing {
            text: "See below".into(),
            html: Some(html_document(&q.css, &block)),
            pictures: q.pictures.into_iter().map(|p| p.picture).collect(),
            attachments: vec![("a.pdf".into(), "application/pdf".into(), b"PDF".to_vec())],
            ..Default::default()
        });
        let sent = parse(&out).unwrap();
        assert_eq!(sent.text.trim(), "See below");
        let shown = crate::sanitize_html(sent.html.as_deref().unwrap(), false, &crate::inline_data_urls(&out)).html;
        assert!(shown.contains("data:image/png;base64,UE5H"), "{shown}");
        let files: Vec<_> = sent.attachments.iter().filter(|a| !a.inline).map(|a| a.filename.as_str()).collect();
        assert_eq!(files, ["a.pdf"]);
    }

    #[test]
    fn only_pictures_the_quote_shows_are_missed() {
        let with = |html: &str| lacks_pictures(&String::from_utf8(mail(html)).unwrap().replace("UE5H", "").into_bytes());
        assert!(with("<b>x</b><img src=\"cid:logo@1\">"));
        assert!(!with("<b>x</b>") && !with("<div>See photo</div>"));
        assert!(!lacks_pictures(&mail("<b>x</b><img src=\"cid:logo@1\">")));
    }

    #[test]
    fn nothing_moves_out_of_the_quote() {
        for style in ["margin:-9em 0", "translate:0 -9em", "scale:9", "rotate:9deg", "/**/position:fixed"] {
            let raw = mail(&format!("<b style=\"{style}\">x</b>"));
            let q = quote_original(&raw, &parse(&raw).unwrap());
            assert!(!q.html.contains("9") && !q.html.contains("fixed"), "{}", q.html);
        }
    }

    #[test]
    fn an_original_cannot_break_out_of_its_quote() {
        let raw = mail(r#"</div></blockquote><p title="<style>">a</p><style>b{x:y}</style></div><p>b</p><!-- <style> -->"#);
        let q = quote_original(&raw, &parse(&raw).unwrap());
        assert_eq!(q.css, ".satchel-original b{x:y}");
        assert_eq!(q.html.matches("<div").count(), q.html.matches("</div").count());
        assert!(!q.html.contains("</blockquote") && q.html.contains("<p>b</p>"), "{}", q.html);
    }

    #[test]
    fn plain_text_reads_the_same_as_html() {
        assert_eq!(text_to_html("a\tb  c"), "<div>a \u{a0} \u{a0}b \u{a0}c</div>");
        assert_eq!(text_to_html("a  b\n\n  <c>"), "<div>a \u{a0}b</div><div><br></div><div>\u{a0} &lt;c&gt;</div>");
    }
}
