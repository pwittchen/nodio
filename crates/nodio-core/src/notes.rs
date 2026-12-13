//! Note-level helpers: front matter, title, tags, words, excerpt, slugs (SPEC §4.2).

/// Front matter found at the top of a note (`---` YAML block). Only `title` and `tags` are read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrontMatter {
    pub title: Option<String>,
    pub tags: Vec<String>,
    /// Number of lines the block spans, including both `---` fences (0 when absent).
    pub lines: usize,
}

/// Parses the optional front matter block. Handles `title: x`, `tags: [a, b]`, `tags: a, b`
/// and block lists (`tags:` followed by `- a` lines). Anything else is ignored.
pub fn front_matter(text: &str) -> FrontMatter {
    let mut lines = text.split('\n');
    match lines.next() {
        Some(first) if first.trim_end() == "---" => {}
        _ => return FrontMatter::default(),
    }
    let mut fm = FrontMatter::default();
    let mut in_tags_block = false;
    for (i, raw) in lines.enumerate() {
        let line = raw.trim_end_matches('\r');
        if line.trim_end() == "---" || line.trim_end() == "..." {
            fm.lines = i + 2;
            return fm;
        }
        if in_tags_block {
            if let Some(item) = line.trim_start().strip_prefix("- ") {
                push_tag(&mut fm.tags, item);
                continue;
            }
            in_tags_block = false;
        }
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "title" => {
                let v = unquote(value);
                if !v.is_empty() {
                    fm.title = Some(v.to_string());
                }
            }
            "tags" | "tag" => {
                if value.is_empty() {
                    in_tags_block = true;
                } else {
                    let inner = value
                        .strip_prefix('[')
                        .and_then(|v| v.strip_suffix(']'))
                        .unwrap_or(value);
                    for t in inner.split(',') {
                        push_tag(&mut fm.tags, t);
                    }
                }
            }
            _ => {}
        }
    }
    // No closing fence: not front matter.
    FrontMatter::default()
}

fn push_tag(tags: &mut Vec<String>, raw: &str) {
    let t = unquote(raw.trim()).trim_start_matches('#').trim();
    if !t.is_empty() && !tags.iter().any(|x| x == t) {
        tags.push(t.to_string());
    }
}

fn unquote(v: &str) -> &str {
    let v = v.trim();
    if v.len() >= 2
        && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
    {
        &v[1..v.len() - 1]
    } else {
        v
    }
}

/// The note title: front matter `title:`, else the first `# ` heading, else the file name
/// without extension (`file_stem`), its underscores shown as spaces.
pub fn title(text: &str, file_stem: &str) -> String {
    explicit_title(text).unwrap_or_else(|| file_stem.replace('_', " "))
}

/// The title the note's text gives itself: front matter `title:`, else the first `# ` heading.
pub fn explicit_title(text: &str) -> Option<String> {
    let fm = front_matter(text);
    fm.title.or_else(|| first_h1(text, fm.lines))
}

/// The text of the first `# ` heading outside code blocks, starting at `skip` lines.
pub fn first_h1(text: &str, skip: usize) -> Option<String> {
    let mut fence: Option<String> = None;
    for line in text.lines().skip(skip) {
        let t = line.trim_start();
        if let Some(f) = &fence {
            if t.starts_with(f.as_str()) {
                fence = None;
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = Some(t[..3].to_string());
            continue;
        }
        if let Some(h) = line.strip_prefix("# ") {
            let h = strip_inline(h.trim().trim_end_matches('#').trim());
            if !h.is_empty() {
                return Some(h);
            }
        }
    }
    None
}

/// Strips common inline Markdown (`**`, `*`, `_`, `` ` ``, `~~`, `==`, links) for titles and
/// excerpts.
pub fn strip_inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' | '`' | '~' => {}
            // `==highlight==` markers (a lone `==` between spaces stays).
            '=' if chars.peek() == Some(&'=') => {
                chars.next();
                let prev_solid = out.chars().last().is_some_and(|p| !p.is_whitespace());
                let next_solid = chars.peek().is_some_and(|n| !n.is_whitespace());
                if !prev_solid && !next_solid || chars.peek() == Some(&'=') {
                    out.push_str("==");
                    while chars.peek() == Some(&'=') {
                        out.push('=');
                        chars.next();
                    }
                }
            }
            '_' => {
                // Keep intra-word underscores (snake_case).
                let prev_alnum = out.chars().last().is_some_and(char::is_alphanumeric);
                let next_alnum = chars.peek().is_some_and(|n| n.is_alphanumeric());
                if prev_alnum && next_alnum {
                    out.push('_');
                }
            }
            '!' if chars.peek() == Some(&'[') => {}
            '[' => {
                // [text](url) → text
                let rest: String = chars.clone().collect();
                if let Some(close) = rest.find("](")
                    && let Some(end) = rest[close..].find(')')
                {
                    out.push_str(&rest[..close]);
                    let skip = close + end + 1;
                    for _ in 0..rest[..skip].chars().count() {
                        chars.next();
                    }
                    continue;
                }
                out.push('[');
            }
            _ => out.push(c),
        }
    }
    out
}

/// Number of words in the note body (front matter excluded).
pub fn word_count(text: &str) -> usize {
    let fm = front_matter(text);
    body_lines(text, fm.lines)
        .map(|l| {
            l.split_whitespace()
                .filter(|w| w.chars().any(char::is_alphanumeric))
                .count()
        })
        .sum()
}

fn body_lines(text: &str, skip: usize) -> impl Iterator<Item = &str> {
    text.lines().skip(skip)
}

/// The first ~`max` characters of body text: headings, front matter, code fences, tables,
/// HTML comments and image lines skipped, inline Markdown stripped.
pub fn excerpt(text: &str, max: usize) -> String {
    let fm = front_matter(text);
    let mut out = String::new();
    let mut in_code = false;
    for line in body_lines(text, fm.lines) {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code
            || t.is_empty()
            || t.starts_with('#')
            || t.starts_with('|')
            || t.starts_with("<!--")
            || t.starts_with("![")
            || t == "---"
        {
            continue;
        }
        let t = t.trim_start_matches(['>', '-', '*', '+', ' ']);
        let t = t
            .strip_prefix("[ ] ")
            .or_else(|| t.strip_prefix("[x] "))
            .or_else(|| t.strip_prefix("[X] "))
            .unwrap_or(t);
        let t = strip_inline(t);
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&t);
        if out.chars().count() >= max {
            break;
        }
    }
    if out.chars().count() > max {
        let cut: String = out.chars().take(max).collect();
        let cut = match cut.rfind(' ') {
            Some(i) if i > max / 2 => cut[..i].to_string(),
            _ => cut,
        };
        format!("{}…", cut.trim_end())
    } else {
        out
    }
}

/// File name slug for a title (SPEC §4.2): keep letters, digits, `-`, `_`; whitespace and
/// separators become one `_` (file names carry no spaces); max 80 chars. Returns `None` when
/// nothing usable remains.
pub fn slug(title: &str) -> Option<String> {
    let mut s = String::new();
    let mut last_sep = true;
    for c in strip_inline(title).chars() {
        if c.is_alphanumeric() || c == '-' {
            s.push(c);
            last_sep = false;
        } else if (c == '_' || c.is_whitespace() || matches!(c, '/' | ':' | '.' | ',' | '&' | '+'))
            && !last_sep
        {
            s.push('_');
            last_sep = true;
        }
    }
    let s: String = s.trim_matches('_').chars().take(80).collect();
    let s = s.trim_matches('_').to_string();
    (!s.is_empty()).then_some(s)
}

/// Whether a file stem still follows a title: it is the title's slug (also an older slug that
/// kept spaces, `Lisbon trip.md`), so a new title renames the file along with it.
pub fn stem_follows(stem: &str, title: &str) -> bool {
    slug(title).is_some_and(|s| s == stem.replace(' ', "_"))
}

/// Lowercase slug used for image file names: `Lisbon trip` → `lisbon-trip`.
pub fn file_slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            s.extend(c.to_lowercase());
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_end_matches('-').to_string();
    if s.is_empty() {
        "image".into()
    } else {
        s.chars().take(60).collect()
    }
}

/// True for `Untitled`, `Untitled 2`, … (default names that get renamed from the title).
pub fn is_untitled(stem: &str) -> bool {
    match stem.strip_prefix("Untitled") {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix(' ')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())),
        None => false,
    }
}

/// Inline `#tags` in the body (outside code), in addition to front matter tags.
pub fn inline_tags(text: &str) -> Vec<String> {
    let fm = front_matter(text);
    let mut tags = Vec::new();
    let mut in_code = false;
    for line in body_lines(text, fm.lines) {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code || t.starts_with('#') && t.chars().nth(1).is_some_and(|c| c == '#' || c == ' ') {
            continue;
        }
        let bytes: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == '#' && (i == 0 || bytes[i - 1].is_whitespace()) {
                let tag: String = bytes[i + 1..]
                    .iter()
                    .take_while(|c| c.is_alphanumeric() || **c == '-' || **c == '_' || **c == '/')
                    .collect();
                if tag.chars().any(char::is_alphabetic) && !tags.contains(&tag) {
                    i += tag.chars().count();
                    tags.push(tag);
                }
            }
            i += 1;
        }
    }
    tags
}

/// All tags of a note: front matter first, then inline `#tags`.
pub fn tags(text: &str) -> Vec<String> {
    let mut t = front_matter(text).tags;
    for tag in inline_tags(text) {
        if !t.contains(&tag) {
            t.push(tag);
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_title_and_tags() {
        let t = "---\ntitle: \"Budget 2026\"\ntags: [money, home]\nother: 1\n---\n# Heading\n";
        let fm = front_matter(t);
        assert_eq!(fm.title.as_deref(), Some("Budget 2026"));
        assert_eq!(fm.tags, vec!["money", "home"]);
        assert_eq!(fm.lines, 5);
        assert_eq!(title(t, "file"), "Budget 2026");
    }

    #[test]
    fn strips_highlight_markers() {
        assert_eq!(strip_inline("A ==key== idea"), "A key idea");
        assert_eq!(strip_inline("a == b, x === y"), "a == b, x === y");
    }

    #[test]
    fn front_matter_block_tags() {
        let fm = front_matter("---\ntags:\n  - a\n  - b\n---\n");
        assert_eq!(fm.tags, vec!["a", "b"]);
    }

    #[test]
    fn unclosed_front_matter_is_ignored() {
        assert_eq!(front_matter("---\ntitle: x\n"), FrontMatter::default());
    }

    #[test]
    fn title_fallbacks() {
        assert_eq!(title("intro\n# **Lisbon** trip\n", "x"), "Lisbon trip");
        assert_eq!(title("```\n# not\n```\nplain", "Oslo"), "Oslo");
        assert_eq!(title("## sub only", "Oslo"), "Oslo");
        assert_eq!(title("plain", "Oslo_trip"), "Oslo trip");
    }

    #[test]
    fn slugs() {
        assert_eq!(
            slug("Trip: Lisbon / 2026!").as_deref(),
            Some("Trip_Lisbon_2026")
        );
        assert_eq!(slug("_a  b_").as_deref(), Some("a_b"));
        assert!(stem_follows("Lisbon_trip", "Lisbon trip"));
        assert!(stem_follows("Lisbon trip", "Lisbon trip"));
        assert!(!stem_follows("README", "nodio"));
        assert_eq!(slug("   ").as_deref(), None);
        assert_eq!(slug(&"a".repeat(100)).unwrap().len(), 80);
        assert_eq!(file_slug("Lisbon Trip 2026"), "lisbon-trip-2026");
        assert_eq!(file_slug("!!!"), "image");
    }

    #[test]
    fn untitled_detection() {
        assert!(is_untitled("Untitled"));
        assert!(is_untitled("Untitled 12"));
        assert!(!is_untitled("Untitled notes"));
        assert!(!is_untitled("Budget"));
    }

    #[test]
    fn words_and_excerpt() {
        let t = "---\ntitle: x\n---\n# Head\n\nHello **world**, this is [a link](http://x).\n\n| a | b |\n";
        assert_eq!(excerpt(t, 140), "Hello world, this is a link.");
        assert_eq!(word_count("one two\n\nthree - four"), 4);
        let long = "word ".repeat(100);
        assert!(excerpt(&long, 20).ends_with('…'));
    }

    #[test]
    fn tags_inline_and_front() {
        let t = "---\ntags: a\n---\nSome #idea and #b-2 but not a#b or `#code`\n# Heading\n";
        assert_eq!(tags(t), vec!["a", "idea", "b-2"]);
    }
}
