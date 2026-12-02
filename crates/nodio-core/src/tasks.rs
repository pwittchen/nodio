//! Task list items: extraction and the safe toggle (SPEC §8.2).

use serde::Serialize;

use crate::patch::{Patch, lines};

/// A checkbox found in a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Task {
    /// 0-based line.
    pub line: usize,
    /// Task text without the list marker and checkbox.
    pub text: String,
    pub checked: bool,
}

/// Parses a task list line: `- [ ] text`, `* [x] text`, `1. [X] text`, also inside quotes
/// (`> - [ ] x`). Returns (byte offset of the char inside the brackets, checked, text).
pub fn parse_task_line(line: &str) -> Option<(usize, bool, &str)> {
    let mut i = 0;
    let b = line.as_bytes();
    // Quote markers and indentation.
    loop {
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
        if i < b.len() && b[i] == b'>' {
            i += 1;
            continue;
        }
        break;
    }
    // List marker.
    if i < b.len() && matches!(b[i], b'-' | b'*' | b'+') {
        i += 1;
    } else {
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start || i - start > 9 || i >= b.len() || !matches!(b[i], b'.' | b')') {
            return None;
        }
        i += 1;
    }
    if i >= b.len() || !(b[i] == b' ' || b[i] == b'\t') {
        return None;
    }
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    if i + 3 > b.len() {
        return None;
    }
    if b[i] != b'[' || b[i + 2] != b']' {
        return None;
    }
    let checked = match b[i + 1] {
        b' ' => false,
        b'x' | b'X' => true,
        _ => return None,
    };
    let rest = &line[i + 3..];
    if !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    Some((i + 1, checked, rest.trim().trim_end_matches('\r')))
}

/// All tasks of a note, skipping fenced code blocks.
pub fn extract(text: &str) -> Vec<Task> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    for (n, line) in lines(text).into_iter().enumerate() {
        let t = line.trim_start();
        if let Some(f) = fence {
            if t.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if t.starts_with("```") {
            fence = Some("```");
            continue;
        }
        if t.starts_with("~~~") {
            fence = Some("~~~");
            continue;
        }
        if let Some((_, checked, body)) = parse_task_line(line) {
            out.push(Task {
                line: n,
                text: body.to_string(),
                checked,
            });
        }
    }
    out
}

/// The patch toggling the task at `line` (`[ ]` ↔ `[x]`), or `None` if the line is not a task.
pub fn toggle(text: &str, line: usize) -> Option<Patch> {
    let ls = lines(text);
    let l = *ls.get(line)?;
    let (pos, checked, _) = parse_task_line(l)?;
    let mut s = l.to_string();
    s.replace_range(pos..=pos, if checked { " " } else { "x" });
    Some(Patch {
        from_line: line,
        to_line: line + 1,
        lines: vec![s],
    })
}

/// Toggle with verification (SPEC §8.2): if `line` still holds a task whose text is `expected`,
/// toggle it; otherwise look for the single task with that text and toggle that one.
pub fn toggle_checked(text: &str, line: usize, expected: &str) -> Option<Patch> {
    let tasks = extract(text);
    if tasks.iter().any(|t| t.line == line && t.text == expected) {
        return toggle(text, line);
    }
    let mut same = tasks.iter().filter(|t| t.text == expected);
    match (same.next(), same.next()) {
        (Some(t), None) => toggle(text, t.line),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::apply;

    #[test]
    fn parses_variants() {
        assert_eq!(
            parse_task_line("- [ ] a").map(|t| (t.1, t.2)),
            Some((false, "a"))
        );
        assert_eq!(
            parse_task_line("  * [x] done").map(|t| (t.1, t.2)),
            Some((true, "done"))
        );
        assert_eq!(
            parse_task_line("12. [X] n").map(|t| (t.1, t.2)),
            Some((true, "n"))
        );
        assert_eq!(parse_task_line("> - [ ] q").map(|t| t.2), Some("q"));
        assert_eq!(parse_task_line("- [ ]").map(|t| t.2), Some(""));
        assert!(parse_task_line("- [y] no").is_none());
        assert!(parse_task_line("-[ ] no").is_none());
        assert!(parse_task_line("[ ] no").is_none());
        assert!(parse_task_line("- [ ]x").is_none());
        assert!(parse_task_line("- [").is_none());
    }

    #[test]
    fn extract_skips_code() {
        let t = "- [ ] a\n```\n- [ ] no\n```\n1. [x] b\n";
        let tasks = extract(t);
        assert_eq!(tasks.len(), 2);
        assert_eq!(
            tasks[1],
            Task {
                line: 4,
                text: "b".into(),
                checked: true
            }
        );
    }

    #[test]
    fn toggle_changes_only_the_line() {
        let t = "# T\n- [ ] a\n- [x] b\n";
        let p = toggle(t, 1).unwrap();
        assert_eq!(apply(t, &p), "# T\n- [x] a\n- [x] b\n");
        assert_eq!(apply(t, &toggle(t, 2).unwrap()), "# T\n- [ ] a\n- [ ] b\n");
        assert!(toggle(t, 0).is_none());
    }

    #[test]
    fn verified_toggle_resolves_by_text() {
        let t = "- [ ] new\n- [ ] a\n";
        // Indexed at line 0 with text "a", but "a" moved to line 1.
        let p = toggle_checked(t, 0, "a").unwrap();
        assert_eq!(p.from_line, 1);
        assert!(toggle_checked(t, 0, "missing").is_none());
    }
}
