//! Stripping of inline Markdown (`**bold**`, `*it*`, `` `code` ``, `[link](url)`, `~~x~~`)
//! from cell and header texts.

/// Deepest nesting of emphasis / links that is unwrapped; anything deeper is kept verbatim.
const MAX_DEPTH: usize = 16;

/// Remove inline Markdown formatting, keeping the visible text.
pub(crate) fn strip_inline(text: &str) -> String {
    if !text.contains(['*', '_', '~', '`', '[', '\\']) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    strip_into(&chars, &mut out, 0);
    out
}

fn strip_into(s: &[char], out: &mut String, depth: usize) {
    if depth > MAX_DEPTH {
        out.extend(s);
        return;
    }
    let mut i = 0;
    while i < s.len() {
        let ch = s[i];
        match ch {
            '\\' if s.get(i + 1).is_some_and(char::is_ascii_punctuation) => {
                out.push(s[i + 1]);
                i += 2;
            }
            '`' => {
                let n = run_len(s, i, '`');
                if let Some(close) = find_run(s, i + n, '`', n) {
                    let inner: String = s[i + n..close].iter().collect();
                    out.push_str(strip_code_padding(&inner));
                    i = close + n;
                } else {
                    out.extend(&s[i..i + n]);
                    i += n;
                }
            }
            '!' if s.get(i + 1) == Some(&'[') => {
                if let Some((text_end, end)) = link_at(s, i + 1) {
                    strip_into(&s[i + 2..text_end], out, depth + 1);
                    i = end;
                } else {
                    out.push('!');
                    i += 1;
                }
            }
            '[' => {
                if let Some((text_end, end)) = link_at(s, i) {
                    strip_into(&s[i + 1..text_end], out, depth + 1);
                    i = end;
                } else {
                    out.push('[');
                    i += 1;
                }
            }
            '*' | '_' | '~' => {
                let n = run_len(s, i, ch);
                let valid_run = if ch == '~' { n == 2 } else { n <= 3 };
                if let Some(close) = find_closing_delim(s, i, n, ch).filter(|_| valid_run) {
                    strip_into(&s[i + n..close], out, depth + 1);
                    i = close + n;
                } else {
                    out.extend(&s[i..i + n]);
                    i += n;
                }
            }
            _ => {
                out.push(ch);
                i += 1;
            }
        }
    }
}

fn strip_code_padding(inner: &str) -> &str {
    if inner.len() >= 2
        && inner.starts_with(' ')
        && inner.ends_with(' ')
        && !inner.trim().is_empty()
    {
        &inner[1..inner.len() - 1]
    } else {
        inner
    }
}

fn run_len(s: &[char], start: usize, ch: char) -> usize {
    s[start..].iter().take_while(|&&c| c == ch).count()
}

/// Position of the next run of exactly `n` `ch` characters at or after `from`.
fn find_run(s: &[char], from: usize, ch: char, n: usize) -> Option<usize> {
    let mut j = from;
    while j < s.len() {
        if s[j] == ch {
            let m = run_len(s, j, ch);
            if m == n {
                return Some(j);
            }
            j += m;
        } else {
            j += 1;
        }
    }
    None
}

/// Closing delimiter for an emphasis / strikethrough run opening at `open`.
fn find_closing_delim(s: &[char], open: usize, n: usize, ch: char) -> Option<usize> {
    let after = *s.get(open + n)?;
    if after.is_whitespace() {
        return None;
    }
    if ch == '_' && open > 0 && s[open - 1].is_alphanumeric() {
        return None;
    }
    let mut j = open + n + 1;
    while j < s.len() {
        if s[j] == ch {
            let m = run_len(s, j, ch);
            let before_ok = !s[j - 1].is_whitespace();
            let after_ok = ch != '_' || !s.get(j + m).is_some_and(|c| c.is_alphanumeric());
            if m == n && before_ok && after_ok {
                return Some(j);
            }
            j += m;
        } else {
            j += 1;
        }
    }
    None
}

/// For `[text](url)` starting at `open` (the `[`): (index of `]`, index after `)`).
fn link_at(s: &[char], open: usize) -> Option<(usize, usize)> {
    let mut depth = 0usize;
    let mut j = open;
    let close = loop {
        match s.get(j)? {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    break j;
                }
            }
            _ => {}
        }
        j += 1;
    };
    if s.get(close + 1) != Some(&'(') {
        return None;
    }
    let mut depth = 0usize;
    let mut k = close + 1;
    loop {
        match s.get(k)? {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((close, k + 1));
                }
            }
            _ => {}
        }
        k += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::strip_inline;

    #[test]
    fn strips_common_inline_markdown() {
        assert_eq!(strip_inline("**12**"), "12");
        assert_eq!(strip_inline("*it*"), "it");
        assert_eq!(strip_inline("__b__"), "b");
        assert_eq!(strip_inline("`x`"), "x");
        assert_eq!(strip_inline("`` a`b ``"), "a`b");
        assert_eq!(strip_inline("[Amount](http://x.y/(z))"), "Amount");
        assert_eq!(strip_inline("![alt](img.png)"), "alt");
        assert_eq!(strip_inline("~~gone~~"), "gone");
        assert_eq!(strip_inline("***both***"), "both");
        assert_eq!(strip_inline("**[x](y)**"), "x");
        assert_eq!(strip_inline(r"\*literal\*"), "*literal*");
    }

    #[test]
    fn keeps_non_markdown_text() {
        assert_eq!(strip_inline("[x]"), "[x]");
        assert_eq!(strip_inline("[ ]"), "[ ]");
        assert_eq!(strip_inline("snake_case_name"), "snake_case_name");
        assert_eq!(strip_inline("a * b * c"), "a * b * c");
        assert_eq!(strip_inline("**unclosed"), "**unclosed");
        assert_eq!(strip_inline("~single~"), "~single~");
        assert_eq!(strip_inline("[a](b"), "[a](b");
    }

    #[test]
    fn deep_nesting_does_not_overflow() {
        let s = "[".repeat(5000) + &"]".repeat(5000);
        let _ = strip_inline(&s);
        let s = "*a".repeat(5000);
        let _ = strip_inline(&s);
        let s = format!("{}x{}", "[".repeat(100), "](u)".repeat(100));
        let _ = strip_inline(&s);
    }
}
