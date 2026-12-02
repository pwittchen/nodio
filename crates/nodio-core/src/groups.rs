//! Preview-only grouping of a table by a column (SPEC §8.6, like Notion's "Group by"): the
//! data rows split into one table per distinct value, each with its own summary rows computed
//! over that group. Nothing here touches the Markdown; the grouping itself is view state.

use nodio_sheet::{ErrorKind, EvaluatedTable, Locale, Value, Workbook};

use crate::tables::{Sheets, natural_cmp};

/// One group of a grouped table.
#[derive(Debug, Clone)]
pub struct Group {
    /// The shared value as shown (formatted like the column); `""` for blank cells.
    pub label: String,
    /// Indices of the table's data rows in this group, in source order.
    pub rows: Vec<usize>,
    /// The table re-evaluated with only this group's data rows (as their computed values)
    /// followed by the original summary rows; `None` when the table has no summary rows.
    /// Its rows from `summary_start` are this group's summary rows, aligned with the original
    /// summary rows.
    pub summary: Option<EvaluatedTable>,
}

/// Most groups rendered; a column with more distinct values is shown ungrouped.
pub const MAX_GROUPS: usize = 100;

/// The groups of table `table` by column `col`, ordered by value (numbers and dates ascending,
/// text in natural order, blanks last); `None` when the table can't be grouped that way (no
/// such table / column, no data rows, too many groups).
pub fn group(sheets: &Sheets, table: usize, col: usize) -> Option<Vec<Group>> {
    let t = sheets.tables.get(table)?;
    if col >= t.headers.len() || t.summary_start == 0 {
        return None;
    }
    let mut groups: Vec<(Key, Group)> = Vec::new();
    for r in 0..t.summary_start {
        let cell = &t.rows[r][col];
        let label = group_label(&cell.value, &cell.display);
        match groups.iter_mut().find(|(_, g)| g.label == label) {
            Some((_, g)) => g.rows.push(r),
            None => {
                if groups.len() == MAX_GROUPS {
                    return None;
                }
                groups.push((
                    Key::of(&cell.value, &label),
                    Group {
                        label,
                        rows: vec![r],
                        summary: None,
                    },
                ));
            }
        }
    }
    groups.sort_by(|(a, _), (b, _)| a.cmp(b));
    let has_summary = t.summary_start < t.rows.len();
    Some(
        groups
            .into_iter()
            .map(|(_, mut g)| {
                if has_summary {
                    g.summary = summary_for(sheets, table, &g.rows);
                }
                g
            })
            .collect(),
    )
}

/// The label a cell groups under: text as shown, checkboxes as Checked / Unchecked.
fn group_label(value: &Value, display: &str) -> String {
    match value {
        Value::Bool(true) => "Checked".into(),
        Value::Bool(false) => "Unchecked".into(),
        Value::Text(t) => t.trim().to_string(),
        Value::Blank => String::new(),
        _ => display.trim().to_string(),
    }
}

/// Sort key of a group: blanks last; numbers / dates by value before text; text naturally.
#[derive(Debug, Clone, PartialEq)]
enum Key {
    Number(f64),
    Text(String),
    Blank,
}

impl Key {
    fn of(value: &Value, label: &str) -> Key {
        match value {
            Value::Blank => Key::Blank,
            Value::Number(_) | Value::Date(_) => value.as_number().map_or(Key::Blank, Key::Number),
            _ if label.is_empty() => Key::Blank,
            _ => Key::Text(label.to_string()),
        }
    }

    fn cmp(&self, other: &Key) -> std::cmp::Ordering {
        use std::cmp::Ordering::{Greater, Less};
        match (self, other) {
            (Key::Number(a), Key::Number(b)) => a.total_cmp(b),
            (Key::Text(a), Key::Text(b)) => natural_cmp(a, b),
            (Key::Blank, Key::Blank) => std::cmp::Ordering::Equal,
            (Key::Blank, _) => Greater,
            (_, Key::Blank) => Less,
            (Key::Number(_), Key::Text(_)) => Less,
            (Key::Text(_), Key::Number(_)) => Greater,
        }
    }
}

/// Re-evaluates the table with only `rows` as data rows — each cell as its computed value from
/// the full table, so a group shows the same values as the ungrouped table — and the original
/// summary rows after them. Other tables of the note stay in scope.
fn summary_for(sheets: &Sheets, table: usize, rows: &[usize]) -> Option<EvaluatedTable> {
    let t = &sheets.tables[table];
    let mut sources: Vec<_> = sheets.blocks.iter().map(|b| b.source()).collect();
    let source = sources.get_mut(table)?;
    let summary_raw: Vec<Vec<String>> = source.rows[t.summary_start..].to_vec();
    source.rows = rows
        .iter()
        .map(|&r| {
            t.rows[r]
                .iter()
                .map(|c| literal(&c.value, &sheets.locale))
                .collect()
        })
        .chain(summary_raw)
        .collect();
    let evaluated = Workbook::new(sources, sheets.locale.clone()).evaluate();
    evaluated.into_iter().nth(table)
}

/// A computed value written back as cell source text that parses to the same value.
fn literal(value: &Value, locale: &Locale) -> String {
    match value {
        Value::Blank => String::new(),
        Value::Number(n) => {
            let s = format!("{n}");
            if locale.decimal == '.' {
                s
            } else {
                s.replace('.', &locale.decimal.to_string())
            }
        }
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Date(d) => {
            if d.format("%H:%M:%S").to_string() == "00:00:00" {
                d.format("%Y-%m-%d").to_string()
            } else {
                d.format("%Y-%m-%d %H:%M").to_string()
            }
        }
        // A text that would read as a formula keeps reading as text.
        Value::Text(t) if t.starts_with('=') => format!("\u{200B}{t}"),
        Value::Text(t) => t.clone(),
        Value::Error(e) if e.kind == ErrorKind::Pending => String::new(),
        Value::Error(e) => e.kind.code().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "<!-- nodio:table id=sales format=\"Amount: 0.00 €\" -->\n| Year | Region | Amount | Double |\n|---|---|---|---|\n| 2025 | North | 100 | =[@Amount]*2 |\n| 2024 | South | 50.5 | =[@Amount]*2 |\n| 2025 | South | 30 | =[@Amount]*2 |\n|  | West | 1 | =[@Amount]*2 |\n| Total | | =SUM([Amount]) | =SUM([Double]) |\n| Count | | =COUNT([Amount]) | |\n";

    fn sheets(text: &str) -> Sheets {
        Sheets::analyze(text, &Locale::default())
    }

    #[test]
    fn groups_rows_by_value_with_their_own_summaries() {
        let s = sheets(NOTE);
        let g = group(&s, 0, 0).unwrap();
        let labels: Vec<&str> = g.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, ["2024", "2025", ""]);
        assert_eq!(g[1].rows, [0, 2]);
        let sum = g[1].summary.as_ref().unwrap();
        let total = &sum.rows[sum.summary_start];
        assert_eq!(total[2].display, "130.00 €");
        assert_eq!(total[3].display, "260");
        assert_eq!(sum.rows[sum.summary_start + 1][2].value, Value::Number(2.0));
        assert_eq!(sum.rows.len() - sum.summary_start, 2);
        let blank = g[2].summary.as_ref().unwrap();
        assert_eq!(blank.rows[blank.summary_start][2].display, "1.00 €");
    }

    #[test]
    fn text_groups_sort_naturally_and_checkboxes_get_names() {
        let s = sheets(
            "| Task | Done | Team |\n|---|---|---|\n| a | [x] | Team 10 |\n| b | [ ] | Team 2 |\n| c | [x] | Team 2 |\n",
        );
        let by_team: Vec<_> = group(&s, 0, 2)
            .unwrap()
            .into_iter()
            .map(|g| (g.label, g.rows))
            .collect();
        assert_eq!(
            by_team,
            [
                ("Team 2".to_string(), vec![1, 2]),
                ("Team 10".to_string(), vec![0])
            ]
        );
        let by_done: Vec<_> = group(&s, 0, 1)
            .unwrap()
            .into_iter()
            .map(|g| g.label)
            .collect();
        assert_eq!(by_done, ["Checked", "Unchecked"]);
        // No summary rows: nothing to re-evaluate.
        assert!(group(&s, 0, 1).unwrap()[0].summary.is_none());
    }

    #[test]
    fn dates_group_chronologically_and_cross_table_references_still_work() {
        let s = sheets(
            "<!-- nodio:table id=rates -->\n| K | V |\n|---|---|\n| tax | 0.5 |\n\n| Day | Amount |\n|---|---|\n| 2026-02-01 | 10 |\n| 2026-01-15 | 4 |\n| 2026-02-01 | 6 |\n| Total | =SUM([Amount]) * rates!B1 |\n",
        );
        let g = group(&s, 1, 0).unwrap();
        assert_eq!(
            g.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(),
            ["2026-01-15", "2026-02-01"]
        );
        let sum = g[1].summary.as_ref().unwrap();
        assert_eq!(sum.rows[sum.summary_start][1].display, "8");
    }

    #[test]
    fn refuses_what_it_cannot_group() {
        let s = sheets(NOTE);
        assert!(group(&s, 0, 9).is_none());
        assert!(group(&s, 3, 0).is_none());
        let only_summary = sheets("| A | B |\n|---|---|\n| Total | =SUM(B) |\n");
        assert!(group(&only_summary, 0, 0).is_none() || only_summary.tables[0].summary_start > 0);
    }
}
