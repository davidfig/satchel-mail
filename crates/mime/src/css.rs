// SPDX-License-Identifier: MIT OR Apache-2.0
//! Keeping a quoted message's CSS to the quote, so what someone else wrote
//! can't restyle, hide or cover what the sender typed above it.

/// `css` with every rule limited to elements inside `.scope`. Keeps plain
/// rules and those in `@media` and `@supports`; drops everything else.
pub(crate) fn scoped(css: &str, scope: &str) -> String {
    let mut out = String::with_capacity(css.len() + css.len() / 4);
    rules(&without_comments(css), scope, &mut out, 0);
    out
}

/// A `style` attribute's (or a rule's) declarations without those that move
/// things over the rest of the message. The box around a quote also clips it.
pub(crate) fn without_position(style: &str) -> String {
    let moves = |d: &&str| {
        let (prop, value) = d.split_once(':').unwrap_or((d, ""));
        let prop = prop.trim().to_ascii_lowercase();
        // An escape can spell any name.
        prop.contains('\\')
            || ["position", "translate", "scale", "rotate"].contains(&prop.as_str())
            || prop.ends_with("transform")
            // Upward: the first value is the top.
            || (["margin", "margin-top"].contains(&prop.as_str()) || prop.starts_with("margin-block")) && (value.trim_start().starts_with('-') || value.contains(['(', '\\']))
    };
    let clean = without_comments(style);
    let all = split(&clean, b";");
    if !all.iter().any(&moves) {
        return clean;
    }
    all.into_iter().filter(|d| !moves(d)).collect::<Vec<_>>().join(";")
}

fn rules(css: &str, scope: &str, out: &mut String, depth: usize) {
    let mut rest = css;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '}' || c == ';');
        for mark in ["<!--", "-->"] {
            rest = rest.strip_prefix(mark).unwrap_or(rest).trim_start();
        }
        let Some(i) = find(rest, b"{;") else { return };
        let head = rest[..i].trim();
        if rest.as_bytes()[i] == b';' {
            rest = &rest[i + 1..];
            continue;
        }
        let inside = &rest[i + 1..];
        let end = closing(inside);
        let body = &inside[..end];
        rest = inside.get(end + 1..).unwrap_or_default();
        // `<` could only be the start of a tag, and a brace here that a
        // browser reads differently could end the block early.
        if head.is_empty() || head.contains(['<', '}']) {
            continue;
        }
        if let Some(at) = head.strip_prefix('@') {
            let name = at.split(|c: char| !c.is_ascii_alphanumeric() && c != '-').next().unwrap_or_default();
            if depth < 4 && (name.eq_ignore_ascii_case("media") || name.eq_ignore_ascii_case("supports")) {
                out.push_str(head);
                out.push('{');
                rules(body, scope, out, depth + 1);
                out.push('}');
            }
            continue;
        }
        if body.contains(['<', '{', '}']) {
            continue;
        }
        let selectors: Vec<String> = split(head, b",").into_iter().map(str::trim).filter(|s| !s.is_empty()).map(|s| within(s, scope)).collect();
        out.push_str(&selectors.join(","));
        out.push('{');
        out.push_str(without_position(body).trim());
        out.push('}');
    }
}

/// One selector, limited to `.scope`. `html` and `body` mean the quote itself.
fn within(selector: &str, scope: &str) -> String {
    let mut rest = selector;
    for root in ["html", "body"] {
        if let Some(after) = rest.get(..4).filter(|s| s.eq_ignore_ascii_case(root)).map(|_| &rest[4..])
            && (after.is_empty() || after.starts_with(|c: char| c.is_whitespace() || c == '>'))
        {
            rest = after.trim_start().trim_start_matches('>').trim_start();
        }
    }
    // `+` and `~` would reach past the quote.
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || "+~>".contains(c));
    if rest.is_empty() { format!(".{scope}") } else { format!(".{scope} {rest}") }
}

fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        out.push(' ');
        rest = rest[i + 2..].find("*/").map(|j| &rest[i + 2 + j + 2..]).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// The first of `any` outside strings, brackets and escapes.
pub(crate) fn find(s: &str, any: &[u8]) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;
    for (i, b) in s.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match (quote, b) {
            (_, b'\\') => escaped = true,
            (Some(q), _) => {
                if b == q || b == b'\n' {
                    quote = None;
                }
            }
            (None, b'"' | b'\'') => quote = Some(b),
            (None, _) if depth == 0 && any.contains(&b) => return Some(i),
            (None, b'(' | b'[') => depth += 1,
            (None, b')' | b']') => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
}

/// Where the block that starts at `s` closes, or its end.
pub(crate) fn closing(s: &str) -> usize {
    let (mut at, mut depth) = (0, 0usize);
    while let Some(i) = find(&s[at..], b"{}").map(|i| at + i) {
        if s.as_bytes()[i] == b'{' {
            depth += 1;
        } else if depth == 0 {
            return i;
        } else {
            depth -= 1;
        }
        at = i + 1;
    }
    s.len()
}

/// The pieces between any of `by`, outside strings, brackets and escapes.
pub(crate) fn split<'a>(s: &'a str, by: &[u8]) -> Vec<&'a str> {
    let mut out = vec![];
    let mut rest = s;
    while let Some(i) = find(rest, by) {
        out.push(&rest[..i]);
        rest = &rest[i + 1..];
    }
    out.push(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_stay_inside_the_quote() {
        for (css, want) in [
            ("p{color:red}", ".q p{color:red}"),
            ("p, .a > b{color:red}", ".q p,.q .a > b{color:red}"),
            ("body{margin:0} html body p{x:y} BODY{a:b}", ".q{margin:0}.q p{x:y}.q{a:b}"),
            ("*{display:none}", ".q *{display:none}"),
            ("+ div{display:none} body ~ p{display:none}", ".q div{display:none}.q p{display:none}"),
            ("@media (max-width:600px){p{a:b} td{c:d}}h1{e:f}", "@media (max-width:600px){.q p{a:b}.q td{c:d}}.q h1{e:f}"),
            ("@import 'https://x.test/a.css';p{a:b}", ".q p{a:b}"),
            ("@font-face{font-family:x;src:url(y)}p{a:b}", ".q p{a:b}"),
            ("<!-- p{a:b} -->", ".q p{a:b}"),
            ("p{a:b;/* } */c:d}", ".q p{a:b; c:d}"),
            ("a[title=\",{\"]{a:b} b[title='}']{a:b}", ".q a[title=\",{\"]{a:b}"),
            ("p{content:'}'} b{a:b}", ".q b{a:b}"),
            ("p{position:fixed;top:0;background-position:0 0}", ".q p{top:0;background-position:0 0}"),
            ("}} p{a:b}", ".q p{a:b}"),
            ("p{a:b", ".q p{a:b}"),
            // Taking out a comment must not spell the end of the block.
            ("p{a:'<'/**/'/style>'}", ""),
            ("p{a:b}<//*x*/style>{c:d}", ".q p{a:b}"),
        ] {
            assert_eq!(scoped(css, "q"), want, "{css}");
        }
    }

    #[test]
    fn position_is_taken_out_of_a_style() {
        assert_eq!(without_position("color:red; POSITION : absolute;top:0"), "color:red;top:0");
        assert_eq!(without_position(r"p\6fsition:fixed;a:b"), "a:b");
        assert_eq!(without_position("/**/position:fixed;a:b;/*;*/position:fixed"), "a:b");
        assert_eq!(without_position("-webkit-transform:x;margin-top: -9px;margin:0 -9px;margin:calc(-1px)"), "margin:0 -9px");
        assert_eq!(without_position("background:url('a;position:b')"), "background:url('a;position:b')");
    }

    #[test]
    fn big_hostile_css_takes_linear_time() {
        let start = std::time::Instant::now();
        for css in ["p{a:b}".repeat(300_000), "@media x{".repeat(200_000), "{".repeat(1_000_000), "a,".repeat(500_000) + "b{c:d}", "/*".repeat(500_000), "(".repeat(1_000_000)] {
            scoped(&css, "q");
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
    }
}
