//! The evaluation model: parsed tables, reference resolution, the dependency graph with cycle
//! detection, and scalar expression evaluation.

use std::cell::RefCell;
use std::collections::HashMap;

use chrono::{Duration, NaiveDateTime};

use crate::format::{auto_date, auto_number};
use crate::literal::{parse_cell, parse_datetime, parse_number};
use crate::markdown::strip_inline;
use crate::ops::compare;
use crate::parser::{BinOp, ColRef, Expr, Ref, RefKind, parse};
use crate::{ErrorKind, Locale, SheetError, TableSource, Value, functions};

pub(crate) const MAX_TABLE_CELLS: usize = 10_000;
pub(crate) const MAX_NOTE_CELLS: usize = 50_000;

pub(crate) type R<T> = Result<T, SheetError>;

pub(crate) fn err(kind: ErrorKind, message: impl Into<String>) -> SheetError {
    SheetError {
        kind,
        message: message.into(),
    }
}

pub(crate) fn value_err(message: impl Into<String>) -> SheetError {
    err(ErrorKind::Value, message)
}

/// Source of one cell.
pub(crate) enum Src {
    Literal(Value),
    Formula(R<Expr>),
    /// Beyond the cell limits.
    Excess(SheetError),
}

pub(crate) struct Table {
    pub id: String,
    pub headers: Vec<String>,
    header_keys: Vec<String>,
    pub ncols: usize,
    pub nrows: usize,
    /// Row-major source texts, `nrows * ncols`.
    pub raws: Vec<String>,
    /// Row-major parsed cells, `nrows * ncols`.
    pub cells: Vec<Src>,
    pub summary_start: usize,
    pub formats: Vec<Option<String>>,
    /// Per column, the sorted rows holding formulas.
    formula_rows: Vec<Vec<usize>>,
}

impl Table {
    fn header_index(&self, name: &str) -> Option<usize> {
        let key = header_key(name);
        self.header_keys.iter().position(|h| *h == key)
    }
}

fn header_key(name: &str) -> String {
    strip_inline(name).trim().to_lowercase()
}

/// `A` → 0, `Z` → 25, `AA` → 26; `None` for more than 4 letters.
pub(crate) fn letters_to_index(letters: &str) -> Option<usize> {
    if letters.is_empty() || letters.len() > 4 || !letters.chars().all(|c| c.is_ascii_alphabetic())
    {
        return None;
    }
    let n = letters
        .to_ascii_uppercase()
        .bytes()
        .fold(0usize, |acc, b| acc * 26 + usize::from(b - b'A' + 1));
    Some(n - 1)
}

/// 0 → `A`, 26 → `AA`.
pub(crate) fn index_to_letters(mut index: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + u8::try_from(index % 26).unwrap_or(0));
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A rectangle of cells: columns `c0..=c1`, rows `r0..r1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Rect {
    pub table: usize,
    pub c0: usize,
    pub c1: usize,
    pub r0: usize,
    pub r1: usize,
}

impl Rect {
    pub(crate) fn width(&self) -> usize {
        self.c1 + 1 - self.c0
    }

    pub(crate) fn len(&self) -> usize {
        self.r1.saturating_sub(self.r0) * self.width()
    }
}

pub(crate) struct Model {
    pub tables: Vec<Table>,
    pub locale: Locale,
    known_tables: Vec<String>,
}

pub(crate) struct Computed {
    pub values: Vec<Vec<Value>>,
    pub sparks: HashMap<(usize, usize), Vec<f64>>,
}

impl Model {
    pub(crate) fn new(sources: Vec<TableSource>, locale: Locale) -> Self {
        let ids: Vec<String> = sources
            .iter()
            .enumerate()
            .map(|(i, s)| match s.id.as_deref().map(str::trim) {
                Some(id) if !id.is_empty() => id.to_string(),
                _ => format!("table{}", i + 1),
            })
            .collect();
        let known_tables = ids.iter().map(|s| s.to_lowercase()).collect();
        let mut model = Model {
            tables: Vec::new(),
            locale,
            known_tables,
        };
        let mut note_cells = 0usize;
        for (source, id) in sources.into_iter().zip(ids) {
            let table = model.build_table(source, id, &mut note_cells);
            model.tables.push(table);
        }
        model
    }

    fn build_table(&self, source: TableSource, id: String, note_cells: &mut usize) -> Table {
        let headers: Vec<String> = source
            .headers
            .iter()
            .map(|h| strip_inline(h).trim().to_string())
            .collect();
        let header_keys: Vec<String> = headers.iter().map(|h| h.to_lowercase()).collect();
        let ncols = headers.len();
        let nrows = source.rows.len();
        let mut raws = Vec::with_capacity(nrows * ncols);
        let mut cells = Vec::with_capacity(nrows * ncols);
        let mut formula_rows = vec![Vec::new(); ncols];
        for (r, row) in source.rows.into_iter().enumerate() {
            let mut row = row.into_iter();
            for (c, rows_of_col) in formula_rows.iter_mut().enumerate() {
                let raw = row.next().unwrap_or_default();
                let index = r * ncols + c;
                let src = if index >= MAX_TABLE_CELLS {
                    Src::Excess(err(
                        ErrorKind::Ref,
                        "the table has more than 10,000 cells; this one is not evaluated",
                    ))
                } else if *note_cells >= MAX_NOTE_CELLS {
                    Src::Excess(err(
                        ErrorKind::Ref,
                        "the note has more than 50,000 table cells; this one is not evaluated",
                    ))
                } else if raw.trim_start().starts_with('=') {
                    rows_of_col.push(r);
                    Src::Formula(self.parse_formula(&raw))
                } else {
                    Src::Literal(parse_cell(&raw, &self.locale))
                };
                if !matches!(src, Src::Excess(_)) {
                    *note_cells += 1;
                }
                raws.push(raw);
                cells.push(src);
            }
        }
        let formats = header_keys
            .iter()
            .enumerate()
            .map(|(c, key)| {
                let by_name = source
                    .formats
                    .iter()
                    .find(|(name, _)| header_key(name) == *key);
                let by_letter = || {
                    source
                        .formats
                        .iter()
                        .find(|(name, _)| letters_to_index(name.trim()) == Some(c))
                };
                by_name.or_else(by_letter).map(|(_, p)| p.clone())
            })
            .collect();
        let mut table = Table {
            id,
            headers,
            header_keys,
            ncols,
            nrows,
            raws,
            cells,
            summary_start: nrows,
            formats,
            formula_rows,
        };
        table.summary_start = summary_start(&table);
        table
    }

    /// Parse a formula with or without its leading `=` (positions count from the text start).
    pub(crate) fn parse_formula(&self, text: &str) -> R<Expr> {
        let trimmed = text.trim_start();
        let lead = text.chars().count() - trimmed.chars().count();
        match trimmed.strip_prefix('=') {
            Some(body) => parse(body, lead + 1, &self.known_tables),
            None => parse(trimmed, lead, &self.known_tables),
        }
    }

    /// Table by `id` (exact, then case-insensitive) or `tableN`.
    pub(crate) fn table_index(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        if let Some(i) = self.tables.iter().position(|t| t.id == name) {
            return Some(i);
        }
        if let Some(i) = self
            .tables
            .iter()
            .position(|t| t.id.eq_ignore_ascii_case(name))
        {
            return Some(i);
        }
        let lower = name.to_ascii_lowercase();
        let n: usize = lower.strip_prefix("table")?.parse().ok()?;
        (1..=self.tables.len()).contains(&n).then(|| n - 1)
    }

    /// Evaluate every formula cell in dependency order.
    pub(crate) fn compute(&self, now: NaiveDateTime) -> Computed {
        let mut values: Vec<Vec<Value>> = self
            .tables
            .iter()
            .map(|t| {
                t.cells
                    .iter()
                    .map(|s| match s {
                        Src::Literal(v) => v.clone(),
                        Src::Excess(e) => Value::Error(e.clone()),
                        Src::Formula(_) => {
                            Value::Error(err(ErrorKind::Pending, "not evaluated yet"))
                        }
                    })
                    .collect()
            })
            .collect();
        let graph = Graph::build(self);
        let cache = AggCache::default();
        let mut sparks = HashMap::new();
        for scc in graph.sccs() {
            let cyclic = scc.len() > 1 || graph.deps(scc[0]).contains(&scc[0]);
            if cyclic {
                let e = cycle_error(self, &graph, &scc);
                for &n in &scc {
                    let (t, i) = graph.nodes[n as usize];
                    values[t][i] = Value::Error(e.clone());
                }
                continue;
            }
            let (t, i) = graph.nodes[scc[0] as usize];
            let table = &self.tables[t];
            let value = match &table.cells[i] {
                Src::Formula(Ok(expr)) => {
                    let mut ctx = Ctx::new(self, &values, Some(t), Some(i / table.ncols), now)
                        .with_cache(&cache);
                    let v = ctx.eval_top(expr);
                    if let Some(series) = ctx.spark.take() {
                        sparks.insert((t, i), series);
                    }
                    v
                }
                Src::Formula(Err(e)) | Src::Excess(e) => Value::Error(e.clone()),
                Src::Literal(v) => v.clone(),
            };
            values[t][i] = value;
        }
        Computed { values, sparks }
    }
}

fn cycle_error(model: &Model, graph: &Graph, scc: &[u32]) -> SheetError {
    let mut names: Vec<(usize, usize)> = scc.iter().map(|&n| graph.nodes[n as usize]).collect();
    names.sort_unstable();
    let shown: Vec<String> = names
        .iter()
        .take(6)
        .map(|&(t, i)| {
            let table = &model.tables[t];
            format!(
                "{}!{}{}",
                table.id,
                index_to_letters(i % table.ncols),
                i / table.ncols + 1
            )
        })
        .collect();
    let more = if names.len() > shown.len() {
        ", …"
    } else {
        ""
    };
    let message = if names.len() == 1 {
        format!("circular reference: {} refers to itself", shown[0])
    } else {
        format!("circular reference between {}{more}", shown.join(", "))
    };
    err(ErrorKind::Cycle, message)
}

/// Dependency graph of the formula cells (edge: cell → cell it reads).
struct Graph {
    nodes: Vec<(usize, usize)>,
    starts: Vec<usize>,
    edges: Vec<u32>,
}

impl Graph {
    fn build(model: &Model) -> Self {
        let mut node_of: Vec<Vec<u32>> = Vec::with_capacity(model.tables.len());
        let mut nodes = Vec::new();
        for (t, table) in model.tables.iter().enumerate() {
            let mut ids = vec![u32::MAX; table.cells.len()];
            for (i, src) in table.cells.iter().enumerate() {
                if matches!(src, Src::Formula(_)) {
                    ids[i] = u32::try_from(nodes.len()).unwrap_or(u32::MAX);
                    nodes.push((t, i));
                }
            }
            node_of.push(ids);
        }
        let mut starts = Vec::with_capacity(nodes.len() + 1);
        let mut edges = Vec::new();
        for &(t, i) in &nodes {
            starts.push(edges.len());
            let table = &model.tables[t];
            let Src::Formula(Ok(expr)) = &table.cells[i] else {
                continue;
            };
            let row = i / table.ncols;
            expr.for_each_ref(&mut |r| {
                let Ok(rect) = resolve(model, r, Some(t), Some(row)) else {
                    return;
                };
                let target = &model.tables[rect.table];
                for c in rect.c0..=rect.c1 {
                    let rows = &target.formula_rows[c];
                    let from = rows.partition_point(|&x| x < rect.r0);
                    for &rr in rows[from..].iter().take_while(|&&x| x < rect.r1) {
                        edges.push(node_of[rect.table][rr * target.ncols + c]);
                    }
                }
            });
        }
        starts.push(edges.len());
        Graph {
            nodes,
            starts,
            edges,
        }
    }

    fn deps(&self, n: u32) -> &[u32] {
        &self.edges[self.starts[n as usize]..self.starts[n as usize + 1]]
    }

    /// Strongly connected components (iterative Tarjan), dependencies before dependents.
    fn sccs(&self) -> Vec<Vec<u32>> {
        const UNSEEN: u32 = u32::MAX;
        let n = self.nodes.len();
        let mut index = vec![UNSEEN; n];
        let mut low = vec![0u32; n];
        let mut on_stack = vec![false; n];
        let mut stack: Vec<u32> = Vec::new();
        let mut call: Vec<(u32, usize)> = Vec::new();
        let mut next = 0u32;
        let mut out = Vec::new();
        for s in 0..n {
            if index[s] != UNSEEN {
                continue;
            }
            let s = u32::try_from(s).unwrap_or(UNSEEN);
            let mut visit = |v: u32,
                             index: &mut Vec<u32>,
                             low: &mut Vec<u32>,
                             stack: &mut Vec<u32>,
                             on: &mut Vec<bool>| {
                index[v as usize] = next;
                low[v as usize] = next;
                next += 1;
                stack.push(v);
                on[v as usize] = true;
            };
            visit(s, &mut index, &mut low, &mut stack, &mut on_stack);
            call.push((s, self.starts[s as usize]));
            while let Some(&mut (v, ref mut pos)) = call.last_mut() {
                let vi = v as usize;
                if *pos < self.starts[vi + 1] {
                    let w = self.edges[*pos];
                    *pos += 1;
                    if index[w as usize] == UNSEEN {
                        visit(w, &mut index, &mut low, &mut stack, &mut on_stack);
                        call.push((w, self.starts[w as usize]));
                    } else if on_stack[w as usize] {
                        low[vi] = low[vi].min(index[w as usize]);
                    }
                    continue;
                }
                call.pop();
                if let Some(&(u, _)) = call.last() {
                    low[u as usize] = low[u as usize].min(low[vi]);
                }
                if low[vi] == index[vi] {
                    let mut scc = Vec::new();
                    while let Some(w) = stack.pop() {
                        on_stack[w as usize] = false;
                        scc.push(w);
                        if w == v {
                            break;
                        }
                    }
                    out.push(scc);
                }
            }
        }
        out
    }
}

/// Summary rows (SPEC §8.4): trailing rows whose non-empty cells after the first are all
/// formulas, at least one of which aggregates a whole column. Rows whose formulas use
/// same-row references (`[@Col]`) are per-row computations, never summary rows.
fn summary_start(table: &Table) -> usize {
    let is_summary = |r: usize| {
        let mut aggregates = false;
        for c in 0..table.ncols {
            let i = r * table.ncols + c;
            match &table.cells[i] {
                Src::Literal(Value::Blank) if table.raws[i].trim().is_empty() => {}
                Src::Formula(Ok(expr)) => {
                    let mut same_row = false;
                    expr.for_each_ref(&mut |r| match r.kind {
                        RefKind::Column(_) | RefKind::Columns(..) => aggregates = true,
                        RefKind::SameRow(_) | RefKind::SameRowRange(..) => same_row = true,
                        RefKind::Cell { .. } | RefKind::Range { .. } => {}
                    });
                    if same_row {
                        return false;
                    }
                }
                Src::Formula(Err(_)) => {}
                _ if c == 0 => {}
                _ => return false,
            }
        }
        aggregates
    };
    let mut start = table.nrows;
    while start > 0 && is_summary(start - 1) {
        start -= 1;
    }
    start
}

fn ref_err(message: impl Into<String>) -> SheetError {
    err(ErrorKind::Ref, message)
}

fn column(table: &Table, col: &ColRef, lenient: bool) -> R<usize> {
    match col {
        ColRef::Letters(letters) => {
            if let Some(i) = letters_to_index(letters).filter(|&i| i < table.ncols) {
                return Ok(i);
            }
            if lenient && let Some(i) = table.header_index(letters) {
                return Ok(i);
            }
            Err(ref_err(format!(
                "column {letters} doesn't exist in {} (it has {} column{})",
                table.id,
                table.ncols,
                if table.ncols == 1 { "" } else { "s" }
            )))
        }
        ColRef::Name(name) => table.header_index(name).ok_or_else(|| {
            let known = table
                .headers
                .iter()
                .map(|h| format!("\"{h}\""))
                .collect::<Vec<_>>()
                .join(", ");
            ref_err(format!(
                "unknown column \"{name}\" in {} (columns: {known})",
                table.id
            ))
        }),
    }
}

fn columns(table: &Table, a: &ColRef, b: &ColRef) -> R<(usize, usize)> {
    let (x, y) = (column(table, a, true)?, column(table, b, true)?);
    Ok((x.min(y), x.max(y)))
}

/// Resolve a reference to a rectangle, in the scope of `table` / `row` (the formula's cell).
pub(crate) fn resolve(model: &Model, r: &Ref, table: Option<usize>, row: Option<usize>) -> R<Rect> {
    let t = match &r.table {
        Some(name) => model
            .table_index(name)
            .ok_or_else(|| ref_err(format!("unknown table \"{name}\"")))?,
        None => table
            .filter(|&t| t < model.tables.len())
            .ok_or_else(|| ref_err(format!("{r} needs a table: qualify it like table1!{r}")))?,
    };
    let tb = &model.tables[t];
    let same_row = || {
        let row = row.ok_or_else(|| {
            ref_err(format!(
                "{r} refers to the current row; use it inside a table row"
            ))
        })?;
        if row < tb.nrows {
            Ok(row)
        } else {
            Err(ref_err(format!(
                "{r}: row {} doesn't exist in {}",
                row + 1,
                tb.id
            )))
        }
    };
    let (c0, c1, r0, r1) = match &r.kind {
        RefKind::Cell { col, row } => {
            let c = column(tb, &ColRef::Letters(col.clone()), false)?;
            if *row == 0 || *row > tb.nrows {
                return Err(ref_err(format!(
                    "{r} is outside the table: {} has {} data row{}",
                    tb.id,
                    tb.nrows,
                    if tb.nrows == 1 { "" } else { "s" }
                )));
            }
            (c, c, row - 1, *row)
        }
        RefKind::Range { c0, r0, c1, r1 } => {
            let (a, b) = columns(
                tb,
                &ColRef::Letters(c0.clone()),
                &ColRef::Letters(c1.clone()),
            )?;
            let (lo, hi) = ((*r0).min(*r1), (*r0).max(*r1));
            if lo == 0 {
                return Err(ref_err(format!("{r}: rows are numbered from 1")));
            }
            let start = (lo - 1).min(tb.nrows);
            (a, b, start, hi.min(tb.nrows).max(start))
        }
        RefKind::Column(c) => {
            let c = column(tb, c, true)?;
            (c, c, 0, tb.summary_start)
        }
        RefKind::Columns(a, b) => {
            let (a, b) = columns(tb, a, b)?;
            (a, b, 0, tb.summary_start)
        }
        RefKind::SameRow(c) => {
            let c = column(tb, c, true)?;
            let row = same_row()?;
            (c, c, row, row + 1)
        }
        RefKind::SameRowRange(a, b) => {
            let (a, b) = columns(tb, a, b)?;
            let row = same_row()?;
            (a, b, row, row + 1)
        }
    };
    Ok(Rect {
        table: t,
        c0,
        c1,
        r0,
        r1,
    })
}

/// An evaluated function argument.
pub(crate) enum Arg {
    Value(Value),
    Range(Rect),
}

/// Evaluation context of one formula.
pub(crate) struct Ctx<'a> {
    pub model: &'a Model,
    values: &'a [Vec<Value>],
    table: Option<usize>,
    row: Option<usize>,
    pub now: NaiveDateTime,
    /// Series produced by `SPARK`.
    pub spark: Option<Vec<f64>>,
    cache: Option<&'a AggCache>,
}

/// Memoized aggregate results keyed by function name and range.
pub(crate) type AggCache = RefCell<HashMap<(String, Rect), R<Value>>>;

impl<'a> Ctx<'a> {
    pub(crate) fn new(
        model: &'a Model,
        values: &'a [Vec<Value>],
        table: Option<usize>,
        row: Option<usize>,
        now: NaiveDateTime,
    ) -> Self {
        Ctx {
            model,
            values,
            table,
            row,
            now,
            spark: None,
            cache: None,
        }
    }

    /// Share results of single-range aggregates (`SUM([Amount])`) between formulas.
    pub(crate) fn with_cache(mut self, cache: &'a AggCache) -> Self {
        self.cache = Some(cache);
        self
    }

    fn call(&mut self, name: &str, args: &[Expr]) -> R<Value> {
        const CACHEABLE: [&str; 13] = [
            "SUM",
            "AVG",
            "AVERAGE",
            "MIN",
            "MAX",
            "COUNT",
            "COUNTA",
            "COUNTBLANK",
            "MEDIAN",
            "PRODUCT",
            "STDEV",
            "CHECKED",
            "PROGRESS",
        ];
        if let (Some(cache), [Expr::Ref(r)]) = (self.cache, args)
            && CACHEABLE.contains(&name)
            && let Ok(rect) = self.resolve(r)
            && rect.len() > 1
        {
            let key = (name.to_string(), rect);
            if let Some(hit) = cache.borrow().get(&key) {
                return hit.clone();
            }
            let result = functions::call(self, name, args);
            cache.borrow_mut().insert(key, result.clone());
            return result;
        }
        functions::call(self, name, args)
    }

    pub(crate) fn locale(&self) -> &'a Locale {
        &self.model.locale
    }

    pub(crate) fn eval_top(&mut self, expr: &Expr) -> Value {
        self.eval(expr).unwrap_or_else(Value::Error)
    }

    pub(crate) fn resolve(&self, r: &Ref) -> R<Rect> {
        resolve(self.model, r, self.table, self.row)
    }

    /// Cells of a rectangle, row by row.
    pub(crate) fn cells(&self, rect: Rect) -> impl Iterator<Item = &'a Value> + 'a {
        let all: &'a [Vec<Value>] = self.values;
        let values = &all[rect.table];
        let ncols = self.model.tables[rect.table].ncols;
        (rect.r0..rect.r1)
            .flat_map(move |r| values[r * ncols + rect.c0..=r * ncols + rect.c1].iter())
    }

    /// The `i`-th cell of a rectangle (row by row).
    pub(crate) fn cell_at(&self, rect: Rect, i: usize) -> Option<&'a Value> {
        if i >= rect.len() {
            return None;
        }
        let ncols = self.model.tables[rect.table].ncols;
        let (r, c) = (rect.r0 + i / rect.width(), rect.c0 + i % rect.width());
        let all: &'a [Vec<Value>] = self.values;
        all[rect.table].get(r * ncols + c)
    }

    /// Cell at row/column offset inside a rectangle.
    pub(crate) fn cell_offset(&self, rect: Rect, dr: usize, dc: usize) -> Option<&'a Value> {
        if dc >= rect.width() || rect.r0 + dr >= rect.r1 {
            return None;
        }
        let ncols = self.model.tables[rect.table].ncols;
        let all: &'a [Vec<Value>] = self.values;
        all[rect.table].get((rect.r0 + dr) * ncols + rect.c0 + dc)
    }

    pub(crate) fn arg(&mut self, e: &Expr) -> R<Arg> {
        match e {
            Expr::Ref(r) => Ok(Arg::Range(self.resolve(r)?)),
            other => Ok(Arg::Value(self.eval(other)?)),
        }
    }

    pub(crate) fn eval(&mut self, e: &Expr) -> R<Value> {
        let locale = self.locale();
        match e {
            Expr::Num(n) => Ok(Value::Number(*n)),
            Expr::Str(s) => Ok(Value::Text(s.clone())),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Name(n) => Err(err(ErrorKind::Name, format!("unknown name \"{n}\""))),
            Expr::Ref(r) => {
                let rect = self.resolve(r)?;
                match rect.len() {
                    1 => self.cell_at(rect, 0).map_or(Ok(Value::Blank), cell_value),
                    0 => Err(value_err(format!("{r} is an empty range"))),
                    n => Err(value_err(format!(
                        "{r} is a range of {n} cells; use it inside a function such as SUM"
                    ))),
                }
            }
            Expr::Neg(x) => {
                let v = self.eval(x)?;
                finite(-to_num(&v, locale)?)
            }
            Expr::Percent(x) => {
                let v = self.eval(x)?;
                finite(to_num(&v, locale)? / 100.0)
            }
            Expr::Bin(op, a, b) => {
                let a = self.eval(a)?;
                let b = self.eval(b)?;
                binary(*op, &a, &b, locale)
            }
            Expr::Call(name, args) => match self.call(name, args)? {
                Value::Number(n) => finite(n),
                v => Ok(v),
            },
        }
    }
}

/// A cell's value as a result: error cells propagate their error.
pub(crate) fn cell_value(v: &Value) -> R<Value> {
    match v {
        Value::Error(e) => Err(e.clone()),
        other => Ok(other.clone()),
    }
}

pub(crate) fn finite(n: f64) -> R<Value> {
    if n.is_finite() {
        Ok(Value::Number(if n == 0.0 { 0.0 } else { n }))
    } else {
        Err(value_err("the result is too large to be a number"))
    }
}

fn binary(op: BinOp, a: &Value, b: &Value, locale: &Locale) -> R<Value> {
    let num = |v: &Value| to_num(v, locale);
    match op {
        BinOp::Add => match (a, b) {
            (Value::Date(_), Value::Date(_)) => Err(value_err("two dates can't be added")),
            (Value::Date(date), other) | (other, Value::Date(date)) => date_add(*date, num(other)?),
            _ => finite(num(a)? + num(b)?),
        },
        BinOp::Sub => match (a, b) {
            (Value::Date(end), Value::Date(start)) => finite(days_between(*start, *end)),
            (Value::Date(d), x) => date_add(*d, -num(x)?),
            (_, Value::Date(_)) => Err(value_err("a date can't be subtracted from a number")),
            _ => finite(num(a)? - num(b)?),
        },
        BinOp::Mul => finite(num(a)? * num(b)?),
        BinOp::Div => {
            let (lhs, rhs) = (num(a)?, num(b)?);
            if rhs == 0.0 {
                Err(err(ErrorKind::Div0, "division by zero"))
            } else {
                finite(lhs / rhs)
            }
        }
        BinOp::Pow => {
            let (lhs, rhs) = (num(a)?, num(b)?);
            if lhs == 0.0 && rhs < 0.0 {
                return Err(err(ErrorKind::Div0, "zero raised to a negative power"));
            }
            let r = lhs.powf(rhs);
            if r.is_nan() {
                Err(value_err("the power has no real result"))
            } else {
                finite(r)
            }
        }
        BinOp::Concat => Ok(Value::Text(to_text(a, locale) + &to_text(b, locale))),
        BinOp::Cmp(op) => Ok(Value::Bool(op.test(compare(a, b)))),
    }
}

/// Days from `start` to `end` (fractional with times).
pub(crate) fn days_between(start: NaiveDateTime, end: NaiveDateTime) -> f64 {
    (end - start).num_milliseconds() as f64 / 86_400_000.0
}

pub(crate) fn date_add(d: NaiveDateTime, days: f64) -> R<Value> {
    if !days.is_finite() || days.abs() > 3_650_000.0 {
        return Err(value_err("the date is out of range"));
    }
    let ms = (days * 86_400_000.0).round() as i64;
    d.checked_add_signed(Duration::milliseconds(ms))
        .map(Value::Date)
        .ok_or_else(|| value_err("the date is out of range"))
}

/// Arithmetic view of a value: blank is 0, booleans 1/0, numeric text is read with the locale.
pub(crate) fn to_num(v: &Value, locale: &Locale) -> R<f64> {
    match v {
        Value::Number(n) => Ok(*n),
        Value::Blank => Ok(0.0),
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Value::Text(t) => {
            parse_number(t, locale).ok_or_else(|| value_err(format!("\"{t}\" is not a number")))
        }
        Value::Date(_) => Err(value_err("a date can't be used as a number here")),
        Value::Error(e) => Err(e.clone()),
    }
}

pub(crate) fn to_text(v: &Value, locale: &Locale) -> String {
    match v {
        Value::Text(t) => t.clone(),
        Value::Number(n) => auto_number(*n, locale),
        Value::Bool(true) => "TRUE".to_string(),
        Value::Bool(false) => "FALSE".to_string(),
        Value::Date(d) => auto_date(d),
        Value::Blank => String::new(),
        Value::Error(e) => e.kind.code().to_string(),
    }
}

pub(crate) fn to_bool(v: &Value) -> R<bool> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(*n != 0.0),
        Value::Blank => Ok(false),
        Value::Date(_) => Ok(true),
        Value::Text(t) => match t.trim().to_ascii_lowercase().as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(value_err(format!("\"{t}\" is not TRUE or FALSE"))),
        },
        Value::Error(e) => Err(e.clone()),
    }
}

pub(crate) fn to_date(v: &Value) -> R<NaiveDateTime> {
    match v {
        Value::Date(d) => Ok(*d),
        Value::Text(t) => {
            parse_datetime(t.trim()).ok_or_else(|| value_err(format!("\"{t}\" is not a date")))
        }
        Value::Number(n) => match date_add(crate::eval::epoch(), *n)? {
            Value::Date(d) => Ok(d),
            _ => Err(value_err("not a date")),
        },
        Value::Blank | Value::Bool(_) => Err(value_err("a date is expected")),
        Value::Error(e) => Err(e.clone()),
    }
}

/// 1970-01-01 00:00, the origin of numeric date views.
pub(crate) fn epoch() -> NaiveDateTime {
    chrono::DateTime::UNIX_EPOCH.naive_utc()
}
