//! Links between notes (SPEC §4.2): relative Markdown links to other `.md` files — finding them,
//! rewriting them when notes or folders are renamed or moved, and backlinks.
//!
//! Links stay ordinary, GitHub-friendly Markdown (`[Budget](../work/Budget.md#q1)`); nodio adds
//! no syntax of its own. Inline links and reference definitions (`[id]: other.md`) are both
//! found; links inside code are not links.

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Parser, Tag};

use crate::images::{parent_dir, relative_path};
use crate::index::is_note_path;
use crate::markdown::{parser_options, resolve_relative};

/// A link destination in a note's source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRef {
    /// Byte range of the destination text (without `<…>`).
    pub range: Range<usize>,
    /// The destination as written.
    pub dest: String,
    /// Written as `<dest>` (spaces allowed as they are).
    pub angle: bool,
}

/// The destination following byte `from` (after `](` or `]:` and spaces) in `text`.
fn dest_at(text: &str, from: usize) -> Option<LinkRef> {
    let rest = &text[from..];
    let lead = rest.len() - rest.trim_start().len();
    let start = from + lead;
    let raw = &text[start..];
    let (s, len, angle) = if let Some(inner) = raw.strip_prefix('<') {
        (start + 1, inner.find('>')?, true)
    } else {
        // Balanced parentheses are part of a destination: `[x](a_(b).md)`.
        let mut depth = 0usize;
        let mut end = raw.len();
        for (i, c) in raw.char_indices() {
            match c {
                '(' => depth += 1,
                ')' if depth == 0 => {
                    end = i;
                    break;
                }
                ')' => depth -= 1,
                c if c.is_whitespace() => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        (start, end, false)
    };
    (len > 0).then(|| LinkRef {
        range: s..s + len,
        dest: text[s..s + len].to_string(),
        angle,
    })
}

/// Every link destination of a note: inline links and reference definitions, in source order.
/// Images, autolinks and links in code are left out.
pub fn link_refs(text: &str) -> Vec<LinkRef> {
    let mut out = Vec::new();
    let mut parser = Parser::new_ext(text, parser_options()).into_offset_iter();
    let mut refs = Vec::new();
    {
        for (ev, range) in parser.by_ref() {
            if let Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                ..
            }) = ev
            {
                // `[text](dest "title")`: the destination follows the last `](` of the link.
                let src = &text[range.clone()];
                if let Some(i) = src.rfind("](")
                    && let Some(r) = dest_at(text, range.start + i + 2)
                {
                    out.push(r);
                }
            }
        }
        for (_, def) in parser.reference_definitions().iter() {
            let span = def.span.clone();
            if let Some(i) = text.get(span.clone()).and_then(|s| s.find("]:"))
                && let Some(r) = dest_at(text, span.start + i + 2)
            {
                refs.push(r);
            }
        }
    }
    out.extend(refs);
    out.sort_by_key(|r| r.range.start);
    out.dedup_by_key(|r| r.range.start);
    out
}

/// The note a destination points to, workspace-relative (`None`: not a link to a note).
pub fn note_target(note_path: &str, dest: &str) -> Option<String> {
    resolve_relative(note_path, dest).filter(|p| is_note_path(std::path::Path::new(p)))
}

/// Workspace-relative paths of the notes a note links to (sorted, without duplicates).
pub fn note_links(note_path: &str, text: &str) -> Vec<String> {
    let mut v: Vec<String> = link_refs(text)
        .into_iter()
        .filter_map(|r| note_target(note_path, &r.dest))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Same path, ignoring case (macOS disks are case-insensitive).
pub fn same_path(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// Where `path` is after `old` (a note or a folder) became `new`; `None` when it didn't move.
pub fn moved_path(path: &str, old: &str, new: &str) -> Option<String> {
    if same_path(path, old) {
        return Some(new.to_string());
    }
    let prefix = format!("{old}/");
    let head = path.get(..prefix.len())?;
    same_path(head, &prefix).then(|| format!("{new}/{}", &path[prefix.len()..]))
}

/// Where `path` was before `old` became `new` (the inverse of [`moved_path`]).
pub fn path_before(path: &str, old: &str, new: &str) -> String {
    moved_path(path, new, old).unwrap_or_else(|| path.to_string())
}

/// A relative path as a link destination: spaces encoded unless in `<…>`, everything else
/// percent-encoded when the old destination was.
fn encode_dest(rel: &str, angle: bool, encoded: bool) -> String {
    const SEG: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~')
        .remove(b'/');
    if encoded {
        percent_encoding::utf8_percent_encode(rel, SEG).to_string()
    } else if angle {
        rel.to_string()
    } else {
        rel.replace(' ', "%20")
    }
}

/// Rewrites the note links of a note that was at `old_path` and is now at `new_path` (the same
/// path when it didn't move) after the notes `moved` maps to new paths were renamed or moved.
/// Only destinations whose target changes are touched; their `#fragment` is kept.
pub fn rewrite(
    text: &str,
    old_path: &str,
    new_path: &str,
    moved: &dyn Fn(&str) -> Option<String>,
) -> String {
    let new_dir = parent_dir(new_path);
    let mut out = text.to_string();
    let mut refs = link_refs(text);
    refs.sort_by_key(|r| std::cmp::Reverse(r.range.start));
    for r in refs {
        let Some(old_target) = note_target(old_path, &r.dest) else {
            continue;
        };
        let target = moved(&old_target).unwrap_or(old_target);
        if note_target(new_path, &r.dest).is_some_and(|t| same_path(&t, &target)) {
            continue;
        }
        let suffix = r.dest.find(['#', '?']).map_or("", |i| &r.dest[i..]);
        let rel = relative_path(new_dir, &target);
        // Written percent-encoded beyond spaces (`Caf%C3%A9.md`): keep encoding everything.
        let encoded = r.dest.split('%').skip(1).any(|s| !s.starts_with("20"));
        let dest = encode_dest(&rel, r.angle, encoded);
        out.replace_range(r.range.clone(), &format!("{dest}{suffix}"));
    }
    out
}

/// A note that links to another, with the first line that does.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Backlink {
    pub path: String,
    pub title: String,
    /// 0-based line of the first link.
    pub line: usize,
    /// That line, trimmed (at most ~160 characters).
    pub context: String,
}

/// A note that another one links to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LinkedNote {
    pub path: String,
    pub title: String,
}

/// The first line of `text` (a note at `from`) that links to `target`, with its 0-based number.
pub fn first_link_line(text: &str, from: &str, target: &str) -> Option<(usize, String)> {
    let r = link_refs(text)
        .into_iter()
        .find(|r| note_target(from, &r.dest).is_some_and(|t| same_path(&t, target)))?;
    let line = text[..r.range.start].matches('\n').count();
    let start = text[..r.range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[r.range.start..]
        .find('\n')
        .map_or(text.len(), |i| r.range.start + i);
    let mut context = text[start..end].trim().to_string();
    if context.chars().count() > 160 {
        context = context.chars().take(159).collect::<String>() + "…";
    }
    Some((line, context))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_inline_links_and_definitions_but_not_images_or_code() {
        let t = "See [a](a.md) and [b](<b c.md> \"t\") ![i](.img/x.png)\n\n`[c](c.md)`\n\n[ref][r] [w](https://x.y)\n\n[r]: ../r.md#top\n";
        let dests: Vec<String> = link_refs(t).into_iter().map(|r| r.dest).collect();
        assert_eq!(dests, vec!["a.md", "b c.md", "https://x.y", "../r.md#top"]);
        for r in link_refs(t) {
            assert_eq!(&t[r.range.clone()], r.dest);
        }
        assert_eq!(note_links("n/x.md", t), vec!["n/a.md", "n/b c.md", "r.md"]);
    }

    #[test]
    fn link_text_with_brackets_and_images() {
        let t = "[![logo](.img/l.png)](Home.md) [a_(b)](a_(b).md)\n";
        let dests: Vec<String> = link_refs(t).into_iter().map(|r| r.dest).collect();
        assert_eq!(dests, vec!["Home.md", "a_(b).md"]);
    }

    #[test]
    fn moved_paths_follow_notes_and_folders() {
        assert_eq!(
            moved_path("a/b.md", "a/b.md", "c.md").as_deref(),
            Some("c.md")
        );
        assert_eq!(
            moved_path("work/x/y.md", "work", "archive/work").as_deref(),
            Some("archive/work/x/y.md")
        );
        assert_eq!(moved_path("workshop/y.md", "work", "w2"), None);
        assert_eq!(
            moved_path("Work/y.md", "work", "w2").as_deref(),
            Some("w2/y.md")
        );
        assert_eq!(
            path_before("archive/work/y.md", "work", "archive/work"),
            "work/y.md"
        );
        assert_eq!(path_before("z.md", "work", "archive/work"), "z.md");
    }

    #[test]
    fn rewrites_links_to_a_renamed_note() {
        let t = "# Plan\n- see [budget](work/Budget.md#q1) and [b](work/Budget.md)\n- [other](work/Other.md)\n";
        let moved = |p: &str| moved_path(p, "work/Budget.md", "work/Money 2027.md");
        let out = rewrite(t, "Plan.md", "Plan.md", &moved);
        assert_eq!(
            out,
            "# Plan\n- see [budget](work/Money%202027.md#q1) and [b](work/Money%202027.md)\n- [other](work/Other.md)\n"
        );
        // Nothing to do: byte for byte the same.
        assert_eq!(rewrite(t, "Plan.md", "Plan.md", &|_: &str| None), t);
    }

    #[test]
    fn rewrites_the_links_of_a_moved_note() {
        let t = "[up](../Index.md) [side](Sibling.md) [me](Note.md#x) [web](https://a.b/c.md)\n\n[d]: <Sibling.md>\n";
        let moved = |p: &str| moved_path(p, "a/Note.md", "b/c/Note.md");
        let out = rewrite(t, "a/Note.md", "b/c/Note.md", &moved);
        assert_eq!(
            out,
            "[up](../../Index.md) [side](../../a/Sibling.md) [me](Note.md#x) [web](https://a.b/c.md)\n\n[d]: <../../a/Sibling.md>\n"
        );
    }

    #[test]
    fn keeps_angle_brackets_and_percent_encoding() {
        let t = "[a](<old name.md>) [b](Caf%C3%A9.md)\n";
        let moved = |p: &str| {
            moved_path(p, "old name.md", "new name.md")
                .or_else(|| moved_path(p, "Café.md", "Bar/Café.md"))
        };
        let out = rewrite(t, "x.md", "x.md", &moved);
        assert_eq!(out, "[a](<new name.md>) [b](Bar/Caf%C3%A9.md)\n");
    }

    #[test]
    fn folder_moves_rewrite_links_into_and_out_of_the_folder() {
        // A note outside links into the folder; a note inside links out and within.
        let moved = |p: &str| moved_path(p, "work", "archive/work");
        let outside = "[x](work/sub/X.md) [y](work.md)\n";
        assert_eq!(
            rewrite(outside, "Home.md", "Home.md", &moved),
            "[x](archive/work/sub/X.md) [y](work.md)\n"
        );
        let inside = "[home](../Home.md) [sib](Y.md)\n";
        assert_eq!(
            rewrite(inside, "work/X.md", "archive/work/X.md", &moved),
            "[home](../../Home.md) [sib](Y.md)\n"
        );
    }

    #[test]
    fn first_link_line_gives_the_line_and_its_text() {
        let t = "# T\n\nIntro\n  - links to [B](b.md) here  \n[B again](b.md)\n";
        assert_eq!(
            first_link_line(t, "a.md", "b.md"),
            Some((3, "- links to [B](b.md) here".to_string()))
        );
        assert_eq!(first_link_line(t, "a.md", "c.md"), None);
    }
}
