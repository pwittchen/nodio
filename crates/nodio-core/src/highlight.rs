//! `==highlighted==` text (SPEC §8.1): pulldown-cmark has no such extension, so the writer's
//! event stream is rewritten here: a matched pair of `==` inside one block's text becomes
//! `<mark>` … `</mark>` (as inline HTML events); everything else passes through unchanged.
//!
//! An opening `==` must be followed, and a closing one preceded, by a non-space; runs of three
//! or more `=` stay literal. A pair must sit at the same inline nesting depth (both inside or
//! both outside the same `**…**`, link, …). Code spans, code blocks and image alt text are
//! left alone; an unmatched `==` stays as text.

use std::ops::Range;

use pulldown_cmark::{CowStr, Event, Tag, TagEnd};

type Item<'a> = (Event<'a>, Range<usize>);

/// A `==` delimiter: event index and byte offset of the `==` in that text event.
#[derive(Clone, Copy)]
struct Delim {
    event: usize,
    at: usize,
    depth: usize,
}

fn is_inline(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
    )
}

fn is_inline_end(tag: TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
    )
}

/// Whether the character next to a delimiter at an event boundary counts as non-space: inline
/// content (text, code, a tag) does, a line break or the end of the block doesn't.
fn solid_neighbour(ev: Option<&Event>) -> bool {
    match ev {
        Some(Event::Text(t)) => !t.is_empty(),
        Some(Event::Start(tag)) => is_inline(tag) || matches!(tag, Tag::Image { .. }),
        Some(Event::End(tag)) => is_inline_end(*tag) || *tag == TagEnd::Image,
        Some(Event::Code(_) | Event::InlineHtml(_) | Event::InlineMath(_)) => true,
        _ => false,
    }
}

/// Rewrites `==text==` into `<mark>text</mark>`.
pub fn apply<'a>(events: impl Iterator<Item = Item<'a>>) -> Vec<Item<'a>> {
    let events: Vec<Item<'a>> = events.collect();
    // (event index, byte offset, opens) for every matched delimiter.
    let mut marks: Vec<(usize, usize, bool)> = Vec::new();
    let mut open: Vec<Delim> = Vec::new();
    let mut depth = 0usize;
    // Inside a code block, image or metadata block: text there is not inline Markdown.
    let mut opaque = 0usize;
    for (i, (ev, _)) in events.iter().enumerate() {
        match ev {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. } | Tag::MetadataBlock(_)) => {
                opaque += 1;
            }
            Event::End(TagEnd::CodeBlock | TagEnd::Image | TagEnd::MetadataBlock(_)) => {
                opaque = opaque.saturating_sub(1);
            }
            _ if opaque > 0 => {}
            Event::Start(tag) if is_inline(tag) => depth += 1,
            Event::End(tag) if is_inline_end(*tag) => {
                depth = depth.saturating_sub(1);
                open.retain(|d| d.depth <= depth);
            }
            // Any block boundary: unmatched openers stay literal.
            Event::Start(_) | Event::End(_) => {
                open.clear();
                depth = 0;
            }
            Event::Text(t) => {
                let s: &str = t;
                let bytes = s.as_bytes();
                let mut k = 0;
                while k + 1 < bytes.len() {
                    if !(bytes[k] == b'=' && bytes[k + 1] == b'=') {
                        k += 1;
                        continue;
                    }
                    let run_end = bytes[k..]
                        .iter()
                        .position(|&b| b != b'=')
                        .map_or(bytes.len(), |n| k + n);
                    if run_end - k != 2 || (k > 0 && bytes[k - 1] == b'=') {
                        k = run_end;
                        continue;
                    }
                    let before = s[..k].chars().next_back().map_or_else(
                        || solid_neighbour(i.checked_sub(1).map(|j| &events[j].0)),
                        |c| !c.is_whitespace(),
                    );
                    let after = s[k + 2..].chars().next().map_or_else(
                        || solid_neighbour(events.get(i + 1).map(|e| &e.0)),
                        |c| !c.is_whitespace(),
                    );
                    if let Some(d) = open.pop_if(|d| before && d.depth == depth) {
                        marks.push((d.event, d.at, true));
                        marks.push((i, k, false));
                    } else if after {
                        open.push(Delim {
                            event: i,
                            at: k,
                            depth,
                        });
                    }
                    k += 2;
                }
            }
            _ => {}
        }
    }
    if marks.is_empty() {
        return events;
    }
    marks.sort_unstable_by_key(|&(e, at, _)| (e, at));
    let mut out = Vec::with_capacity(events.len() + marks.len() * 2);
    let mut m = marks.iter().peekable();
    for (i, (ev, range)) in events.into_iter().enumerate() {
        if m.peek().is_none_or(|&&(e, _, _)| e != i) {
            out.push((ev, range));
            continue;
        }
        let Event::Text(t) = &ev else {
            out.push((ev, range));
            continue;
        };
        let mut from = 0;
        while let Some(&&(_, at, opens)) = m.peek().filter(|&&&(e, _, _)| e == i) {
            m.next();
            if at > from {
                out.push((
                    Event::Text(CowStr::from(t[from..at].to_string())),
                    range.clone(),
                ));
            }
            let tag = if opens { "<mark>" } else { "</mark>" };
            out.push((Event::InlineHtml(CowStr::Borrowed(tag)), range.clone()));
            from = at + 2;
        }
        if from < t.len() {
            out.push((
                Event::Text(CowStr::from(t[from..].to_string())),
                range.clone(),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::markdown::{RenderOptions, render};

    fn html(src: &str) -> String {
        render(src, &RenderOptions::default()).html
    }

    #[test]
    fn marks_highlighted_text() {
        assert!(html("Some ==key words== here.\n").contains("Some <mark>key words</mark> here."));
        assert!(html("==a== and ==b==\n").contains("<mark>a</mark> and <mark>b</mark>"));
        assert!(html("==**bold** too==\n").contains("<mark><strong>bold</strong> too</mark>"));
        assert!(html("**==inside==**\n").contains("<strong><mark>inside</mark></strong>"));
        assert!(html("# A ==title==\n").contains("<mark>title</mark>"));
        assert!(html("| a |\n|---|\n| a ==x== |\n").contains("<mark>x</mark>"));
    }

    #[test]
    fn leaves_other_equals_signs_alone() {
        for src in [
            "a == b\n",
            "a ==b\n",
            "===a===\n",
            "`==code==`\n",
            "```\n==code==\n```\n",
            "==a **b== c**\n",
            "==a\n\nb==\n",
        ] {
            assert!(!html(src).contains("<mark>"), "{src}: {}", html(src));
        }
        assert!(html("a == b\n").contains("a == b"));
        assert!(html("![==alt==](x.png)\n").contains("alt=\"==alt==\""));
    }
}
