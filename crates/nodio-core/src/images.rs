//! Images in `.img/` folders (SPEC §4.4): references, path rewriting on moves, orphans.

use std::collections::HashMap;

use pulldown_cmark::{Event, Parser, Tag};

use crate::markdown::{parser_options, resolve_relative};

pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "heic"];

pub fn is_image_path(p: &str) -> bool {
    p.rsplit_once('.')
        .is_some_and(|(_, e)| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// An image reference in a note: where its destination text is in the source and what it
/// points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRef {
    /// Byte range of the destination text in the note source.
    pub range: std::ops::Range<usize>,
    /// The destination as written.
    pub dest: String,
}

/// Every image destination of a note: Markdown images and `<img src="…">` in raw HTML.
pub fn image_refs(text: &str) -> Vec<ImageRef> {
    let mut out = Vec::new();
    for (ev, range) in Parser::new_ext(text, parser_options()).into_offset_iter() {
        match ev {
            Event::Start(Tag::Image { dest_url, .. }) => {
                let src = &text[range.clone()];
                // `![alt](dest "title")`: the destination follows the last `](` before it.
                if let Some(paren) = src.rfind("](").map(|i| i + 2) {
                    let after = &src[paren..];
                    let lead = after.len() - after.trim_start().len();
                    let start = range.start + paren + lead;
                    let raw = &text[start..];
                    let (s, len) = if let Some(inner) = raw.strip_prefix('<') {
                        (start + 1, inner.find('>').unwrap_or(0))
                    } else {
                        (
                            start,
                            raw.find(|c: char| c.is_whitespace() || c == ')')
                                .unwrap_or(raw.len()),
                        )
                    };
                    out.push(ImageRef {
                        range: s..s + len,
                        dest: text[s..s + len].to_string(),
                    });
                } else {
                    let _ = dest_url;
                }
            }
            Event::Html(h) | Event::InlineHtml(h) => {
                let mut from = 0;
                while let Some(i) = h[from..].find("<img") {
                    let tag_start = from + i;
                    let tag_end = h[tag_start..].find('>').map_or(h.len(), |e| tag_start + e);
                    let tag = &h[tag_start..tag_end];
                    if let Some(s) = tag.find("src=") {
                        let v = &tag[s + 4..];
                        let (q, body) = match v.chars().next() {
                            Some(q @ ('"' | '\'')) => (Some(q), &v[1..]),
                            _ => (None, v),
                        };
                        let len = match q {
                            Some(q) => body.find(q).unwrap_or(body.len()),
                            None => body
                                .find(|c: char| c.is_whitespace() || c == '>')
                                .unwrap_or(body.len()),
                        };
                        // Position of the html chunk in the source.
                        if let Some(base) = text[range.clone()].find(&*h).map(|b| range.start + b) {
                            let start = base + tag_start + s + 4 + usize::from(q.is_some());
                            out.push(ImageRef {
                                range: start..start + len,
                                dest: body[..len].to_string(),
                            });
                        }
                    }
                    from = tag_end;
                }
            }
            _ => {}
        }
    }
    out
}

/// Workspace-relative paths of the local images a note references.
pub fn local_images(note_path: &str, text: &str) -> Vec<String> {
    let mut v: Vec<String> = image_refs(text)
        .into_iter()
        .filter_map(|r| resolve_relative(note_path, &r.dest))
        .filter(|p| is_image_path(p))
        .collect();
    v.dedup();
    v
}

/// Relative path from a folder (workspace-relative, "" = root) to a workspace-relative path.
pub fn relative_path(from_dir: &str, to: &str) -> String {
    let from: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    let to_parts: Vec<&str> = to.split('/').filter(|s| !s.is_empty()).collect();
    let common = from
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<&str> = std::iter::repeat_n("..", from.len() - common).collect();
    parts.extend(&to_parts[common..]);
    parts.join("/")
}

pub fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// Rewrites the image destinations of a note moved from `old_path` to `new_path`; `moved`
/// maps old workspace-relative image paths to their new location (images that didn't move
/// keep pointing to where they are). Only destinations whose target changes are touched.
pub fn rewrite_for_move<S: std::hash::BuildHasher>(
    text: &str,
    old_path: &str,
    new_path: &str,
    moved: &HashMap<String, String, S>,
) -> String {
    let new_dir = parent_dir(new_path);
    let mut out = text.to_string();
    let mut refs = image_refs(text);
    refs.sort_by_key(|r| std::cmp::Reverse(r.range.start));
    for r in refs {
        let Some(old_target) = resolve_relative(old_path, &r.dest) else {
            continue;
        };
        let target = moved.get(&old_target).cloned().unwrap_or(old_target);
        let mut rel = relative_path(new_dir, &target);
        if resolve_relative(new_path, &r.dest).as_deref() == Some(target.as_str()) {
            continue;
        }
        if rel.contains(' ') && !r.dest.contains("%20") {
            rel = rel.replace(' ', "%20");
        }
        out.replace_range(r.range.clone(), &rel);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_markdown_and_html_images() {
        let t = "# A\n![x](.img/a.png) and ![y](<.img/b c.png> \"t\")\n\n<img src=\".img/d.png\" width=3>\n\n![r](https://x/y.png)\n";
        let refs = image_refs(t);
        let dests: Vec<&str> = refs.iter().map(|r| r.dest.as_str()).collect();
        assert_eq!(
            dests,
            vec![
                ".img/a.png",
                ".img/b c.png",
                ".img/d.png",
                "https://x/y.png"
            ]
        );
        for r in &refs {
            assert_eq!(&t[r.range.clone()], r.dest);
        }
        assert_eq!(
            local_images("n/A.md", t),
            vec!["n/.img/a.png", "n/.img/b c.png", "n/.img/d.png"]
        );
    }

    #[test]
    fn relative_paths() {
        assert_eq!(relative_path("a/b", "a/c/x.png"), "../c/x.png");
        assert_eq!(relative_path("", "a/.img/x.png"), "a/.img/x.png");
        assert_eq!(relative_path("a", "a/.img/x.png"), ".img/x.png");
    }

    #[test]
    fn rewrite_on_move() {
        let t = "![a](.img/a.png) ![s](.img/shared.png) ![o](../other/x.png)\n";
        let mut moved = HashMap::new();
        moved.insert(
            "trips/.img/a.png".to_string(),
            "work/.img/a.png".to_string(),
        );
        // shared.png was copied, so it is in the destination too.
        moved.insert(
            "trips/.img/shared.png".to_string(),
            "work/.img/shared-2.png".to_string(),
        );
        let out = rewrite_for_move(t, "trips/L.md", "work/sub/L.md", &moved);
        assert_eq!(
            out,
            "![a](../.img/a.png) ![s](../.img/shared-2.png) ![o](../../other/x.png)\n"
        );
        let same = rewrite_for_move(t, "trips/L.md", "trips/M.md", &HashMap::new());
        assert_eq!(same, t);
    }
}
