// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whether HTML says more than its text does (0091). Gmail and Apple Mail
//! write every draft as HTML, so having an HTML part says nothing by itself.

use std::cell::{Cell, RefCell};

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts};
use mail_parser::MessageParser;

use crate::{html_to_text, parse};

/// A message as a plain text draft: see [`plain_draft`].
#[derive(Debug, Default)]
pub struct PlainDraft {
    pub text: String,
    /// Ids of the attachments to carry over.
    pub attachments: Vec<String>,
    /// Something is lost: formatting, or pictures in the text.
    pub loses_formatting: bool,
}

/// What a plain text draft can keep of a message. All its text, which mail
/// apps split around files placed in the middle, and every file but the
/// pictures its HTML shows.
pub fn plain_draft(raw: &[u8]) -> PlainDraft {
    let (Some(p), Some(msg)) = (parse(raw), MessageParser::default().parse(raw)) else { return PlainDraft::default() };
    let html: Vec<&str> = msg.html_bodies().filter(|b| b.is_text_html()).filter_map(|b| b.text_contents()).collect();
    let texts: Vec<String> = msg
        .text_bodies()
        .filter(|b| b.is_text())
        .filter_map(|b| b.text_contents().map(|t| if b.is_text_html() { html_to_text(t) } else { t.to_string() }))
        .filter(|t| !t.trim().is_empty())
        .collect();
    let shown = |cid: &Option<String>| cid.as_ref().is_some_and(|c| !c.is_empty() && html.iter().any(|h| h.contains(c.as_str())));
    PlainDraft {
        loses_formatting: html.iter().any(|h| has_formatting(h)) || p.attachments.iter().any(|a| a.inline && (shown(&a.content_id) || a.mime_type.starts_with("image/"))),
        attachments: p.attachments.iter().filter(|a| !(a.inline && shown(&a.content_id))).map(|a| a.id.clone()).collect(),
        text: if texts.len() > 1 { texts.iter().map(|t| t.trim_end()).collect::<Vec<_>>().join("\n\n") } else { p.text },
    }
}

/// Elements plain text keeps: paragraphs, line breaks, quotes, and the
/// wrappers mail apps put around everything.
const KEPT: &[&str] = &["html", "head", "body", "meta", "base", "title", "style", "script", "div", "p", "br", "wbr", "span", "blockquote", "pre", "a", "o:p"];

/// Whether turning this HTML into plain text loses something the writer
/// would notice: bold, lists, tables, pictures, named links. Unknown
/// elements count, so it errs towards asking.
pub fn has_formatting(html: &str) -> bool {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    let tok = Tokenizer::new(Sink::default(), TokenizerOpts::default());
    let _ = tok.feed(&input);
    tok.end();
    tok.sink.found.get()
}

#[derive(Default)]
struct Sink {
    found: Cell<bool>,
    /// The open link's address and its text so far.
    link: RefCell<Option<(String, String)>>,
}

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        match token {
            Token::TagToken(tag) => return self.tag(&tag),
            Token::CharacterTokens(s) => {
                if let Some((_, text)) = self.link.borrow_mut().as_mut() {
                    text.push_str(&s);
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

impl Sink {
    fn tag(&self, t: &Tag) -> TokenSinkResult<()> {
        let name = &*t.name;
        if t.kind == TagKind::EndTag {
            if name == "a"
                && let Some((href, text)) = self.link.take()
                && !text.trim().is_empty()
                && !bare(&text).eq_ignore_ascii_case(bare(&href))
            {
                self.found.set(true);
            }
            return TokenSinkResult::Continue;
        }
        let attr = |n: &str| t.attrs.iter().find(|a| &*a.name.local == n).map(|a| &*a.value);
        let aligned = attr("align").is_some_and(|a| !a.trim().eq_ignore_ascii_case("left"));
        if !KEPT.contains(&name) || aligned || attr("style").is_some_and(styled) {
            self.found.set(true);
        }
        match name {
            "a" => {
                if let Some(href) = attr("href") {
                    *self.link.borrow_mut() = Some((href.to_string(), String::new()));
                }
                TokenSinkResult::Continue
            }
            "script" => TokenSinkResult::RawData(RawKind::ScriptData),
            "title" => TokenSinkResult::RawData(RawKind::Rcdata),
            "style" => TokenSinkResult::RawData(RawKind::Rawtext),
            _ => TokenSinkResult::Continue,
        }
    }
}

/// Whether a style attribute shows: not the font, size and black text mail
/// apps write on everything.
fn styled(style: &str) -> bool {
    style.split(';').filter_map(|d| d.split_once(':')).any(|(prop, value)| {
        let value = value.to_ascii_lowercase().replace("!important", "").split_whitespace().collect::<String>();
        let is = |plain: &[&str]| plain.contains(&value.as_str()) || matches!(value.as_str(), "inherit" | "initial" | "unset" | "");
        match prop.trim().to_ascii_lowercase().as_str() {
            "font" => ["bold", "italic", "oblique", "700", "800", "900"].iter().any(|w| value.contains(w)),
            "margin-left" | "padding-left" => value.contains(|c: char| ('1'..='9').contains(&c)),
            "background-image" => !is(&["none"]),
            "font-weight" => !is(&["normal", "400"]),
            "font-style" => !is(&["normal"]),
            "text-decoration" | "text-decoration-line" => !is(&["none"]) && !value.starts_with("none"),
            "text-align" => !is(&["left", "start"]),
            "color" => !is(&["black", "windowtext", "#000", "#000000", "rgb(0,0,0)", "#222", "#222222", "rgb(34,34,34)"]),
            "background" | "background-color" => !is(&["none", "transparent", "white", "#fff", "#ffffff", "rgb(255,255,255)"]),
            _ => false,
        }
    })
}

/// An address without its scheme and trailing slash, to compare with a link's text.
fn bare(s: &str) -> &str {
    let s = s.trim();
    let s = ["https://", "http://", "mailto:"].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(s);
    s.strip_suffix('/').unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::{has_formatting, plain_draft};

    #[test]
    fn what_mail_apps_wrap_plain_drafts_in_is_not_formatting() {
        for html in [
            "",
            r#"<div dir="ltr">Hi Bob,<div><br></div><div>See you at 5.</div></div>"#,
            r#"<html aria-label="message body"><head><meta charset="utf-8"></head><body style="overflow-wrap: break-word; line-break: after-white-space;">Hi<br><blockquote type="cite">Earlier</blockquote></body></html>"#,
            r#"<html><head><style>p > b { color: red } /* <b> */</style></head><body><p class="MsoNormal"><span style="font-size:11.0pt;color:black">Hi<o:p></o:p></span></p></body></html>"#,
            r#"<div>On Monday <a href="mailto:bob@x.test">bob@x.test</a> wrote: <a href="https://x.test/">x.test</a></div>"#,
        ] {
            assert!(!has_formatting(html), "{html}");
        }
    }

    #[test]
    fn what_plain_text_would_lose_is() {
        for html in [
            "<div>So <b>very</b> late</div>",
            "<ul><li>One</li></ul>",
            "<table><tr><td>1</td></tr></table>",
            r#"<div><img src="cid:logo"></div>"#,
            r#"<a href="https://x.test/menu">the menu</a>"#,
            r#"<span style="font-weight: 700">late</span>"#,
            r#"<span style="color: rgb(204, 0, 0)">late</span>"#,
            r#"<div style="TEXT-ALIGN: center">Title</div>"#,
            r#"<p align="center">Title</p>"#,
            r#"<span style="font: bold 13px Arial">late</span>"#,
            r#"<div style="margin-left: 40px">indented</div>"#,
        ] {
            assert!(has_formatting(html), "{html}");
        }
    }

    #[test]
    fn a_plain_draft_keeps_all_the_text_and_files() {
        let part = |head: &str, body: &str| format!("--b\r\nContent-Type: {head}\r\n\r\n{body}\r\n");
        let mail = |parts: &[String]| format!("Subject: x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n{}--b--\r\n", parts.concat()).into_bytes();
        let pdf = part("application/pdf; name=\"a.pdf\"\r\nContent-Disposition: inline; filename=\"a.pdf\"", "PDF");
        for (kind, before, after) in [("text/plain", "BEFORE", "AFTER"), ("text/html", "<div>BEFORE</div>", "<div>AFTER</div>")] {
            let d = plain_draft(&mail(&[part(kind, before), pdf.clone(), part(kind, after)]));
            assert_eq!(d.text, "BEFORE\n\nAFTER", "{kind}");
            assert_eq!(d.attachments.len(), 1, "{kind}");
            assert!(!d.loses_formatting, "{kind}");
        }
        // A picture the HTML shows can't be kept; that counts as a loss.
        let d = plain_draft(&mail(&[part("text/html", "<div>Hi <img src=\"cid:logo\"></div>"), part("image/png\r\nContent-ID: <logo>\r\nContent-Disposition: inline", "PNG")]));
        assert!(d.attachments.is_empty() && d.loses_formatting);
    }
}
