//! Bare URLs in text (GFM's extended autolinks, SPEC §8.1): `https://…`, `http://…` and `www.…`
//! become links in the preview. Pure: finds the ranges, the HTML writer emits the `<a>`.

use std::ops::Range;

/// A URL found in text: its byte range and the link target (`www.` gets `http://`).
#[derive(Debug, PartialEq, Eq)]
pub struct Autolink {
    pub range: Range<usize>,
    pub href: String,
}

/// The bare URLs in `text`, in order. A URL starts after the start of the text, whitespace or
/// one of `*_~(` and runs to whitespace or `<`; trailing punctuation (`?!.,:;*_~'"`) and an
/// unbalanced `)` are left out, as on GitHub.
#[must_use]
pub fn find(text: &str) -> Vec<Autolink> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let boundary = i == 0 || {
            let prev = text[..i].chars().next_back().unwrap_or(' ');
            prev.is_whitespace() || matches!(prev, '*' | '_' | '~' | '(')
        };
        let rest = &text[i..];
        let prefix = if !boundary {
            None
        } else if starts_with_ci(rest, "https://") {
            Some(("", 8))
        } else if starts_with_ci(rest, "http://") {
            Some(("", 7))
        } else if starts_with_ci(rest, "www.") {
            Some(("http://", 4))
        } else {
            None
        };
        if let Some((scheme, skip)) = prefix {
            let len = url_len(rest);
            if len > skip && valid_domain(&rest[skip..len], scheme.is_empty()) {
                out.push(Autolink {
                    range: i..i + len,
                    href: format!("{scheme}{}", &rest[..len]),
                });
                i += len;
                continue;
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    out
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// Length of the URL at the start of `s`, trailing punctuation trimmed.
fn url_len(s: &str) -> usize {
    let mut end = s
        .find(|c: char| c.is_whitespace() || c == '<')
        .unwrap_or(s.len());
    loop {
        let url = &s[..end];
        let Some(last) = url.chars().next_back() else {
            break;
        };
        let trim = match last {
            '?' | '!' | '.' | ',' | ':' | ';' | '*' | '_' | '~' | '\'' | '"' => true,
            ')' => url.matches(')').count() > url.matches('(').count(),
            _ => false,
        };
        if !trim {
            break;
        }
        end -= last.len_utf8();
    }
    end
}

/// The host part after the scheme / `www.` is a plausible domain: letters, digits, `-`, `_`, `.`;
/// `www.` needs a dot in it (`www.example.com`), a scheme any non-empty host (`http://localhost`).
fn valid_domain(after: &str, scheme: bool) -> bool {
    let host = after.split(['/', '?', '#', ':']).next().unwrap_or("");
    if host.is_empty()
        || !host
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return false;
    }
    scheme || host.trim_end_matches('.').contains('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(text: &str) -> Vec<(&str, String)> {
        find(text)
            .into_iter()
            .map(|a| (&text[a.range], a.href))
            .collect()
    }

    #[test]
    fn finds_urls_and_www() {
        assert_eq!(
            urls("see https://example.com/a?b=1#c now"),
            [(
                "https://example.com/a?b=1#c",
                "https://example.com/a?b=1#c".to_string()
            )]
        );
        assert_eq!(
            urls("www.example.com"),
            [("www.example.com", "http://www.example.com".to_string())]
        );
        assert_eq!(
            urls("HTTP://X.org"),
            [("HTTP://X.org", "HTTP://X.org".to_string())]
        );
        assert_eq!(
            urls("http://localhost:3000/x"),
            [(
                "http://localhost:3000/x",
                "http://localhost:3000/x".to_string()
            )]
        );
        assert_eq!(urls("a https://a.b and https://c.d").len(), 2);
    }

    #[test]
    fn trims_trailing_punctuation_and_parens() {
        assert_eq!(
            urls("Go to https://example.com.")[0].0,
            "https://example.com"
        );
        assert_eq!(
            urls("(see https://example.com)")[0].0,
            "https://example.com"
        );
        assert_eq!(
            urls("https://en.wikipedia.org/wiki/Rust_(language))")[0].0,
            "https://en.wikipedia.org/wiki/Rust_(language)"
        );
        assert_eq!(
            urls("https://example.com/?q=1&x=2;")[0].0,
            "https://example.com/?q=1&x=2"
        );
        assert_eq!(urls("https://a.b<br>")[0].0, "https://a.b");
    }

    #[test]
    fn needs_a_boundary_and_a_domain() {
        assert_eq!(urls("xhttps://example.com"), []);
        assert_eq!(urls("https://"), []);
        assert_eq!(urls("https:// x"), []);
        assert_eq!(urls("www."), []);
        assert_eq!(urls("www.x"), []);
        assert_eq!(urls("ftp://example.com"), []);
        assert_eq!(urls("**https://a.b**")[0].0, "https://a.b");
    }

    #[test]
    fn ranges_are_byte_offsets() {
        let text = "zażółć https://ż.pl ok";
        let a = &find(text)[0];
        assert_eq!(&text[a.range.clone()], "https://ż.pl");
    }
}
