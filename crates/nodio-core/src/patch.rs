//! Line-based text patches sent to the UI and applied as `CodeMirror` transactions (SPEC §11.1).

use serde::{Deserialize, Serialize};

/// Replace lines `[from_line, to_line)` (0-based) with `lines`. `from_line == to_line` inserts
/// before `from_line`, or appends when it equals the number of lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Patch {
    pub from_line: usize,
    pub to_line: usize,
    pub lines: Vec<String>,
}

/// The lines of a text, as the UI (`CodeMirror`) counts them: split on `\n`; a trailing newline
/// gives a final empty line. `\r` stays part of the line.
pub fn lines(text: &str) -> Vec<&str> {
    text.split('\n').collect()
}

/// Applies a patch to a text (used for files that aren't open and in tests).
pub fn apply(text: &str, patch: &Patch) -> String {
    let mut ls: Vec<String> = lines(text).into_iter().map(str::to_string).collect();
    let from = patch.from_line.min(ls.len());
    let to = patch.to_line.clamp(from, ls.len());
    ls.splice(from..to, patch.lines.iter().cloned());
    ls.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_insert_delete() {
        let t = "a\nb\nc\n";
        assert_eq!(
            apply(
                t,
                &Patch {
                    from_line: 1,
                    to_line: 2,
                    lines: vec!["B".into()]
                }
            ),
            "a\nB\nc\n"
        );
        assert_eq!(
            apply(
                t,
                &Patch {
                    from_line: 1,
                    to_line: 1,
                    lines: vec!["x".into()]
                }
            ),
            "a\nx\nb\nc\n"
        );
        assert_eq!(
            apply(
                t,
                &Patch {
                    from_line: 0,
                    to_line: 2,
                    lines: vec![]
                }
            ),
            "c\n"
        );
        assert_eq!(
            apply(
                "a",
                &Patch {
                    from_line: 1,
                    to_line: 1,
                    lines: vec!["z".into()]
                }
            ),
            "a\nz"
        );
    }
}
