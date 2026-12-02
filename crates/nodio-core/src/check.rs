//! Checks a note's computed parts the way the preview evaluates them (for agents, SPEC §4.6):
//! every table formula, inline `` `=…` `` formula, column format and ` ```chart ` block, with
//! the problems an author has to fix — formula errors with their cell, unknown columns in a
//! `format`, duplicate table ids, charts that don't render.

use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use serde::Serialize;

use nodio_sheet::{ErrorKind, Locale, Value};

use crate::markdown::{parser_options, render_chart};
use crate::tables::{Sheets, column_letter};

/// One thing to fix. `line` is 1-based.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub line: usize,
    /// `formula`, `inline_formula`, `chart`, `format` or `table_id`.
    pub kind: &'static str,
    /// Where: e.g. `budget!D3 (column "Diff", data row 3)`.
    pub location: String,
    /// The formula / chart body / format concerned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What is wrong, e.g. `#REF! unknown column "Amout"`.
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TableSummary {
    pub id: String,
    /// 1-based line of the header row.
    pub line: usize,
    pub columns: Vec<String>,
    pub data_rows: usize,
    pub summary_rows: usize,
    pub formulas: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChartSummary {
    /// 1-based line of the ```` ```chart ```` fence.
    pub line: usize,
    pub ok: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    /// No problems.
    pub ok: bool,
    pub tables: Vec<TableSummary>,
    pub charts: Vec<ChartSummary>,
    pub inline_formulas: usize,
    pub problems: Vec<Problem>,
}

impl Report {
    /// One line for a tool result, e.g. `2 tables, 1 chart, 3 inline formulas — no problems`.
    pub fn summary(&self) -> String {
        let n =
            |k: usize, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
        let parts = [
            n(self.tables.len(), "table", "tables"),
            n(self.charts.len(), "chart", "charts"),
            n(self.inline_formulas, "inline formula", "inline formulas"),
        ];
        let verdict = match self.problems.len() {
            0 => "no problems".to_string(),
            k => n(k, "problem", "problems"),
        };
        format!("{} — {verdict}", parts.join(", "))
    }
}

fn error_text(v: &Value) -> Option<String> {
    match v {
        Value::Error(e) if e.kind != ErrorKind::Pending => Some(if e.message.is_empty() {
            e.kind.code().to_string()
        } else {
            format!("{} {}", e.kind.code(), e.message)
        }),
        _ => None,
    }
}

/// Checks `text` as nodio would render it with `locale`.
pub fn check(text: &str, locale: &Locale) -> Report {
    let sheets = Sheets::analyze(text, locale);
    let mut problems = Vec::new();
    let mut tables = Vec::new();

    for b in &sheets.blocks {
        let t = &sheets.tables[b.index];
        let mut formulas = 0;
        for (r, row) in t.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let Some(formula) = &cell.formula else {
                    continue;
                };
                formulas += 1;
                if let Some(error) = error_text(&cell.value) {
                    let header = t.headers.get(c).map(String::as_str).unwrap_or("");
                    problems.push(Problem {
                        line: b.start_line + 3 + r,
                        kind: "formula",
                        location: format!(
                            "{}!{}{} (column \"{header}\", {} row {})",
                            t.id,
                            column_letter(c),
                            r + 1,
                            if r >= t.summary_start {
                                "summary"
                            } else {
                                "data"
                            },
                            r + 1
                        ),
                        source: Some(format!("={formula}")),
                        error,
                    });
                }
            }
        }
        if let Some(d) = &b.directive {
            if let Some(format) = d.get("format") {
                for part in format.split(';') {
                    let Some((name, _)) = part.split_once(':') else {
                        continue;
                    };
                    let name = name.trim();
                    if !name.is_empty() && t.column(name).is_none() {
                        problems.push(Problem {
                            line: d.line + 1,
                            kind: "format",
                            location: format!("table {}", t.id),
                            source: Some(part.trim().to_string()),
                            error: format!(
                                "unknown column \"{name}\" (columns: {})",
                                t.headers.join(", ")
                            ),
                        });
                    }
                }
            }
            if let Some(id) = b.id()
                && sheets.blocks.iter().filter(|o| o.id() == Some(id)).count() > 1
                && sheets
                    .blocks
                    .iter()
                    .find(|o| o.id() == Some(id))
                    .map(|o| o.index)
                    == Some(b.index)
            {
                problems.push(Problem {
                    line: d.line + 1,
                    kind: "table_id",
                    location: format!("table {id}"),
                    source: None,
                    error: format!("the id \"{id}\" is used by more than one table in this note"),
                });
            }
        }
        tables.push(TableSummary {
            id: t.id.clone(),
            line: b.start_line + 1,
            columns: t.headers.clone(),
            data_rows: t.summary_start,
            summary_rows: t.rows.len() - t.summary_start,
            formulas,
        });
    }

    // Charts and inline formulas, found the way the renderer finds them.
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |off: usize| line_starts.partition_point(|&s| s <= off) - 1;
    let mut charts = Vec::new();
    let mut inline_formulas = 0;
    let mut in_table = 0usize;
    let mut events = Parser::new_ext(text, parser_options()).into_offset_iter();
    while let Some((event, range)) = events.next() {
        match event {
            Event::Start(Tag::Table(_)) => in_table += 1,
            Event::End(TagEnd::Table) => in_table = in_table.saturating_sub(1),
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if info
                    .split_whitespace()
                    .next()
                    .is_some_and(|i| i.eq_ignore_ascii_case("chart")) =>
            {
                let line = line_of(range.start);
                let mut body = String::new();
                for (e, _) in events.by_ref() {
                    match e {
                        Event::Text(t) => body.push_str(&t),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                let result = render_chart(&body, line, &sheets, locale);
                if let Err(e) = &result {
                    problems.push(Problem {
                        line: line + 1,
                        kind: "chart",
                        location: format!("chart on line {}", line + 1),
                        source: Some(body.trim_end().to_string()),
                        error: e.0.clone(),
                    });
                }
                charts.push(ChartSummary {
                    line: line + 1,
                    ok: result.is_ok(),
                });
            }
            Event::Code(code) if in_table == 0 => {
                let Some(formula) = code.trim().strip_prefix('=') else {
                    continue;
                };
                inline_formulas += 1;
                let value = sheets.workbook.eval_formula(formula, None, None);
                if let Some(error) = error_text(&value) {
                    let line = line_of(range.start) + 1;
                    problems.push(Problem {
                        line,
                        kind: "inline_formula",
                        location: format!("inline formula on line {line}"),
                        source: Some(format!("={formula}")),
                        error,
                    });
                }
            }
            _ => {}
        }
    }

    problems.sort_by_key(|p| p.line);
    Report {
        ok: problems.is_empty(),
        tables,
        charts,
        inline_formulas,
        problems,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Report {
        check(text, &Locale::default())
    }

    #[test]
    fn a_clean_note_has_no_problems() {
        let r = run(
            "# T\n\n<!-- nodio:table id=t format=\"Amount: 0.00 €\" -->\n| Item | Amount |\n|---|---:|\n| a | 2 |\n| b | 3 |\n| Total | =SUM([Amount]) |\n\nAll: `=SUM(t![Amount])`.\n\n```chart\ntype: bar\ndata: t\nx: Item\ny: Amount\n```\n",
        );
        assert!(r.ok, "{:?}", r.problems);
        assert_eq!(r.tables.len(), 1);
        assert_eq!(r.tables[0].id, "t");
        assert_eq!(r.tables[0].line, 4);
        assert_eq!(
            (
                r.tables[0].data_rows,
                r.tables[0].summary_rows,
                r.tables[0].formulas
            ),
            (2, 1, 1)
        );
        assert_eq!(r.charts, vec![ChartSummary { line: 12, ok: true }]);
        assert_eq!(r.inline_formulas, 1);
        assert_eq!(
            r.summary(),
            "1 table, 1 chart, 1 inline formula — no problems"
        );
    }

    #[test]
    fn reports_formula_errors_with_their_cell_and_line() {
        let r = run(
            "| Item | Amount | Share |\n|---|---|---|\n| a | 2 | =[@Amount]/[Amout] |\n| b | 3 | =FOO(1) |\n",
        );
        assert!(!r.ok);
        assert_eq!(r.problems.len(), 2);
        let p = &r.problems[0];
        assert_eq!((p.line, p.kind), (3, "formula"));
        assert_eq!(p.location, "table1!C1 (column \"Share\", data row 1)");
        assert_eq!(p.source.as_deref(), Some("=[@Amount]/[Amout]"));
        assert!(p.error.starts_with("#REF!"), "{}", p.error);
        assert_eq!(r.problems[1].line, 4);
        assert!(
            r.problems[1].error.starts_with("#NAME?"),
            "{}",
            r.problems[1].error
        );
    }

    #[test]
    fn reports_bad_charts_inline_formulas_formats_and_ids() {
        let r = run(
            "<!-- nodio:table id=t format=\"Amt: 0\" -->\n| A | B |\n|---|---|\n| x | 1 |\n\n<!-- nodio:table id=t -->\n| A | B |\n|---|---|\n| y | 2 |\n\n`=SUM(nope![B])` and `=1/0`\n\n```chart\ndata: t\ny: Missing\n```\n\n```chart\ntype: radar\n```\n",
        );
        let kinds: Vec<_> = r.problems.iter().map(|p| (p.line, p.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                (1, "format"),
                (1, "table_id"),
                (11, "inline_formula"),
                (11, "inline_formula"),
                (13, "chart"),
                (18, "chart")
            ]
        );
        assert!(r.problems[0].error.contains("unknown column \"Amt\""));
        assert!(
            r.problems[4].error.contains("Missing"),
            "{}",
            r.problems[4].error
        );
        assert!(r.problems[5].error.contains("unknown chart type"));
        assert_eq!(r.charts.iter().filter(|c| !c.ok).count(), 2);
    }

    #[test]
    fn formulas_in_code_blocks_and_table_cells_are_not_inline_formulas() {
        let r = run("```\n`=FOO()`\n```\n\n| A | B |\n|---|---|\n| `=x` | 1 |\n");
        assert_eq!(r.inline_formulas, 0);
        assert!(r.ok);
    }
}
