// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whether a message's `<style>` blocks do anything to it (0098). Selectors
//! aren't matched exactly: a rule counts if every part of one names something
//! the message has, so the answer errs towards yes.

use std::collections::HashSet;

use crate::css::{closing, find, split};

/// Rules nested deeper than anyone writes them count without being read.
const MAX_DEPTH: usize = 8;

const LINK_LOOK: &[&str] = &["color", "text-decoration", "text-decoration-line"];
const INDENT: &[&str] = &["margin-left", "padding-left"];

/// States a message being read or edited isn't in.
const STATES: &[&str] = &["hover", "active", "focus", "focus-within", "focus-visible", "visited", "target", "selection", "placeholder"];

/// The names a selector can use for the message's elements, in lowercase:
/// `p`, `.class`, `p.class`, `#id`, `p#id` and `[attribute`.
pub(crate) struct Elements(HashSet<String>);

impl Default for Elements {
    fn default() -> Self {
        // There even when they aren't written.
        Self(["html", "body"].map(String::from).into())
    }
}

/// What a selector's rule is applied to.
enum Applied {
    /// Links, which show as links anyway.
    Link,
    /// Quotes, which have an indent of their own, and the page, where it's a margin.
    Quote,
    Other,
}

impl Elements {
    pub(crate) fn add<'a>(&mut self, name: &str, attrs: impl Iterator<Item = (&'a str, &'a str)>) {
        self.0.insert(name.to_string());
        for (attr, value) in attrs {
            self.0.insert(format!("[{attr}"));
            let mark = match attr {
                "class" => '.',
                "id" => '#',
                _ => continue,
            };
            for v in value.split_ascii_whitespace() {
                let named = format!("{mark}{}", v.to_ascii_lowercase());
                self.0.insert(format!("{name}{named}"));
                self.0.insert(named);
            }
        }
    }

    /// Whether `css` has a declaration that is `visible` on one of them.
    pub(crate) fn styled_by(&self, css: &str, visible: &dyn Fn(&str) -> bool) -> bool {
        self.rules(&bare(css), None, visible, 0)
    }

    /// Reads rules, and the declarations among them, which are `parent`'s.
    fn rules(&self, css: &str, parent: Option<&str>, visible: &dyn Fn(&str) -> bool, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return true;
        }
        let mut own = vec![];
        let mut rest = css;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '}' || c == ';');
            while let Some(after) = ["<!--", "-->"].iter().find_map(|m| rest.strip_prefix(m)) {
                rest = after.trim_start();
            }
            // What it brings in can't be known.
            if rest.get(..7).is_some_and(|h| h.eq_ignore_ascii_case("@import")) {
                return true;
            }
            let Some(i) = find(rest, b"{;") else {
                own.push(rest);
                break;
            };
            let head = rest[..i].trim();
            if rest.as_bytes()[i] == b';' {
                own.push(head);
                rest = &rest[i + 1..];
                continue;
            }
            let inside = &rest[i + 1..];
            let end = closing(inside);
            let body = &inside[..end];
            rest = inside.get(end + 1..).unwrap_or_default();
            let found = if let Some(at) = head.strip_prefix('@') {
                let name = at.split(|c: char| !c.is_ascii_alphanumeric() && c != '-').next().unwrap_or_default();
                // Its own declarations are for whatever it names.
                let parent = if name.eq_ignore_ascii_case("scope") { Some("*") } else { parent };
                let applies = at.starts_with('\\') || match name.to_ascii_lowercase().as_str() {
                    "media" => on_screen(&at[name.len()..]),
                    "supports" | "layer" | "container" | "scope" => true,
                    // Fonts, printed pages, animations.
                    _ => false,
                };
                applies && self.rules(body, parent, visible, depth + 1)
            } else {
                self.rules(body, Some(head), visible, depth + 1)
            };
            if found {
                return true;
            }
        }
        parent.is_some_and(|selectors| self.rule(selectors, &own, visible))
    }

    fn rule(&self, selectors: &str, declarations: &[&str], visible: &dyn Fn(&str) -> bool) -> bool {
        let shows = |but: &[&str]| {
            declarations.iter().any(|d| {
                let prop = d.split(':').next().unwrap_or_default().trim().to_ascii_lowercase();
                // An escape can spell any name.
                prop.contains('\\') || (!but.contains(&prop.as_str()) && visible(d))
            })
        };
        if !shows(&[]) {
            return false;
        }
        let (on_link, on_quote) = (shows(LINK_LOOK), shows(INDENT));
        split(selectors, b",").into_iter().any(|s| match self.applied(s) {
            Some(Applied::Link) => on_link,
            Some(Applied::Quote) => on_quote,
            Some(Applied::Other) => true,
            None => false,
        })
    }

    /// What a selector may match; `None` if a part of it names nothing here.
    fn applied(&self, selector: &str) -> Option<Applied> {
        let mut last = None;
        for part in split(selector, b" >+~\t\r\n\x0c").into_iter().filter(|p| !p.is_empty()) {
            last = Some(self.part(part)?);
        }
        last
    }

    /// One part of a selector, such as `p.class:first-child`.
    fn part(&self, part: &str) -> Option<Applied> {
        // An escape can spell any name, and `|` is for namespaces, which mail has no use for.
        if part.contains(['\\', '|']) && !part.contains("|=") {
            return Some(Applied::Other);
        }
        let name_end = |s: &str| s.find(['.', '#', '[', ':', '(', '&', '*']).unwrap_or(s.len());
        let part = part.trim_start_matches(['&', '*']);
        let (name, mut rest) = part.split_at(name_end(part));
        let name = name.to_ascii_lowercase();
        if !name.is_empty() && !self.0.contains(&name) {
            return None;
        }
        let mut plain = true;
        let mut link = false;
        while let Some(mark) = rest.chars().next() {
            rest = &rest[mark.len_utf8()..];
            match mark {
                '.' | '#' => {
                    plain = false;
                    let (value, after) = rest.split_at(name_end(rest));
                    let value = value.to_ascii_lowercase();
                    if !self.0.contains(&format!("{name}{mark}{value}")) {
                        return None;
                    }
                    link |= value.starts_with("msohyperlink");
                    rest = after;
                }
                '[' => {
                    let end = find(rest, b"]").unwrap_or(rest.len());
                    let attr = rest[..end].trim_start().split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').next().unwrap_or_default();
                    if !self.0.contains(&format!("[{}", attr.to_ascii_lowercase())) {
                        return None;
                    }
                    rest = rest.get(end + 1..).unwrap_or_default();
                }
                ':' => {
                    let (state, after) = rest.split_at(name_end(rest));
                    let state = state.to_ascii_lowercase();
                    // Some have a browser's own spelling, such as `-moz-selection`.
                    if STATES.contains(&state.as_str()) || (state.starts_with('-') && (state.ends_with("placeholder") || state.ends_with("selection"))) {
                        return None;
                    }
                    rest = after;
                }
                '(' => {
                    let end = find(rest, b")").unwrap_or(rest.len());
                    rest = rest.get(end + 1..).unwrap_or_default();
                }
                _ => {}
            }
        }
        Some(match name.as_str() {
            _ if link => Applied::Link,
            "a" if plain => Applied::Link,
            "blockquote" | "html" | "body" => Applied::Quote,
            _ => Applied::Other,
        })
    }
}

/// `css` without comments, and with nothing in its strings and addresses, which
/// may hold anything. An escape becomes `\_`, with the space that ends it gone.
fn bare(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(c) = rest.chars().next() {
        if let Some(comment) = rest.strip_prefix("/*") {
            out.push(' ');
            rest = comment.find("*/").map(|i| &comment[i + 2..]).unwrap_or_default();
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '\\' => {
                out.push_str("\\_");
                let hex = rest.bytes().take(6).take_while(u8::is_ascii_hexdigit).count();
                rest = if hex == 0 {
                    rest.strip_prefix(|_: char| true).unwrap_or(rest)
                } else {
                    let after = &rest[hex..];
                    after.strip_prefix(|c: char| c.is_ascii_whitespace()).unwrap_or(after)
                };
            }
            '"' | '\'' => {
                out.push_str("\"\"");
                rest = after_text(rest, c);
            }
            '(' if out.len() >= 3 && out.as_bytes()[out.len() - 3..].eq_ignore_ascii_case(b"url") && !rest.trim_start().starts_with(['"', '\'']) => {
                out.push_str("()");
                rest = after_text(rest, ')');
            }
            _ => out.push(c),
        }
    }
    out
}

/// What follows text that ends at `end`, or a string cut off by its line's end.
fn after_text(s: &str, end: char) -> &str {
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '\n' if end != ')' => return &s[i..],
            _ if c == end => return &s[i + 1..],
            _ => {}
        }
    }
    ""
}

/// Whether a media query can apply on a screen in light colours, which is how
/// a message is written.
pub(crate) fn on_screen(query: &str) -> bool {
    query.to_ascii_lowercase().split(',').any(|q| {
        let q = q.trim();
        let q = q.strip_prefix("only ").unwrap_or(q).trim_start();
        let dark = q.contains("prefers-color-scheme") && q.contains("dark") && !q.contains("not") && !q.contains(" or ") && !q.contains(")or");
        !dark && !q.starts_with("print") && !q.starts_with("speech")
    })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crate::has_formatting;

    #[test]
    fn a_style_block_that_shows_on_the_text_is_formatting() {
        for (css, body) in [
            (".b{font-weight:bold}", "<p>So <span class=b>very</span> late</p>"),
            (".B { FONT-WEIGHT: 700 !important }", "<span class='a b'>late</span>"),
            ("#x{color:red}", "<div id=x>late</div>"),
            ("p{text-align:center}", "<p>Title</p>"),
            ("body{color:red}", "late"),
            ("*{font-style:italic}", "<div>late</div>"),
            ("p.a > span.b:first-child, h1{font-weight:bold}", "<p class=a><span class=b>late</span></p>"),
            ("/* } */ .b{/*;*/font-weight:/**/bold}", "<span class=b>late</span>"),
            ("<!-- p{margin:0} .b{color:red} -->", "<span class=b>late</span>"),
            ("@media screen{@supports (color:red){.b{color:red}}}", "<span class=b>late</span>"),
            ("@media print, screen{.b{color:red}}", "<span class=b>late</span>"),
            ("@layer a{.b{color:red}}", "<span class=b>late</span>"),
            (".a{margin:0;& .b{color:red}}", "<div class=a><span class=b>late</span></div>"),
            (".a{@media screen{color:red}}", "<div class=a>late</div>"),
            ("[title='a}b']{color:red}", "<span title='a}b'>late</span>"),
            ("span:not(.a, .c){color:red}", "<span>late</span>"),
            (r"p{font-w\65ight:bold}", "<p>late</p>"),
            (r".\62{color:red}", "<span class=b>late</span>"),
            ("p{margin:0}</style><style>.b{color:red", "</style><span class=b>late</span>"),
            ("a{font-weight:bold}", "<a href='https://x.test/'>x.test</a>"),
            (".a{margin-left:40px}", "<div class=a>indented</div>"),
            ("@import url(https://x.test/a.css);", "<p>late</p>"),
            ("@import url(https://x.test/a.css)", "<p>late</p>"),
            ("<!-- p{margin:0} --> <!-- .b{color:red} -->", "<span class=b>late</span>"),
            (".a::after{content:\"/*\"} .b{color:red}", "<span class=b>late</span>"),
            ("@font-face{src:url(https://x.test/*.woff)} .b{color:red}", "<span class=b>late</span>"),
            (".c{background:url(it's.png)} .b{color:red}", "<span class=b>late</span>"),
            (r#".c{font-family:'a\'b';content:'é\"} .b{color:red}'} .b{color:red}"#, "<span class=b>late</span>"),
            (r".\62 old{color:red}", "<span class=bold>late</span>"),
            ("*|p{color:red}", "<p>late</p>"),
            ("@scope (p){color:red}", "<p>late</p>"),
            ("@media (prefers-color-scheme:light) or (prefers-color-scheme:dark){.b{color:red}}", "<span class=b>late</span>"),
        ] {
            for html in [format!("<style>{css}</style>{body}"), format!("{body}<style>{css}</style>")] {
                assert!(has_formatting(&html), "{html}");
            }
        }
    }

    #[test]
    fn a_style_block_that_shows_nowhere_is_not() {
        let word = r#"<!-- /* Font Definitions */ @font-face {font-family:Aptos; panose-1:2 11 0 4;}
            p.MsoNormal, li.MsoNormal, div.MsoNormal {margin:0in; font-size:12.0pt; font-family:"Aptos",sans-serif;}
            a:link, span.MsoHyperlink {mso-style-priority:99; color:#467886; text-decoration:underline;}
            a:visited, span.MsoHyperlinkFollowed {color:#96607D; text-decoration:underline;}
            p.MsoListParagraph {margin-left:.5in;} span.EmailStyle17 {mso-style-type:personal-compose; color:windowtext;}
            .MsoChpDefault {mso-style-type:export-only;} @page WordSection1 {size:8.5in 11.0in; margin:1.0in 1.0in;}
            div.WordSection1 {page:WordSection1;} --></style><!--[if gte mso 9]><style>p{color:red}</style><![endif]--><style>o\:* {behavior:url(#default#VML);}"#;
        let mso = r#"<div class="WordSection1"><p class="MsoNormal"><span class="EmailStyle17">Hi <a href="mailto:bob@x.test"><span class="MsoHyperlink">bob@x.test</span></a><o:p></o:p></span></p></div>"#;
        for (css, body) in [
            (word, mso),
            ("P {margin-top:0;margin-bottom:0;}", "<div dir=ltr><p>Hi</p></div>"),
            ("p.p1 {margin: 0.0px 0.0px 0.0px 0.0px; font: 13.0px 'Helvetica Neue'; color: #000000} span.s1 {font-kerning: none}", "<p class=p1><span class=s1>Hi</span></p>"),
            ("*{box-sizing:border-box} html,body{margin:0;padding:0;margin-left:8px;color:#222;background:#fff} p{margin:0}", "<p>Hi</p>"),
            ("a{color:#15c;text-decoration:none} a:hover{font-weight:bold} ::-webkit-input-placeholder{color:#999} ::-moz-selection{color:red}", "<p>Hi <a href='https://x.test/'>x.test</a></p>"),
            ("blockquote{margin-left:1em;padding-left:1em;border-left:1px solid #ccc}", "Hi<blockquote>Earlier</blockquote>"),
            (".b,#c,h1,p.d,[data-ogsc] p,.footer p{font-weight:bold}", "<p class=a>Hi</p><div class=d>Bob</div>"),
            ("@media (prefers-color-scheme: dark){p{color:#fff}} @media print{p{color:red}}", "<p>Hi</p>"),
            ("@font-face{font-weight:bold} @keyframes p{from{color:red}} @page{margin-left:1in}", "<p>Hi</p>"),
            ("/* p{color:red} */", "<p>p{color:red}</p>"),
            ("", "<style media=print>p{color:red}</style><p>Hi</p>"),
            ("", "<!-- <style>p{color:red}</style> --><p>Hi</p>"),
        ] {
            let html = format!("<html><head><style>{css}</style></head><body>{body}</body></html>");
            assert!(!has_formatting(&html), "{html}");
        }
    }

    #[test]
    fn big_hostile_styles_take_linear_time() {
        let n = 100_000;
        let css = [
            ".q{color:red}".repeat(n),
            "@media x{".repeat(n),
            "a{".repeat(n),
            "{".repeat(n * 10),
            ".q,".repeat(n) + "b{color:red}",
            format!("p{}{{color:red}}", ".q".repeat(n)),
            format!("p{}{{color:red}}", ".a".repeat(n)),
            "p ".repeat(n) + "b{color:red}",
            "[".repeat(n * 10),
            ":a(".repeat(n) + "{color:red}",
            format!("p{{{}}}", "margin:0;".repeat(n)),
            "/*".repeat(n * 5),
            "url(".repeat(n * 4),
            "'\n\\".repeat(n * 4),
        ];
        let mut all: Vec<String> = css.iter().map(|css| format!("<style>{css}</style><p class=a>Hi</p>")).collect();
        all.push("<style>.b{color:red}</style><p class='a c d' id=x>Hi</p>".repeat(n / 4));
        all.push(format!("<style>.b{{color:red}}</style><p class='{}'>Hi</p>", "a ".repeat(n * 10)));
        for html in all {
            let start = Instant::now();
            has_formatting(&html);
            assert!(start.elapsed() < Duration::from_secs(5), "{:?} {}", start.elapsed(), &html[..60]);
        }
    }
}
