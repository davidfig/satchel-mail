// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whether HTML says more than its text does (0091). Gmail and Apple Mail
//! write every draft as HTML, so having an HTML part says nothing by itself.

use std::cell::{Cell, RefCell};

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts};

use crate::html::{MAX_HTML_BYTES, sanitize};
use crate::original::with_pictures;
use crate::styles::{Elements, on_screen};
use crate::{Picture, parse};

/// A message as a draft to edit: see [`editable_draft`].
#[derive(Debug, Default)]
pub struct EditableBody {
    pub text: String,
    /// Its formatting, if it has some and the composer can edit it all.
    pub html: Option<String>,
    /// The pictures `html` shows.
    pub pictures: Vec<Picture>,
    /// Ids of the attachments to carry over as files.
    pub attachments: Vec<String>,
    /// Something is lost: formatting or pictures the composer can't edit.
    pub loses_formatting: bool,
}

/// What the composer can keep of a message: all its text, its files, and its
/// formatting and pictures if they're all of the kinds it can edit (0095).
pub fn editable_draft(raw: &[u8]) -> EditableBody {
    let Some(p) = parse(raw) else { return EditableBody::default() };
    let source = p.html.as_deref().unwrap_or_default();
    let too_long = source.len() > MAX_HTML_BYTES;
    let mut out = EditableBody {
        // Past the limit its end is missing.
        loses_formatting: too_long || has_formatting(source),
        attachments: p.attachments.iter().filter(|a| !a.inline).map(|a| a.id.clone()).collect(),
        ..Default::default()
    };
    if out.loses_formatting && !too_long && editable(source) {
        let mut remote = false;
        let (html, pictures) = with_pictures(raw, &p, |inline| {
            let s = sanitize(source, false, inline, false);
            remote = s.had_remote_content;
            s.html
        });
        // Every picture must be one we have, or saving would drop it.
        let shown = html.matches("<img").count();
        let known = html.matches("src=\"cid:").count() + ["png", "jpeg", "gif", "webp"].iter().map(|t| html.matches(&format!("src=\"data:image/{t};base64,")).count()).sum::<usize>();
        if !remote && shown == known && pictures.len() == p.attachments.iter().filter(|a| a.inline).count() {
            out.loses_formatting = false;
            out.html = Some(html);
            out.pictures = pictures.into_iter().map(|p| p.picture).collect();
        }
    }
    out.text = p.text;
    out
}

/// Elements plain text keeps: paragraphs, line breaks, quotes, and the
/// wrappers mail apps put around everything.
const KEPT: &[&str] = &["html", "head", "body", "meta", "base", "title", "style", "script", "div", "p", "br", "wbr", "span", "blockquote", "pre", "a", "o:p"];

/// Elements the composer can edit besides.
const EDITED: &[&str] = &["b", "strong", "i", "em", "ul", "ol", "li", "img"];

/// Whether all of this HTML's formatting is of the kinds the composer has:
/// bold, italic, links, lists, quotes and pictures.
fn editable(html: &str) -> bool {
    !read(html, true)
}

/// Whether turning this HTML into plain text loses something the writer
/// would notice: bold, lists, tables, pictures, named links, and what style
/// blocks do (0098). Unknown elements count, so it errs towards asking.
pub fn has_formatting(html: &str) -> bool {
    read(html, false)
}

/// Whether the HTML has formatting; with `rich`, only what the composer can't edit.
fn read(html: &str, rich: bool) -> bool {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    let tok = Tokenizer::new(Sink { rich, ..Default::default() }, TokenizerOpts::default());
    let _ = tok.feed(&input);
    tok.end();
    let sink = &tok.sink;
    sink.found.get() || sink.styles.borrow().iter().any(|css| sink.elements.borrow().styled_by(css, &|d| styled(d, false, false)))
}

#[derive(Default)]
struct Sink {
    rich: bool,
    found: Cell<bool>,
    /// The open link's address and its text so far.
    link: RefCell<Option<(String, String)>>,
    /// The style blocks, and what they may apply to.
    styles: RefCell<Vec<String>>,
    elements: RefCell<Elements>,
    in_style: Cell<bool>,
}

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        match token {
            Token::TagToken(tag) => return self.tag(&tag),
            Token::CharacterTokens(s) if self.in_style.get() => {
                if let Some(css) = self.styles.borrow_mut().last_mut() {
                    css.push_str(&s);
                }
            }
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
            self.in_style.set(self.in_style.get() && name != "style");
            if name == "a"
                && let Some((href, text)) = self.link.take()
                && !self.rich
                && !text.trim().is_empty()
                && !bare(&text).eq_ignore_ascii_case(bare(&href))
            {
                self.found.set(true);
            }
            return TokenSinkResult::Continue;
        }
        let attr = |n: &str| t.attrs.iter().find(|a| &*a.name.local == n).map(|a| &*a.value);
        let aligned = attr("align").is_some_and(|a| !a.trim().eq_ignore_ascii_case("left"));
        let known = KEPT.contains(&name) || (self.rich && EDITED.contains(&name));
        // The editor ignores style blocks, even where they undo what it shows.
        let unread = self.rich && (name == "style" || (name == "a" && attr("href").is_some_and(|h| !followed(h))));
        if !known || aligned || unread || attr("style").is_some_and(|s| styled(s, self.rich, name == "blockquote")) {
            self.found.set(true);
        }
        // One thing found is enough.
        if !self.found.get() {
            self.elements.borrow_mut().add(name, t.attrs.iter().map(|a| (&*a.name.local, &*a.value)));
            if name == "style" && attr("media").is_none_or(on_screen) {
                self.styles.borrow_mut().push(String::new());
                self.in_style.set(true);
            }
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

/// Whether it's a kind of link the composer keeps.
fn followed(href: &str) -> bool {
    let h = href.trim().to_ascii_lowercase();
    ["http://", "https://", "mailto:"].iter().any(|p| h.starts_with(p))
}

/// Whether a style attribute shows: not the font, size and black text mail
/// apps write on everything. With `rich`, bold and italic don't count. A quote's
/// own indent never does.
fn styled(style: &str, rich: bool, quote: bool) -> bool {
    style.split(';').filter_map(|d| d.split_once(':')).any(|(prop, value)| {
        let value = value.to_ascii_lowercase().replace("!important", "").split_whitespace().collect::<String>();
        let is = |plain: &[&str]| plain.contains(&value.as_str()) || matches!(value.as_str(), "inherit" | "initial" | "unset" | "");
        match prop.trim().to_ascii_lowercase().as_str() {
            "font" => ["bold", "italic", "oblique", "700", "800", "900"].iter().any(|w| value.contains(w)),
            "margin-left" | "padding-left" => !quote && value.contains(|c: char| ('1'..='9').contains(&c)),
            "background-image" => !is(&["none"]),
            "font-weight" => !is(&["normal", "400"]) && (!rich || !["bold", "700"].contains(&value.as_str())),
            "font-style" => !is(&["normal"]) && (!rich || value != "italic"),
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
    use super::{editable_draft, has_formatting};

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
            let d = editable_draft(&mail(&[part(kind, before), pdf.clone(), part(kind, after)]));
            assert_eq!(d.text, "BEFORE\n\nAFTER", "{kind}");
            assert_eq!(d.attachments.len(), 1, "{kind}");
            assert!(!d.loses_formatting, "{kind}");
        }
        // Bold, lists, links and pictures can be edited.
        let picture = || part("image/png\r\nContent-ID: <logo>\r\nContent-Disposition: inline", "PNG");
        let d = editable_draft(&mail(&[part("text/html", "<ul><li><b>Hi</b> <a href=\"https://x.test/a\">there</a> <img src=\"cid:logo\"></li></ul>"), picture()]));
        let html = d.html.unwrap();
        assert!(d.attachments.is_empty() && !d.loses_formatting && d.pictures.len() == 1);
        assert!(html.contains("<b>Hi</b>") && html.contains(&format!("cid:{}", d.pictures[0].content_id)), "{html}");
        // One the editor can't show, and one cut short.
        for html in ["<b>x</b><img src=\"data:image/bmp;base64,AAAA\">".to_string(), format!("<b>x</b>{}", "word ".repeat(500_000))] {
            assert!(editable_draft(&mail(&[part("text/html", &html)])).loses_formatting);
        }
        // As this composer and Gmail write them.
        for html in [
            r#"<div>a</div><blockquote style="margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex"><div><b>q</b></div></blockquote><ol start="3" style="margin:0"><li>x</li></ol>"#,
            r#"<div dir="ltr"><b>x</b><blockquote class="gmail_quote" style="margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex">q</blockquote></div>"#,
        ] {
            let d = editable_draft(&mail(&[part("text/html", html)]));
            assert!(!d.loses_formatting && d.html.is_some(), "{html}");
        }
        // Anything else would be lost, and then so is all of it.
        for html in [
            "<style>.b{font-weight:bold}</style><span class=b>x</span><img src=\"cid:logo\">",
            "<style>.b{font-weight:bold}</style><span class=b>x</span>",
            "<table><tr><td><b>1</b></td></tr></table><img src=\"cid:logo\">",
            "<b>x</b><u>y</u>",
            "<b>x</b> <img src=\"cid:logo\"><img src=\"cid:other\">",
            "<b>x</b> <img src=\"cid:logo\"><img src=\"https://x.test/a.png\">",
            "<style>.r{color:red}</style><b class=r>x</b><img src=\"cid:logo\">",
            "<b>x</b><a href=\"ftp://x.test/a\">y</a>",
        ] {
            let d = editable_draft(&mail(&[part("text/html", html), picture()]));
            assert!(d.loses_formatting && d.html.is_none(), "{html}");
        }
    }
}
