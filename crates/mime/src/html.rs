// SPDX-License-Identifier: MIT OR Apache-2.0
//! HTML: sanitizing for display (converting to text is in `html_text.rs`).

use super::*;

/// Most HTML we hand to the sanitizer or the text converter. Longer bodies are
/// cut (with a note) so one huge message can't stall sync or the reader.
pub const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;

/// `s` cut to at most `max` bytes on a character boundary, and whether it was cut.
pub(crate) fn cap(s: &str, max: usize) -> (&str, bool) {
    if s.len() <= max {
        return (s, false);
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    (&s[..end], true)
}

pub struct Sanitized {
    pub html: String,
    /// The original referenced remote resources that were blocked.
    pub had_remote_content: bool,
}

/// Sanitize untrusted HTML. Scripts, event handlers, forms and frames are
/// removed. Remote images are dropped unless `allow_remote`; `cid:` images are
/// replaced from `inline` (cid -> data URL). The UI additionally renders the
/// result in a sandboxed iframe with a CSP, which also covers CSS `url()`.
pub fn sanitize_html(html: &str, allow_remote: bool, inline: &[(String, String)]) -> Sanitized {
    sanitize(html, allow_remote, inline, false)
}

/// [`sanitize_html`]; with `quoting`, for HTML that goes inside a message we
/// write, so it also can't move out of its place (`position`).
pub(crate) fn sanitize(html: &str, allow_remote: bool, inline: &[(String, String)], quoting: bool) -> Sanitized {
    let had_remote = Arc::new(AtomicBool::new(false));
    let flag = had_remote.clone();
    let inline: Vec<(String, String)> = inline.to_vec();

    let mut b = ammonia::Builder::default();
    b.add_tags(["style", "font", "center", "big", "small", "u", "s"]);
    b.rm_clean_content_tags(["style"]);
    // A dropped tag keeps its text; a `<title>` would show as a stray line.
    b.add_clean_content_tags(["title"]);
    b.add_generic_attributes(["style", "class", "align", "valign", "width", "height", "bgcolor", "color", "dir", "role"]);
    b.add_tag_attributes("table", ["cellpadding", "cellspacing", "border"]);
    b.add_tag_attributes("td", ["colspan", "rowspan", "nowrap"]);
    b.add_tag_attributes("th", ["colspan", "rowspan"]);
    b.add_tag_attributes("font", ["face", "size"]);
    b.add_tag_attributes("img", ["src", "alt", "title", "width", "height"]);
    // Markers mail clients put on quoted history, so the reader can fold it.
    b.add_tag_attributes("div", ["id"]);
    b.add_tag_attributes("blockquote", ["type"]);
    b.url_schemes(HashSet::from(["http", "https", "mailto", "data", "cid", "tel"]));
    b.link_rel(Some("noopener noreferrer nofollow"));
    b.attribute_filter(move |element, attribute, value| {
        let lower = value.trim().to_ascii_lowercase();
        if element == "img" && attribute == "src" {
            if let Some(cid) = lower.strip_prefix("cid:") {
                let found = inline
                    .iter()
                    .find(|(c, _)| c.eq_ignore_ascii_case(cid))
                    .map(|(_, url)| url.clone());
                return found.map(Cow::Owned);
            }
            if lower.starts_with("data:image/") {
                return Some(Cow::Borrowed(value));
            }
            if lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("//") {
                flag.store(true, Ordering::Relaxed);
                return if allow_remote { Some(Cow::Borrowed(value)) } else { None };
            }
            return None;
        }
        if quoting && attribute == "style" {
            let kept = crate::css::without_position(value);
            if kept != value {
                return (allow_remote || !css_may_load(&kept.to_ascii_lowercase())).then_some(Cow::Owned(kept));
            }
        }
        if attribute == "style" && css_may_load(&lower) {
            flag.store(true, Ordering::Relaxed);
            if !allow_remote {
                // Escapes, image-set() and @import are rare in honest mail
                // and hard to strip reliably: drop the whole declaration list.
                if css_hard_to_strip(&lower) {
                    return None;
                }
                return Some(Cow::Owned(strip_css_urls(value)));
            }
        }
        if element == "a" && attribute == "href" && lower.starts_with("data:") {
            return None;
        }
        Some(Cow::Borrowed(value))
    });
    let (html, cut) = cap(html, MAX_HTML_BYTES);
    let mut out = b.clean(html).to_string();
    if !allow_remote {
        // <style> blocks may also pull remote resources. Only they are
        // searched: "url(" in the text is something the sender wrote.
        out = map_style_blocks(&out, |css| {
            let lower = css.to_ascii_lowercase();
            if !css_may_load(&lower) {
                return Cow::Borrowed(css);
            }
            had_remote.store(true, Ordering::Relaxed);
            // Emptied when its CSS is hard to strip.
            if css_hard_to_strip(&lower) { Cow::Borrowed("") } else { Cow::Owned(strip_css_urls(css)) }
        });
    }
    if cut {
        out.push_str("<p><em>[This message was too long to show in full.]</em></p>");
    }
    Sanitized { html: out, had_remote_content: had_remote.load(Ordering::Relaxed) }
}

/// CSS that may fetch something: `url()`, `image-set()`, `@import`, or
/// backslash escapes that could spell either (`\75rl(`). Takes lowercase input.
fn css_may_load(lower: &str) -> bool {
    lower.contains("url(") || css_hard_to_strip(lower)
}

/// The loading CSS that `strip_css_urls` can't rewrite. Takes lowercase input.
fn css_hard_to_strip(lower: &str) -> bool {
    lower.contains('\\') || lower.contains("image-set(") || lower.contains("@import")
}

/// Sanitized output with the CSS in every `<style>` block replaced by what
/// `f` makes of it. Reads tags whole, so "<style>" in an attribute isn't one.
pub(crate) fn map_style_blocks<'a>(s: &'a str, mut f: impl FnMut(&'a str) -> Cow<'a, str>) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let (mut copied, mut pos) = (0, 0);
    while let Some(open) = s[pos..].find('<').map(|i| pos + i) {
        let mut quote = None;
        let end = s[open..].bytes().position(|b| match (quote, b) {
            (None, b'"' | b'\'') => {
                quote = Some(b);
                false
            }
            (Some(q), _) if q == b => {
                quote = None;
                false
            }
            (None, b'>') => true,
            _ => false,
        });
        let Some(body) = end.map(|i| open + i + 1) else { break };
        pos = body;
        if !lower[open..].starts_with("<style") || !matches!(s.as_bytes().get(open + 6), Some(b'>' | b' ')) {
            continue;
        }
        let close = lower[body..].find("</style").map(|i| body + i).unwrap_or(s.len());
        out.push_str(&s[copied..body]);
        out.push_str(&f(&s[body..close]));
        (copied, pos) = (close, close);
    }
    out.push_str(&s[copied..]);
    out
}

pub(crate) fn strip_css_urls(s: &str) -> String {
    // ASCII lowercasing keeps byte offsets, so search `lower` and copy from `s`.
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    while let Some(i) = lower[pos..].find("url(").map(|i| pos + i) {
        out.push_str(&s[pos..i]);
        match s[i + 4..].find(')') {
            Some(j) => {
                out.push_str("none");
                pos = i + 4 + j + 1;
            }
            None => {
                pos = s.len();
            }
        }
    }
    out.push_str(&s[pos..]);
    out
}
