//! GFM tables as text: finding them, the `<!-- nodio:table … -->` directive, alignment and the
//! table actions of the preview / palette (SPEC §6 table editing, §8.3, §8.6).
//!
//! Every action returns a [`Patch`] that touches only the lines of the table, its directive and
//! (for charts) the inserted block, so the rest of the file stays byte for byte.

use nodio_sheet::{EvaluatedTable, Locale, TableSource, Value, Workbook};
use pulldown_cmark::{Event, Options, Parser, Tag};
use serde::{Deserialize, Serialize};
use unicode_width::UnicodeWidthStr;

use crate::patch::{Patch, lines};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

/// The `<!-- nodio:table … -->` comment above a table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Directive {
    /// 0-based line of the comment.
    pub line: usize,
    /// Attributes in source order (unknown ones preserved).
    pub attrs: Vec<(String, String)>,
}

impl Directive {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, key: &str, value: Option<String>) {
        match (self.attrs.iter().position(|(k, _)| k == key), value) {
            (Some(i), Some(v)) => self.attrs[i].1 = v,
            (Some(i), None) => {
                self.attrs.remove(i);
            }
            (None, Some(v)) => {
                // `id` always first.
                if key == "id" {
                    self.attrs.insert(0, (key.into(), v));
                } else {
                    self.attrs.push((key.into(), v));
                }
            }
            (None, None) => {}
        }
    }
}

/// Parses `<!-- nodio:table id=x format="A: 0; B: 0%" -->` (line already stripped of any
/// quote prefix). Returns the attributes or `None` if the line isn't a nodio table directive.
pub fn parse_directive(line: &str) -> Option<Vec<(String, String)>> {
    let body = line
        .trim()
        .strip_prefix("<!--")?
        .strip_suffix("-->")?
        .trim();
    let rest = body.strip_prefix("nodio:table")?;
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    let mut attrs = Vec::new();
    let mut chars = rest.trim().chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let key: String =
            std::iter::from_fn(|| chars.next_if(|c| !c.is_whitespace() && *c != '=')).collect();
        if key.is_empty() {
            break;
        }
        let mut value = String::new();
        if chars.next_if_eq(&'=').is_some() {
            if let Some(q) = chars.next_if(|c| *c == '"' || *c == '\'') {
                for c in chars.by_ref() {
                    if c == q {
                        break;
                    }
                    value.push(c);
                }
            } else {
                value = std::iter::from_fn(|| chars.next_if(|c| !c.is_whitespace())).collect();
            }
        }
        attrs.push((key, value));
    }
    Some(attrs)
}

/// Named colors a dropdown option can have (SPEC §8.3): theme tokens `tag-<name>`.
pub const OPTION_COLORS: [&str; 9] = [
    "gray", "brown", "orange", "yellow", "green", "blue", "purple", "pink", "red",
];

/// One option of a dropdown column: `Done` or `Done=green`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ColumnOption {
    pub name: String,
    /// One of [`OPTION_COLORS`]; `None` = by the option's position.
    pub color: Option<String>,
}

impl ColumnOption {
    /// `Done=green` → name and color (a known color name only, case-insensitive); anything
    /// else is all name.
    pub fn parse(s: &str) -> ColumnOption {
        let s = s.trim();
        if let Some((name, color)) = s.rsplit_once('=') {
            let color = color.trim().to_lowercase();
            if !name.trim().is_empty() && OPTION_COLORS.contains(&color.as_str()) {
                return ColumnOption {
                    name: name.trim().to_string(),
                    color: Some(color),
                };
            }
        }
        ColumnOption {
            name: s.to_string(),
            color: None,
        }
    }

    fn write(&self) -> String {
        match &self.color {
            Some(c) => format!("{}={c}", self.name),
            None => self.name.clone(),
        }
    }
}

/// Parses the directive's `options` attribute — `Status: Todo, Doing=blue, Done=green;
/// Priority: Low, High` — into `(column, options)` pairs. A column may have no options yet
/// (`Tags:`).
pub fn parse_options_attr(attr: &str) -> Vec<(String, Vec<ColumnOption>)> {
    let mut out = Vec::new();
    for part in attr.split(';') {
        let Some((name, list)) = part.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let mut options: Vec<ColumnOption> = Vec::new();
        for o in list.split(',').filter(|o| !o.trim().is_empty()) {
            let o = ColumnOption::parse(o);
            if !options.iter().any(|x| x.name == o.name) {
                options.push(o);
            }
        }
        out.push((name.to_string(), options));
    }
    out
}

fn write_options_attr(options: &[(String, Vec<ColumnOption>)]) -> String {
    options
        .iter()
        .map(|(h, o)| {
            if o.is_empty() {
                format!("{h}:")
            } else {
                let list: Vec<String> = o.iter().map(ColumnOption::write).collect();
                format!("{h}: {}", list.join(", "))
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// An option as it can be stored in the directive and in a cell: one line, without the
/// characters that separate options (`,` `;`), set their color (`=`) or would end the
/// attribute / comment / cell.
pub fn clean_option(value: &str) -> String {
    let v: String = value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !matches!(c, ',' | ';' | '=' | '"' | '|' | '<' | '>'))
        .collect();
    let mut v = v.split_whitespace().collect::<Vec<_>>().join(" ");
    while v.contains("--") {
        v = v.replace("--", "-");
    }
    v
}

/// Header text as columns are matched against directive keys (inline formatting stripped).
fn header_key(h: &str) -> String {
    crate::notes::strip_inline(h).trim().to_lowercase()
}

/// Writes a directive comment.
pub fn write_directive(attrs: &[(String, String)]) -> String {
    let mut s = String::from("<!-- nodio:table");
    for (k, v) in attrs {
        s.push(' ');
        s.push_str(k);
        if v.is_empty() {
            continue;
        }
        s.push('=');
        if v.chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | ';' | ':' | '=' | '\''))
        {
            let q = if v.contains('"') { '\'' } else { '"' };
            s.push(q);
            s.push_str(v);
            s.push(q);
        } else {
            s.push_str(v);
        }
    }
    s.push_str(" -->");
    s
}

/// A GFM table found in a note.
#[derive(Debug, Clone, PartialEq)]
pub struct TableBlock {
    pub index: usize,
    /// Line of the header row.
    pub start_line: usize,
    /// Line after the last row.
    pub end_line: usize,
    pub directive: Option<Directive>,
    /// Text before the table on every line (blockquote markers / indentation), e.g. `"> "`.
    pub prefix: String,
    pub header: Vec<String>,
    pub aligns: Vec<Align>,
    /// Data rows (raw trimmed cell text), each padded / cut to the header length.
    pub rows: Vec<Vec<String>>,
    /// Per column: the dropdown options from the directive's `options` (SPEC §8.3), if any.
    pub options: Vec<Option<Vec<ColumnOption>>>,
}

impl TableBlock {
    /// First line belonging to the table including its directive.
    pub fn region_start(&self) -> usize {
        self.directive.as_ref().map_or(self.start_line, |d| d.line)
    }

    pub fn id(&self) -> Option<&str> {
        self.directive
            .as_ref()
            .and_then(|d| d.get("id"))
            .filter(|s| !s.is_empty())
    }

    pub fn source(&self) -> TableSource {
        let formats = self
            .directive
            .as_ref()
            .and_then(|d| d.get("format"))
            .map(nodio_sheet::parse_format_attr)
            .unwrap_or_default();
        TableSource {
            id: self.id().map(str::to_string),
            headers: self.header.clone(),
            rows: self.rows.clone(),
            formats,
        }
    }

    /// The table's lines (directive included), aligned when `align` is set.
    pub fn to_lines(&self, align: bool) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(d) = &self.directive {
            out.push(format!("{}{}", self.prefix, write_directive(&d.attrs)));
        }
        let cols = self.header.len();
        let widths: Vec<usize> = (0..cols)
            .map(|c| {
                let w = std::iter::once(&self.header)
                    .chain(self.rows.iter())
                    .map(|r| r.get(c).map_or(0, |s| s.width()))
                    .max()
                    .unwrap_or(0);
                if align { w.max(3) } else { 0 }
            })
            .collect();
        let fmt_row = |cells: &[String]| {
            let mut s = format!("{}|", self.prefix);
            for (c, w) in widths.iter().enumerate() {
                let cell = cells.get(c).map_or("", String::as_str);
                s.push(' ');
                s.push_str(&pad(
                    cell,
                    *w,
                    self.aligns.get(c).copied().unwrap_or(Align::None),
                ));
                s.push_str(" |");
            }
            s
        };
        out.push(fmt_row(&self.header));
        // `| --- | :-: |` — the same layout as the editor's formatter (ui/lib/editor/table.ts).
        let mut delim = format!("{}|", self.prefix);
        for (c, w) in widths.iter().enumerate() {
            let w = (*w).max(3);
            let a = self.aligns.get(c).copied().unwrap_or(Align::None);
            let dashes = match a {
                Align::None => "-".repeat(w),
                Align::Left => format!(":{}", "-".repeat(w - 1)),
                Align::Right => format!("{}:", "-".repeat(w - 1)),
                Align::Center => format!(":{}:", "-".repeat(w - 2)),
            };
            delim.push(' ');
            delim.push_str(&dashes);
            delim.push_str(" |");
        }
        out.push(delim);
        for r in &self.rows {
            out.push(fmt_row(r));
        }
        out
    }

    fn patch(&self, new: &TableBlock, extra_after: &[String]) -> Patch {
        let mut new_lines = new.to_lines(true);
        new_lines.extend(extra_after.iter().cloned());
        Patch {
            from_line: self.region_start(),
            to_line: self.end_line,
            lines: new_lines,
        }
    }
}

fn pad(cell: &str, width: usize, align: Align) -> String {
    let w = cell.width();
    if w >= width {
        return cell.to_string();
    }
    let gap = width - w;
    match align {
        Align::Right => format!("{}{cell}", " ".repeat(gap)),
        Align::Center => format!("{}{cell}{}", " ".repeat(gap / 2), " ".repeat(gap - gap / 2)),
        _ => format!("{cell}{}", " ".repeat(gap)),
    }
}

/// Splits a table row into trimmed cells: leading / trailing pipes optional, `\|` and pipes
/// inside code spans don't split.
pub fn split_row(row: &str) -> Vec<String> {
    let t = row.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_code = 0usize;
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cur.push('\\');
                cur.push('|');
                chars.next();
            }
            '`' => {
                let mut n = 1;
                while chars.next_if_eq(&'`').is_some() {
                    n += 1;
                }
                if in_code == 0 {
                    in_code = n;
                } else if in_code == n {
                    in_code = 0;
                }
                cur.push_str(&"`".repeat(n));
            }
            '|' if in_code == 0 => cells.push(std::mem::take(&mut cur).trim().to_string()),
            _ => cur.push(c),
        }
    }
    let last = cur.trim().to_string();
    if !last.is_empty() || !t.trim_end().ends_with('|') {
        cells.push(last);
    }
    cells
}

fn parse_align(cell: &str) -> Align {
    let c = cell.trim();
    match (c.starts_with(':'), c.ends_with(':') && c.len() > 1) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        _ => Align::None,
    }
}

/// Blockquote markers / indentation in front of a table line.
fn line_prefix(line: &str) -> &str {
    let end = line
        .find(|c: char| !(c == '>' || c == ' ' || c == '\t'))
        .unwrap_or(line.len());
    // Keep `|` out of the prefix even when the row starts right after it.
    &line[..end]
}

/// Finds every GFM table of a note (as pulldown-cmark sees them, so tables in code blocks
/// are ignored), with their directives.
pub fn find_tables(text: &str) -> Vec<TableBlock> {
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |off: usize| line_starts.partition_point(|&s| s <= off) - 1;
    let ls = lines(text);
    let mut out = Vec::new();
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;
    for (ev, range) in Parser::new_ext(text, opts).into_offset_iter() {
        let Event::Start(Tag::Table(aligns)) = ev else {
            continue;
        };
        let start_line = line_of(range.start);
        let mut end_line = line_of(range.end.saturating_sub(1).max(range.start)) + 1;
        // The range may end after the newline of the last row.
        while end_line > start_line + 2 && ls.get(end_line - 1).is_some_and(|l| l.trim().is_empty())
        {
            end_line -= 1;
        }
        let prefix = line_prefix(ls[start_line]).to_string();
        let strip = |l: &str| -> String {
            let p = line_prefix(l);
            l[p.len()..].to_string()
        };
        let header = split_row(&strip(ls[start_line]));
        let cols = header.len();
        let mut aligns: Vec<Align> = aligns
            .iter()
            .map(|a| match a {
                pulldown_cmark::Alignment::None => Align::None,
                pulldown_cmark::Alignment::Left => Align::Left,
                pulldown_cmark::Alignment::Center => Align::Center,
                pulldown_cmark::Alignment::Right => Align::Right,
            })
            .collect();
        if aligns.len() != cols {
            aligns = split_row(&strip(ls[start_line + 1]))
                .iter()
                .map(|c| parse_align(c))
                .collect();
            aligns.resize(cols, Align::None);
        }
        let rows = (start_line + 2..end_line)
            .map(|l| {
                let mut r = split_row(&strip(ls[l]));
                r.resize(cols, String::new());
                r
            })
            .collect();
        // Directive: the closest non-blank line above, if it is a nodio:table comment.
        let mut directive = None;
        let mut l = start_line;
        while l > 0 {
            l -= 1;
            let content = strip(ls[l]);
            if content.trim().is_empty() {
                continue;
            }
            if let Some(attrs) = parse_directive(&content) {
                directive = Some(Directive { line: l, attrs });
            }
            break;
        }
        let declared = directive
            .as_ref()
            .and_then(|d: &Directive| d.get("options"))
            .map(parse_options_attr)
            .unwrap_or_default();
        let options = header
            .iter()
            .map(|h| {
                let key = header_key(h);
                declared
                    .iter()
                    .find(|(name, _)| name.trim().to_lowercase() == key)
                    .map(|(_, o)| o.clone())
            })
            .collect();
        out.push(TableBlock {
            index: out.len(),
            start_line,
            end_line,
            directive,
            prefix,
            header,
            aligns,
            rows,
            options,
        });
    }
    out
}

/// The tables of a note, evaluated (SPEC §8.4).
pub struct Sheets {
    pub blocks: Vec<TableBlock>,
    pub workbook: Workbook,
    pub tables: Vec<EvaluatedTable>,
    pub locale: Locale,
}

impl Sheets {
    pub fn analyze(text: &str, locale: &Locale) -> Self {
        let blocks = find_tables(text);
        let workbook = Workbook::new(
            blocks.iter().map(TableBlock::source).collect(),
            locale.clone(),
        );
        let tables = workbook.evaluate();
        Sheets {
            blocks,
            workbook,
            tables,
            locale: locale.clone(),
        }
    }

    /// Index of the table containing a 0-based line (directive included).
    pub fn table_at_line(&self, line: usize) -> Option<usize> {
        self.blocks
            .iter()
            .position(|b| line >= b.region_start() && line < b.end_line)
    }

    /// Index of a table by id / `tableN`.
    pub fn table_by_name(&self, name: &str) -> Option<usize> {
        let n = name.trim();
        self.tables
            .iter()
            .position(|t| t.id.eq_ignore_ascii_case(n))
            .or_else(|| {
                n.strip_prefix("table")
                    .and_then(|i| i.parse::<usize>().ok())
                    .filter(|i| *i >= 1 && *i <= self.tables.len())
                    .map(|i| i - 1)
            })
    }

    /// Per column: numeric when most non-blank data cells are numbers.
    pub fn column_kinds(&self, table: usize) -> Vec<&'static str> {
        let t = &self.tables[table];
        (0..t.headers.len())
            .map(|c| {
                let (mut num, mut other) = (0, 0);
                for r in t.data_rows() {
                    match r.get(c).map(|c| &c.value) {
                        Some(Value::Number(_)) => num += 1,
                        Some(Value::Blank) | None => {}
                        Some(_) => other += 1,
                    }
                }
                if num > 0 && num >= other {
                    "number"
                } else {
                    "text"
                }
            })
            .collect()
    }
}

/// Table actions (SPEC §8.6 and the palette's table commands).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TableAction {
    ToggleSummary,
    Calculate {
        column: usize,
        func: CalcFunc,
    },
    Format {
        column: usize,
        pattern: Option<String>,
    },
    InsertChart,
    Sort {
        column: usize,
        desc: bool,
    },
    FormatTable,
    InsertRow {
        row: usize,
        below: bool,
    },
    DeleteRow {
        row: usize,
    },
    InsertColumn {
        column: usize,
        right: bool,
    },
    DeleteColumn {
        column: usize,
    },
    ToggleCell {
        row: usize,
        column: usize,
    },
    /// Makes a column a dropdown (SPEC §8.6): `Some(options)` (each `name` or `name=color`),
    /// `Some([])` = the column's distinct values; `None` makes it a plain column again. Cells are
    /// untouched.
    ColumnOptions {
        column: usize,
        options: Option<Vec<String>>,
    },
    /// Sets a dropdown cell to one of its column's options (empty clears it); a value that
    /// isn't an option yet is added to the column's options.
    SelectOption {
        row: usize,
        column: usize,
        value: String,
    },
    /// Sets the color of a dropdown option (one of [`OPTION_COLORS`]); `None` = by position.
    OptionColor {
        column: usize,
        option: String,
        color: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalcFunc {
    None,
    Sum,
    Avg,
    Min,
    Max,
    Count,
    Counta,
    Median,
    Checked,
    Progress,
}

impl CalcFunc {
    fn name(self) -> Option<&'static str> {
        Some(match self {
            CalcFunc::None => return None,
            CalcFunc::Sum => "SUM",
            CalcFunc::Avg => "AVG",
            CalcFunc::Min => "MIN",
            CalcFunc::Max => "MAX",
            CalcFunc::Count => "COUNT",
            CalcFunc::Counta => "COUNTA",
            CalcFunc::Median => "MEDIAN",
            CalcFunc::Checked => "CHECKED",
            CalcFunc::Progress => "PROGRESS",
        })
    }
}

/// Column letter: 0 → A, 25 → Z, 26 → AA.
pub fn column_letter(mut c: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + u8::try_from(c % 26).unwrap_or(0));
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// Whole-column reference for formulas written by the app: `[Header]`, or the letter when
/// the header can't be referenced by name.
fn column_ref(block: &TableBlock, c: usize, t: &EvaluatedTable) -> String {
    let h = t.headers.get(c).map_or("", String::as_str).trim();
    let unique = t
        .headers
        .iter()
        .filter(|x| x.trim().eq_ignore_ascii_case(h))
        .count()
        == 1;
    if !h.is_empty() && unique && !h.contains(['[', ']']) {
        format!("[{h}]")
    } else {
        let _ = block;
        column_letter(c)
    }
}

/// Applies a table action; `None` when nothing changes or the action doesn't apply.
pub fn table_action(
    text: &str,
    table: usize,
    action: &TableAction,
    locale: &Locale,
) -> Option<Patch> {
    let sheets = Sheets::analyze(text, locale);
    let block = sheets.blocks.get(table)?;
    let eval = sheets.tables.get(table)?;
    let mut new = block.clone();
    let cols = new.header.len();
    let mut after = Vec::new();
    match action {
        TableAction::ToggleSummary => {
            if eval.summary_start < eval.rows.len() {
                new.rows.truncate(eval.summary_start);
            } else {
                let kinds = sheets.column_kinds(table);
                let mut row = vec![String::new(); cols];
                for (c, kind) in kinds.iter().enumerate() {
                    if *kind == "number" && c > 0 {
                        row[c] = format!("=SUM({})", column_ref(block, c, eval));
                    }
                }
                if row.iter().all(String::is_empty) {
                    let c = usize::from(cols > 1);
                    row[c] = format!("=COUNTA({})", column_ref(block, c, eval));
                }
                if row[0].is_empty() {
                    row[0] = "Total".into();
                }
                new.rows.push(row);
            }
        }
        TableAction::Calculate { column, func } => {
            if *column >= cols {
                return None;
            }
            let formula = func
                .name()
                .map(|f| format!("={f}({})", column_ref(block, *column, eval)));
            if eval.summary_start < eval.rows.len() {
                new.rows[eval.summary_start][*column] = formula.unwrap_or_default();
                // An emptied summary row (only its label left) goes away.
                let r = &new.rows[eval.summary_start];
                if r.iter().skip(1).all(String::is_empty)
                    && (r[0].is_empty() || r[0] == "Total")
                    && eval.summary_start == eval.rows.len() - 1
                {
                    new.rows.pop();
                }
            } else {
                let formula = formula?;
                let mut row = vec![String::new(); cols];
                row[*column] = formula;
                if *column != 0 {
                    row[0] = "Total".into();
                }
                new.rows.push(row);
            }
        }
        TableAction::Format { column, pattern } => {
            // A column without a name is keyed by its letter.
            let header = match eval.headers.get(*column)?.trim() {
                "" => column_letter(*column),
                h => h.to_string(),
            };
            let mut d = new.directive.clone().unwrap_or(Directive {
                line: block.start_line,
                attrs: Vec::new(),
            });
            let mut formats = d
                .get("format")
                .map(nodio_sheet::parse_format_attr)
                .unwrap_or_default();
            formats.retain(|(h, _)| !h.trim().eq_ignore_ascii_case(header.trim()));
            if let Some(p) = pattern.as_ref().filter(|p| !p.is_empty()) {
                // Keep column order.
                let pos = formats
                    .iter()
                    .position(|(h, _)| eval.column(h).is_some_and(|i| i > *column))
                    .unwrap_or(formats.len());
                formats.insert(pos, (header, p.clone()));
            }
            let value = formats
                .iter()
                .map(|(h, p)| format!("{h}: {p}"))
                .collect::<Vec<_>>()
                .join("; ");
            d.set("format", (!value.is_empty()).then_some(value));
            new.directive = (!d.attrs.is_empty()).then_some(d);
        }
        TableAction::InsertChart => {
            let id = if let Some(id) = block.id() {
                id.to_string()
            } else {
                let taken: Vec<&str> = sheets.blocks.iter().filter_map(TableBlock::id).collect();
                let mut n = table + 1;
                while taken.contains(&format!("table{n}").as_str())
                    || (n != table + 1 && n <= sheets.blocks.len())
                {
                    n += 1;
                }
                let id = format!("table{n}");
                let mut d = new.directive.clone().unwrap_or(Directive {
                    line: block.start_line,
                    attrs: Vec::new(),
                });
                d.set("id", Some(id.clone()));
                new.directive = Some(d);
                id
            };
            let kinds = sheets.column_kinds(table);
            let x = kinds.iter().position(|k| *k == "text").unwrap_or(0);
            let ys: Vec<&str> = kinds
                .iter()
                .enumerate()
                .filter(|(c, k)| **k == "number" && *c != x)
                .map(|(c, _)| eval.headers[c].as_str())
                .collect();
            let p = &block.prefix;
            after.push(p.trim_end().to_string());
            after.push(format!("{p}```chart"));
            after.push(format!("{p}type: bar"));
            after.push(format!("{p}data: {id}"));
            if let Some(h) = eval.headers.get(x) {
                after.push(format!("{p}x: {h}"));
            }
            if !ys.is_empty() {
                after.push(format!("{p}y: {}", ys.join(", ")));
            }
            after.push(format!("{p}```"));
        }
        TableAction::Sort { column, desc } => {
            if *column >= cols {
                return None;
            }
            let n = eval.summary_start;
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by(|a, b| {
                let o =
                    compare_values(&eval.rows[*a][*column].value, &eval.rows[*b][*column].value);
                if *desc { o.reverse() } else { o }
            });
            let sorted: Vec<Vec<String>> = order.iter().map(|i| block.rows[*i].clone()).collect();
            new.rows.splice(0..n, sorted);
        }
        TableAction::FormatTable => {}
        // Rows are added and removed as single lines: the rest of the table stays as written.
        TableAction::InsertRow { row, below } => {
            let at = (if *below { row + 1 } else { *row }).min(new.rows.len());
            let ls = lines(text);
            // Shaped like the row above it (the header for a first row), its cells blanked.
            let model = ls
                .get(block.start_line + if at == 0 { 0 } else { 1 + at })?
                .trim_end_matches('\r');
            let line_no = block.start_line + 2 + at;
            return Some(Patch {
                from_line: line_no,
                to_line: line_no,
                lines: vec![blank_row(model)],
            });
        }
        TableAction::DeleteRow { row } => {
            if *row >= new.rows.len() {
                return None;
            }
            let line_no = block.start_line + 2 + row;
            return Some(Patch {
                from_line: line_no,
                to_line: line_no + 1,
                lines: Vec::new(),
            });
        }
        TableAction::InsertColumn { column, right } => {
            let at = (if *right { column + 1 } else { *column }).min(cols);
            let mut name = format!("Column {}", cols + 1);
            let mut k = cols + 1;
            while new.header.contains(&name) {
                k += 1;
                name = format!("Column {k}");
            }
            new.header.insert(at, name);
            new.aligns.insert(at, Align::None);
            for r in &mut new.rows {
                r.insert(at, String::new());
            }
        }
        TableAction::DeleteColumn { column } => {
            if *column >= cols || cols == 1 {
                return None;
            }
            new.header.remove(*column);
            new.aligns.remove(*column);
            for r in &mut new.rows {
                r.remove(*column);
            }
        }
        TableAction::ColumnOptions { column, options } => {
            let name = dropdown_key(block, *column)?;
            let list = options.as_ref().map(|o| {
                let wanted: Vec<ColumnOption> = if o.is_empty() {
                    block.rows[..eval.summary_start.min(block.rows.len())]
                        .iter()
                        .map(|r| r[*column].as_str())
                        .filter(|v| !v.starts_with('=') && !matches!(*v, "[ ]" | "[x]" | "[X]"))
                        .map(|v| ColumnOption {
                            name: clean_option(v),
                            color: None,
                        })
                        .collect()
                } else {
                    o.iter()
                        .map(|v| {
                            let o = ColumnOption::parse(v);
                            ColumnOption {
                                name: clean_option(&o.name),
                                color: o.color,
                            }
                        })
                        .collect()
                };
                let mut list: Vec<ColumnOption> = Vec::new();
                for v in wanted {
                    if !v.name.is_empty() && !list.iter().any(|x| x.name == v.name) {
                        list.push(v);
                    }
                }
                list
            });
            set_column_options(&mut new, block.start_line, &name, list);
        }
        TableAction::OptionColor {
            column,
            option,
            color,
        } => {
            let name = dropdown_key(block, *column)?;
            let color = match color {
                Some(c) => Some(
                    OPTION_COLORS
                        .iter()
                        .find(|x| x.eq_ignore_ascii_case(c.trim()))?
                        .to_string(),
                ),
                None => None,
            };
            let mut list = block.options.get(*column)?.clone()?;
            list.iter_mut().find(|o| o.name == *option)?.color = color;
            set_column_options(&mut new, block.start_line, &name, Some(list));
        }
        TableAction::SelectOption { row, column, value } => {
            let options = block.options.get(*column)?.as_ref()?;
            if *row >= eval.summary_start {
                return None;
            }
            let value = clean_option(value);
            let line_no = block.start_line + 2 + row;
            let line = lines(text).get(line_no)?.trim_end_matches('\r');
            let align = block.aligns.get(*column).copied().unwrap_or(Align::None);
            let updated = set_cell_text(line, *column, &value, align)?;
            if value.is_empty() || options.iter().any(|o| o.name == value) {
                return (updated != line).then(|| Patch {
                    from_line: line_no,
                    to_line: line_no + 1,
                    lines: vec![updated],
                });
            }
            // A new option: the directive gets it, the lines in between stay as they are.
            let mut list = options.clone();
            list.push(ColumnOption {
                name: value,
                color: None,
            });
            let name = dropdown_key(block, *column)?;
            set_column_options(&mut new, block.start_line, &name, Some(list));
            let d = new.directive.as_ref()?;
            let mut out = vec![format!("{}{}", block.prefix, write_directive(&d.attrs))];
            out.extend(
                lines(text)[d.line + 1..line_no]
                    .iter()
                    .map(|l| l.trim_end_matches('\r').to_string()),
            );
            out.push(updated);
            return Some(Patch {
                from_line: d.line,
                to_line: line_no + 1,
                lines: out,
            });
        }
        TableAction::ToggleCell { row, column } => {
            let cell = new.rows.get_mut(*row)?.get_mut(*column)?;
            *cell = match cell.as_str() {
                "[ ]" => "[x]".into(),
                "[x]" | "[X]" => "[ ]".into(),
                _ => return None,
            };
            // Toggling a checkbox must not re-align the whole table: replace just the cell.
            let line_no = block.start_line + 2 + row;
            let line = lines(text)[line_no];
            let mut s = line.to_string();
            if let Some(pos) = nth_cell_range(line, *column) {
                let inner = &line[pos.clone()];
                let rel = inner.find('[')?;
                let at = pos.start + rel + 1;
                let replace = if inner[rel..].starts_with("[ ]") {
                    "x"
                } else {
                    " "
                };
                s.replace_range(at..=at, replace);
                return Some(Patch {
                    from_line: line_no,
                    to_line: line_no + 1,
                    lines: vec![s],
                });
            }
            return None;
        }
    }
    let patch = block.patch(&new, &after);
    let old: Vec<&str> = lines(text)[patch.from_line..patch.to_line].to_vec();
    if after.is_empty()
        && old
            .iter()
            .copied()
            .eq(patch.lines.iter().map(String::as_str))
    {
        return None;
    }
    Some(patch)
}

/// An empty row shaped like `model` (a row line of the same table): its prefix, pipes and cell
/// widths kept, every cell blanked.
fn blank_row(model: &str) -> String {
    let mut out = model.to_string();
    let ranges: Vec<_> = (0..).map_while(|n| nth_cell_range(model, n)).collect();
    for range in ranges.into_iter().rev().filter(|r| !r.is_empty()) {
        let width = model[range.clone()].width();
        out.replace_range(range, &" ".repeat(width));
    }
    out
}

/// The column's name as a key of the `options` attribute; `None` when it can't be one.
fn dropdown_key(block: &TableBlock, column: usize) -> Option<String> {
    let name = crate::notes::strip_inline(block.header.get(column)?)
        .trim()
        .to_string();
    (!name.is_empty() && !name.contains([':', ';', ',', '"'])).then_some(name)
}

/// Writes a column's dropdown options into the table's directive (creating it when needed);
/// `None` removes the column from `options`.
fn set_column_options(
    table: &mut TableBlock,
    line: usize,
    column: &str,
    options: Option<Vec<ColumnOption>>,
) {
    let mut d = table.directive.clone().unwrap_or(Directive {
        line,
        attrs: Vec::new(),
    });
    let mut all = d.get("options").map(parse_options_attr).unwrap_or_default();
    let key = column.to_lowercase();
    let at = all.iter().position(|(h, _)| h.trim().to_lowercase() == key);
    match (at, options) {
        (Some(i), Some(o)) => all[i] = (all[i].0.clone(), o),
        (Some(i), None) => {
            all.remove(i);
        }
        (None, Some(o)) => all.push((column.to_string(), o)),
        (None, None) => {}
    }
    d.set(
        "options",
        (!all.is_empty()).then(|| write_options_attr(&all)),
    );
    table.directive = (!d.attrs.is_empty()).then_some(d);
}

/// Row `line` with cell `column` set to `value` (`|` escaped), the rest byte for byte. The cell
/// keeps its width when the value fits (padded per `align`); a longer value widens just this
/// cell. Mirrors `setCellText` in ui/lib/editor/table.ts.
pub fn set_cell_text(line: &str, column: usize, value: &str, align: Align) -> Option<String> {
    let range = nth_cell_range(line, column)?;
    let v = value.replace('|', "\\|");
    let old = &line[range.clone()];
    if old.trim() == v {
        return Some(line.to_string());
    }
    let pad = old.width().saturating_sub(v.width() + 2);
    let last = !line[range.end..].starts_with('|');
    let mut cell = if last {
        format!(" {v}")
    } else {
        match align {
            Align::Right => format!("{}{v} ", " ".repeat(pad + 1)),
            Align::Center => format!(
                "{}{v}{}",
                " ".repeat(pad / 2 + 1),
                " ".repeat(pad - pad / 2 + 1)
            ),
            _ => format!(" {v}{}", " ".repeat(pad + 1)),
        }
    };
    if !line[..range.start].ends_with('|') {
        cell = cell.trim_start().to_string();
    }
    Some(format!(
        "{}{cell}{}",
        &line[..range.start],
        &line[range.end..]
    ))
}

/// Byte range of the n-th cell's content in a row line.
fn nth_cell_range(line: &str, n: usize) -> Option<std::ops::Range<usize>> {
    let prefix = line_prefix(line).len();
    let body = &line[prefix..];
    let lead = body.len() - body.trim_start().len();
    let mut start = prefix + lead;
    if line[start..].starts_with('|') {
        start += 1;
    }
    let mut idx = 0;
    let mut cell_start = start;
    let bytes = line.as_bytes();
    let mut i = start;
    let mut in_code = false;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'`' => in_code = !in_code,
            b'|' if !in_code => {
                if idx == n {
                    return Some(cell_start..i);
                }
                idx += 1;
                cell_start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    (idx == n).then_some(cell_start..line.len())
}

fn compare_values(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let rank = |v: &Value| match v {
        Value::Number(_) | Value::Date(_) | Value::Bool(_) => 0,
        Value::Text(_) => 1,
        Value::Error(_) => 2,
        Value::Blank => 3,
    };
    match (a, b) {
        (Value::Text(x), Value::Text(y)) => natural_cmp(&x.to_lowercase(), &y.to_lowercase()),
        _ if rank(a) == 0 && rank(b) == 0 => a
            .as_number()
            .partial_cmp(&b.as_number())
            .unwrap_or(Ordering::Equal),
        _ => rank(a).cmp(&rank(b)),
    }
}

/// Natural order: `note 2` < `note 10`.
pub fn natural_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    let mut ai = left.chars().peekable();
    let mut bi = right.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na: String = std::iter::from_fn(|| ai.next_if(char::is_ascii_digit)).collect();
                let nb: String = std::iter::from_fn(|| bi.next_if(char::is_ascii_digit)).collect();
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                ai.next();
                bi.next();
            }
        }
    }
}

/// Patches re-aligning every table that doesn't contain `skip_line`, bottom-up.
pub fn format_tables(text: &str, skip_line: Option<usize>) -> Vec<Patch> {
    let ls = lines(text);
    let mut out: Vec<Patch> = find_tables(text)
        .into_iter()
        .filter(|b| skip_line.is_none_or(|l| l < b.region_start() || l >= b.end_line))
        .filter_map(|b| {
            let new_lines = b.to_lines(true);
            let from = b.region_start();
            let same = ls[from..b.end_line]
                .iter()
                .map(|l| l.trim_end_matches('\r'))
                .eq(new_lines.iter().map(String::as_str));
            (!same).then_some(Patch {
                from_line: from,
                to_line: b.end_line,
                lines: new_lines,
            })
        })
        .collect();
    out.reverse();
    out
}

/// A table's computed values as CSV (RFC 4180 quoting).
pub fn table_csv(t: &EvaluatedTable) -> String {
    let q = |s: &str| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let mut out = t.headers.iter().map(|h| q(h)).collect::<Vec<_>>().join(",");
    out.push('\n');
    for r in &t.rows {
        out.push_str(
            &r.iter()
                .map(|c| q(&cell_text(c)))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    out
}

fn cell_text(c: &nodio_sheet::Cell) -> String {
    if c.formula.is_some() {
        c.display.clone()
    } else {
        crate::notes::strip_inline(&c.display)
    }
}

/// A table as Markdown with computed values baked in.
pub fn table_markdown(block: &TableBlock, t: &EvaluatedTable) -> String {
    let mut b = block.clone();
    b.directive = None;
    b.prefix = String::new();
    b.rows = t
        .rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|c| {
                    if c.formula.is_some() {
                        c.display.replace('|', "\\|")
                    } else {
                        c.raw.clone()
                    }
                })
                .collect()
        })
        .collect();
    b.to_lines(true).join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::apply;

    #[test]
    fn directive_round_trip() {
        let a = parse_directive(
            "<!-- nodio:table id=expenses format=\"Amount: 0.00 €; Share: 0%\" x=1 -->",
        )
        .unwrap();
        assert_eq!(a[0], ("id".into(), "expenses".into()));
        assert_eq!(a[1].1, "Amount: 0.00 €; Share: 0%");
        assert_eq!(a[2], ("x".into(), "1".into()));
        assert_eq!(
            write_directive(&a),
            "<!-- nodio:table id=expenses format=\"Amount: 0.00 €; Share: 0%\" x=1 -->"
        );
        assert!(parse_directive("<!-- nodio:tables -->").is_none());
        assert!(parse_directive("<!-- other -->").is_none());
        assert_eq!(parse_directive("<!-- nodio:table -->"), Some(vec![]));
    }

    #[test]
    fn a_nameless_column_is_formatted_by_its_letter() {
        let text = "|     |     |\n| --- | --- |\n| 1   | 2   |\n";
        let action = TableAction::Format {
            column: 1,
            pattern: Some("0.00".into()),
        };
        let out = apply(
            text,
            &table_action(text, 0, &action, &Locale::default()).unwrap(),
        );
        assert!(
            out.starts_with("<!-- nodio:table format=\"B: 0.00\" -->\n"),
            "{out}"
        );
        let sheets = Sheets::analyze(&out, &Locale::default());
        assert_eq!(sheets.tables[0].rows[0][0].display, "1");
        assert_eq!(sheets.tables[0].rows[0][1].display, "2.00");
    }

    #[test]
    fn split_rows() {
        assert_eq!(split_row("| a | b |"), vec!["a", "b"]);
        assert_eq!(split_row("a | b"), vec!["a", "b"]);
        assert_eq!(split_row("| `x|y` | a \\| b |"), vec!["`x|y`", "a \\| b"]);
        assert_eq!(split_row("| a |  |"), vec!["a", ""]);
    }

    #[test]
    fn finds_tables_with_directive_and_prefix() {
        let t = "# T\n\n<!-- nodio:table id=e -->\n\n| A | B |\n|---|--:|\n| 1 | 2 |\n\ntext\n\n> | x |\n> |---|\n> | 5 |\n\n```\n| no | table |\n|---|---|\n```\n";
        let ts = find_tables(t);
        assert_eq!(ts.len(), 2);
        assert_eq!(ts[0].id(), Some("e"));
        assert_eq!(
            (ts[0].start_line, ts[0].end_line, ts[0].region_start()),
            (4, 7, 2)
        );
        assert_eq!(ts[0].aligns, vec![Align::None, Align::Right]);
        assert_eq!(ts[1].prefix, "> ");
        assert_eq!(ts[1].rows, vec![vec!["5".to_string()]]);
    }

    #[test]
    fn aligns_wide_chars() {
        let t = "| a | b |\n|:-:|---|\n| 日本 | x |\n";
        let b = &find_tables(t)[0];
        assert_eq!(
            b.to_lines(true),
            vec!["|  a   | b   |", "| :--: | --- |", "| 日本 | x   |"]
        );
    }

    #[test]
    fn format_tables_skips_cursor_table() {
        let t = "| a | b |\n|-|-|\n| 1 | 2 |\n\n| c |\n|-|\n| 3 |\n";
        assert_eq!(format_tables(t, Some(5)).len(), 1);
        let ps = format_tables(t, None);
        assert_eq!(ps.len(), 2);
        let mut out = t.to_string();
        for p in &ps {
            out = apply(&out, p);
        }
        assert_eq!(
            out,
            "| a   | b   |\n| --- | --- |\n| 1   | 2   |\n\n| c   |\n| --- |\n| 3   |\n"
        );
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["n10", "n2", "a", "N1"];
        v.sort_by(|a, b| natural_cmp(&a.to_lowercase(), &b.to_lowercase()));
        assert_eq!(v, vec!["a", "N1", "n2", "n10"]);
        assert_eq!(column_letter(0), "A");
        assert_eq!(column_letter(27), "AB");
    }

    #[test]
    fn toggle_cell_changes_one_char() {
        let t = "| Task | Done |\n|---|---|\n| a | [ ] |\n";
        let p = table_action(
            t,
            0,
            &TableAction::ToggleCell { row: 0, column: 1 },
            &Locale::default(),
        )
        .unwrap();
        assert_eq!(apply(t, &p), "| Task | Done |\n|---|---|\n| a | [x] |\n");
    }

    #[test]
    fn rows_are_inserted_and_deleted_as_single_lines() {
        let t = "> | Name | Qty |\n> |---|--:|\n> | apples | 3 |\n> | pears  | 12 |\n";
        let act = |action: TableAction| {
            apply(t, &table_action(t, 0, &action, &Locale::default()).unwrap())
        };
        assert_eq!(
            act(TableAction::InsertRow {
                row: 0,
                below: true
            }),
            "> | Name | Qty |\n> |---|--:|\n> | apples | 3 |\n> |        |   |\n> | pears  | 12 |\n"
        );
        // A first row is shaped like the header.
        assert_eq!(
            act(TableAction::InsertRow {
                row: 0,
                below: false
            }),
            "> | Name | Qty |\n> |---|--:|\n> |      |     |\n> | apples | 3 |\n> | pears  | 12 |\n"
        );
        assert_eq!(
            act(TableAction::InsertRow {
                row: 1,
                below: true
            }),
            "> | Name | Qty |\n> |---|--:|\n> | apples | 3 |\n> | pears  | 12 |\n> |        |    |\n"
        );
        assert_eq!(
            act(TableAction::DeleteRow { row: 0 }),
            "> | Name | Qty |\n> |---|--:|\n> | pears  | 12 |\n"
        );
        assert!(
            table_action(t, 0, &TableAction::DeleteRow { row: 2 }, &Locale::default()).is_none()
        );
    }

    #[test]
    fn options_attr_round_trip() {
        let o =
            parse_options_attr("Status: Todo, Doing=Blue , Done=green, Todo, a=b; Tags:; : x; bad");
        let names: Vec<&str> = o[0].1.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, vec!["Todo", "Doing", "Done", "a=b"]);
        assert_eq!(o[0].1[1].color.as_deref(), Some("blue"));
        assert_eq!(o[0].1[3].color, None);
        assert_eq!((o[1].0.as_str(), o[1].1.len()), ("Tags", 0));
        assert_eq!(o.len(), 2);
        assert_eq!(
            write_options_attr(&o),
            "Status: Todo, Doing=blue, Done=green, a=b; Tags:"
        );
        assert_eq!(clean_option(" a, b;\"c\" | d=e --> "), "a bc de -");
    }

    #[test]
    fn column_options_seed_edit_color_and_remove() {
        let t =
            "| Task | Status |\n|---|---|\n| a | Todo |\n| b | Done |\n| c | Todo |\n| d |  |\n";
        let loc = Locale::default();
        let action = |text: &str, options: Option<Vec<String>>| {
            let p = table_action(
                text,
                0,
                &TableAction::ColumnOptions { column: 1, options },
                &loc,
            )
            .unwrap();
            apply(text, &p)
        };
        let with = action(t, Some(vec![]));
        assert!(
            with.starts_with("<!-- nodio:table options=\"Status: Todo, Done\" -->\n| Task |"),
            "{with}"
        );
        let opts = find_tables(&with)[0].options.clone();
        assert_eq!(opts[0], None);
        assert_eq!(opts[1].as_ref().unwrap().len(), 2);
        let edited = action(
            &with,
            Some(vec!["Todo".into(), "Doing=blue".into(), "Done".into()]),
        );
        assert!(
            edited.starts_with("<!-- nodio:table options=\"Status: Todo, Doing=blue, Done\" -->")
        );
        let color = |text: &str, option: &str, color: Option<&str>| {
            table_action(
                text,
                0,
                &TableAction::OptionColor {
                    column: 1,
                    option: option.into(),
                    color: color.map(str::to_string),
                },
                &loc,
            )
            .map(|p| apply(text, &p))
        };
        let green = color(&edited, "Done", Some("Green")).unwrap();
        assert!(
            green.starts_with(
                "<!-- nodio:table options=\"Status: Todo, Doing=blue, Done=green\" -->"
            )
        );
        let plain = color(&green, "Doing", None).unwrap();
        assert!(
            plain.starts_with("<!-- nodio:table options=\"Status: Todo, Doing, Done=green\" -->")
        );
        assert!(color(&green, "Done", Some("teal")).is_none());
        assert!(color(&green, "Nope", Some("red")).is_none());
        // Removing the only dropdown drops the (now empty) directive.
        let none = action(&edited, None);
        assert!(none.starts_with("| Task "), "{none}");
    }

    #[test]
    fn select_option_changes_only_the_cell_or_adds_the_option() {
        let t = "<!-- nodio:table id=t options=\"Status: Todo, Done\" -->\n\n| Task | Status |\n| ---- | ------ |\n| a    | Todo   |\n| b    |        |\n";
        let loc = Locale::default();
        let select = |row: usize, value: &str| {
            table_action(
                t,
                0,
                &TableAction::SelectOption {
                    row,
                    column: 1,
                    value: value.into(),
                },
                &loc,
            )
        };
        let p = select(0, "Done").unwrap();
        assert_eq!((p.from_line, p.to_line), (4, 5));
        assert_eq!(p.lines, vec!["| a    | Done   |"]);
        let p = select(1, "Todo").unwrap();
        assert_eq!(p.lines, vec!["| b    | Todo   |"]);
        let p = select(0, "").unwrap();
        assert_eq!(p.lines, vec!["| a    |        |"]);
        assert!(select(0, "Todo").is_none());
        // A new option goes into the directive too.
        let p = select(1, "Blocked, really").unwrap();
        assert_eq!(
            apply(t, &p),
            "<!-- nodio:table id=t options=\"Status: Todo, Done, Blocked really\" -->\n\n| Task | Status |\n| ---- | ------ |\n| a    | Todo   |\n| b    | Blocked really |\n"
        );
        // Not a dropdown column.
        assert!(
            table_action(
                t,
                0,
                &TableAction::SelectOption {
                    row: 0,
                    column: 0,
                    value: "x".into()
                },
                &loc
            )
            .is_none()
        );
    }

    #[test]
    fn set_cell_text_keeps_alignment() {
        assert_eq!(
            set_cell_text("| a | xx   |", 1, "y", Align::Right).unwrap(),
            "| a |    y |"
        );
        assert_eq!(
            set_cell_text("a | b", 1, "c|d", Align::None).unwrap(),
            "a | c\\|d"
        );
        assert_eq!(
            set_cell_text("a | b", 0, "z", Align::None).unwrap(),
            "z | b"
        );
    }
}
