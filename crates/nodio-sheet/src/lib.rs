//! nodio-sheet — the formula engine behind nodio's computed Markdown tables (SPEC §8.3–8.6).
//!
//! The crate knows nothing about Markdown files: callers hand it the tables of one note as
//! plain strings ([`TableSource`]) and get back computed, formatted cells ([`EvaluatedTable`]).
//!
//! PUBLIC CONTRACT — `nodio-chart` and `nodio-core` are written against the items in this file.
//! Do not rename or remove them or change their signatures; adding items is fine.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::must_use_candidate
)]

use std::fmt;
use std::sync::OnceLock;

use chrono::{NaiveDateTime, Timelike};

mod eval;
mod format;
mod functions;
mod lexer;
mod literal;
mod markdown;
mod ops;
mod parser;

#[cfg(test)]
mod tests;

use eval::{Computed, Model, Src, resolve};

/// Number locale used to read numbers in cells and to display formatted values (SPEC §8.4, §12 `[sheets]`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Locale {
    /// Decimal mark, default `.`.
    pub decimal: char,
    /// Thousands separator, default `,`. A space and `'` are always accepted as thousands
    /// separators on input, whatever this is.
    pub thousands: char,
}

impl Default for Locale {
    fn default() -> Self {
        Self {
            decimal: '.',
            thousands: ',',
        }
    }
}

/// Error kinds, rendered as `#REF!`, `#NAME?`, … (SPEC §8.4 "Errors").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub enum ErrorKind {
    Ref,
    Name,
    Value,
    Div0,
    Cycle,
    Parse,
    /// Evaluation did not reach this cell within the budget (shown as a muted `…`).
    Pending,
}

impl ErrorKind {
    /// `#REF!`, `#NAME?`, `#VALUE!`, `#DIV/0!`, `#CYCLE!`, `#PARSE!`, `…`.
    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::Ref => "#REF!",
            ErrorKind::Name => "#NAME?",
            ErrorKind::Value => "#VALUE!",
            ErrorKind::Div0 => "#DIV/0!",
            ErrorKind::Cycle => "#CYCLE!",
            ErrorKind::Parse => "#PARSE!",
            ErrorKind::Pending => "…",
        }
    }
}

/// An error value: its kind plus a human explanation for the tooltip
/// (e.g. `unknown column "Amout"`, `syntax error at position 7`).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SheetError {
    pub kind: ErrorKind,
    pub message: String,
}

/// A cell value (SPEC §8.4 "Values").
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum Value {
    Blank,
    Number(f64),
    Text(String),
    Bool(bool),
    /// A date (time 00:00 when the source had no time part).
    Date(chrono::NaiveDateTime),
    Error(SheetError),
}

impl Value {
    /// Numeric view used by charts: numbers as-is, booleans 1/0, dates as days since
    /// 1970-01-01 (fractional for times); `None` for blank, text and errors.
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Value::Date(d) => Some(eval::days_between(crate::eval::epoch(), *d)),
            Value::Blank | Value::Text(_) | Value::Error(_) => None,
        }
    }

    pub fn is_blank(&self) -> bool {
        matches!(self, Value::Blank)
    }
}

impl fmt::Display for Value {
    /// Unformatted display (as [`format_value`] with no pattern and the default locale).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format_value(self, None, &Locale::default()))
    }
}

/// One GFM table of a note, as written in the source.
#[derive(Debug, Clone, Default)]
pub struct TableSource {
    /// `id` from the `<!-- nodio:table id=… -->` directive, if any.
    pub id: Option<String>,
    /// Header cell texts (Markdown inline formatting may still be present).
    pub headers: Vec<String>,
    /// Data rows (every row after the delimiter row), each cell's trimmed source text,
    /// e.g. `"1200"`, `"**12**"`, `"=SUM([Amount])"`, `"[x]"`. Rows may be shorter than the
    /// header (missing cells are blank).
    pub rows: Vec<Vec<String>>,
    /// Column formats from the directive's `format` attribute: `(column header, pattern)`.
    /// See [`parse_format_attr`].
    pub formats: Vec<(String, String)>,
}

/// A computed cell.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Cell {
    /// Source text as given in [`TableSource::rows`].
    pub raw: String,
    /// `Some(formula without the leading '=')` when the cell is a formula.
    pub formula: Option<String>,
    /// Computed value (for non-formula cells: the parsed literal, see [`parse_cell`]).
    pub value: Value,
    /// Display text: formula results formatted with the column format (or the default
    /// formatting rules of SPEC §8.5); non-formula cells with a column format are formatted
    /// too when numeric/date, otherwise `display == raw`.
    pub display: String,
    /// For the `bar` format: the fraction 0..=1 to draw as a progress bar (display holds the percent).
    pub bar: Option<f64>,
    /// For `=SPARK(…)` cells: the numeric series to draw as a sparkline.
    pub spark: Option<Vec<f64>>,
}

/// A table after evaluation.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct EvaluatedTable {
    /// Resolved name: the directive `id`, else `table1`, `table2`, … by order in the note.
    pub id: String,
    /// Header texts with inline Markdown stripped and trimmed.
    pub headers: Vec<String>,
    /// Data rows, every row padded to `headers.len()` cells.
    pub rows: Vec<Vec<Cell>>,
    /// Index of the first summary row (SPEC §8.4 "Summary rows"); `rows.len()` if none.
    pub summary_start: usize,
    /// Column patterns, aligned with `headers` (`None` = automatic).
    pub formats: Vec<Option<String>>,
}

impl EvaluatedTable {
    /// Column index by header name (case-insensitive, trimmed).
    pub fn column(&self, name: &str) -> Option<usize> {
        let name = name.trim().to_lowercase();
        self.headers
            .iter()
            .position(|h| h.trim().to_lowercase() == name)
    }

    /// Data rows excluding summary rows.
    pub fn data_rows(&self) -> &[Vec<Cell>] {
        &self.rows[..self.summary_start]
    }
}

/// Describes a built-in function, for editor autocomplete (SPEC §6 "Formula assistance").
#[derive(Debug, Clone, serde::Serialize)]
pub struct FunctionInfo {
    pub name: &'static str,
    /// e.g. `SUMIF(range, criterion[, sum_range])`
    pub signature: &'static str,
    /// One line of help.
    pub help: &'static str,
}

/// All functions of SPEC §8.4 (plus `SPARK`), sorted by name.
pub fn functions() -> &'static [FunctionInfo] {
    &functions::FUNCTIONS
}

/// All tables of one note, evaluated together (formulas may reference other tables of the
/// note by `id` or `tableN`).
pub struct Workbook {
    model: Model,
    /// Fixed clock for `TODAY()` / `NOW()` (see [`Workbook::with_now`]).
    now: Option<NaiveDateTime>,
    /// Values computed for [`Workbook::eval_formula`].
    cache: OnceLock<Computed>,
}

impl Workbook {
    pub fn new(tables: Vec<TableSource>, locale: Locale) -> Self {
        Workbook {
            model: Model::new(tables, locale),
            now: None,
            cache: OnceLock::new(),
        }
    }

    /// Use a fixed date-time for `TODAY()` / `NOW()` instead of the local clock (tests,
    /// reproducible exports).
    #[must_use]
    pub fn with_now(mut self, now: NaiveDateTime) -> Self {
        self.now = Some(now);
        self.cache = OnceLock::new();
        self
    }

    fn now(&self) -> NaiveDateTime {
        self.now.unwrap_or_else(|| {
            let now = chrono::Local::now().naive_local();
            now.with_nanosecond(0).unwrap_or(now)
        })
    }

    fn computed(&self) -> &Computed {
        self.cache.get_or_init(|| self.model.compute(self.now()))
    }

    /// Evaluate every table (dependency graph across tables, cycle detection →
    /// `#CYCLE!`, limits of 10,000 cells per table / 50,000 per note → excess cells `#REF!`).
    /// `TODAY()` / `NOW()` use the local time at the call.
    pub fn evaluate(&self) -> Vec<EvaluatedTable> {
        let fresh;
        let computed = if self.now.is_some() {
            self.computed()
        } else {
            fresh = self.model.compute(self.now());
            &fresh
        };
        self.model
            .tables
            .iter()
            .enumerate()
            .map(|(t, table)| self.output_table(t, table, computed))
            .collect()
    }

    fn output_table(&self, t: usize, table: &eval::Table, computed: &Computed) -> EvaluatedTable {
        let locale = &self.model.locale;
        let mut rows = Vec::with_capacity(table.nrows);
        for r in 0..table.nrows {
            let mut row = Vec::with_capacity(table.ncols);
            for c in 0..table.ncols {
                let i = r * table.ncols + c;
                let raw = table.raws[i].clone();
                let value = computed.values[t][i].clone();
                let pattern = table.formats[c].as_deref();
                let (is_formula, progress) = match &table.cells[i] {
                    Src::Formula(f) => (
                        true,
                        matches!(f, Ok(parser::Expr::Call(n, _)) if n == "PROGRESS"),
                    ),
                    Src::Excess(_) => (true, false),
                    Src::Literal(_) => (false, false),
                };
                let numeric = matches!(value, Value::Number(_) | Value::Date(_));
                let display = if is_formula {
                    let pattern = pattern.or(if progress { Some("0%") } else { None });
                    format_value(&value, pattern, locale)
                } else if pattern.is_some() && numeric {
                    format_value(&value, pattern, locale)
                } else {
                    raw.clone()
                };
                let bar = match &value {
                    Value::Number(n) if format::is_bar(pattern) => Some(n.clamp(0.0, 1.0)),
                    _ => None,
                };
                let formula = raw.trim_start().strip_prefix('=').map(str::to_string);
                let spark = computed.sparks.get(&(t, i)).cloned();
                row.push(Cell {
                    raw,
                    formula,
                    value,
                    display,
                    bar,
                    spark,
                });
            }
            rows.push(row);
        }
        EvaluatedTable {
            id: table.id.clone(),
            headers: table.headers.clone(),
            rows,
            summary_start: table.summary_start,
            formats: table.formats.clone(),
        }
    }

    /// Evaluate an ad-hoc formula (with or without the leading `=`) in the scope of the note's
    /// tables: used for inline formulas in prose (`` `=SUM(expenses![Amount])` ``), the editor's
    /// ghost value and MCP `eval_formula`. `table` is the index of the table whose columns
    /// unqualified references resolve against (`None`: unqualified references are `#REF!`),
    /// `row` the 0-based data row for `[@Col]` / `@B` references.
    pub fn eval_formula(&self, formula: &str, table: Option<usize>, row: Option<usize>) -> Value {
        match self.model.parse_formula(formula) {
            Ok(expr) => self.eval_expr(&expr, table, row),
            Err(e) => Value::Error(e),
        }
    }

    fn eval_expr(&self, expr: &parser::Expr, table: Option<usize>, row: Option<usize>) -> Value {
        let computed = self.computed();
        let mut ctx = eval::Ctx::new(&self.model, &computed.values, table, row, self.now());
        ctx.eval_top(expr)
    }

    /// Like [`Workbook::eval_formula`] but returns the display text, formatted with the column
    /// format when the formula refers to exactly one column (SPEC §8.6 "Inline formulas").
    pub fn eval_formula_display(
        &self,
        formula: &str,
        table: Option<usize>,
        row: Option<usize>,
    ) -> String {
        let locale = &self.model.locale;
        let expr = match self.model.parse_formula(formula) {
            Ok(expr) => expr,
            Err(e) => return e.kind.code().to_string(),
        };
        let value = self.eval_expr(&expr, table, row);
        let call = match &expr {
            parser::Expr::Call(name, args) => Some((name.to_ascii_uppercase(), args)),
            _ => None,
        };
        // The column whose format the result takes: the only column referred to — for
        // `SUMIF` / `AVGIF` the summed one, for `LOOKUP` the result one. Counts are plain
        // numbers, never in a column's unit.
        let counts = call.as_ref().is_some_and(|(n, _)| {
            matches!(
                n.as_str(),
                "COUNT" | "COUNTA" | "COUNTBLANK" | "COUNTIF" | "CHECKED"
            )
        });
        let source = match &call {
            Some((n, args))
                if matches!(n.as_str(), "SUMIF" | "AVGIF" | "LOOKUP") && args.len() == 3 =>
            {
                &args[2]
            }
            _ => &expr,
        };
        let mut columns: Vec<(usize, usize)> = Vec::new();
        source.for_each_ref(&mut |r| {
            if let Ok(rect) = resolve(&self.model, r, table, row) {
                columns.extend((rect.c0..=rect.c1).map(|c| (rect.table, c)));
            }
        });
        columns.sort_unstable();
        columns.dedup();
        let pattern = match columns.as_slice() {
            [(t, c)] if !counts => self.model.tables[*t].formats[*c].as_deref(),
            _ => None,
        };
        let progress = call.as_ref().is_some_and(|(n, _)| n == "PROGRESS");
        let pattern = pattern.or(if progress { Some("0%") } else { None });
        format_value(&value, pattern, locale)
    }
}

/// Parse a literal cell (SPEC §8.4 "Values"): strip inline Markdown, then number (locale,
/// currency, `%`), boolean (`[x]`, `true`, `yes`, `✓`, `[ ]`, `false`, `no`), ISO date /
/// date-time, blank, else text.
pub fn parse_cell(text: &str, locale: &Locale) -> Value {
    literal::parse_cell(text, locale)
}

/// Format a value with a display pattern (SPEC §8.5): `0`, `0.00`, `#`, `0%`, `0.0%`,
/// prefix/suffix (`0.00 €`, `$0`, `0 km`), `date:YYYY-MM-DD`, `date:D MMM YYYY`, `bar`.
/// `None` → automatic: integers as-is, other numbers with up to 4 decimals trimmed, booleans
/// `TRUE`/`FALSE`, dates `YYYY-MM-DD` (`YYYY-MM-DD HH:MM` with a time), errors their code.
pub fn format_value(value: &Value, pattern: Option<&str>, locale: &Locale) -> String {
    format::format_value(value, pattern, locale)
}

/// Parse a directive `format` attribute: `"Amount: 0.00 €; Share: 0%"` →
/// `[("Amount", "0.00 €"), ("Share", "0%")]`.
pub fn parse_format_attr(attr: &str) -> Vec<(String, String)> {
    format::parse_format_attr(attr)
}

/// Excel-style criterion match used by `COUNTIF` / `SUMIF` / `AVGIF` and chart `filter:`:
/// `">100"`, `"<=5"`, `"<>Food"`, `"Food"` (case-insensitive equality), `TRUE`.
pub fn matches_criterion(value: &Value, criterion: &str, locale: &Locale) -> bool {
    ops::matches_criterion(value, criterion, locale)
}
