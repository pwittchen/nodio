//! Turning a table (or inline `values:`) into chart series: column resolution, filtering,
//! grouping, sorting and limiting.

use std::collections::HashMap;

use nodio_sheet::{Cell, EvaluatedTable, Locale, Value};

use crate::fmt::plain;
use crate::{ChartError, ChartSpec, ChartType, Group, SortBy};

/// One series (a `y` column).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Series {
    pub name: String,
    /// One value per category; `None` = no numeric value.
    pub values: Vec<Option<f64>>,
    /// Column display pattern used to label values.
    pub format: Option<String>,
}

impl Series {
    pub fn format_value(&self, v: f64, locale: &Locale) -> String {
        match &self.format {
            Some(p) => nodio_sheet::format_value(&Value::Number(v), Some(p), locale),
            None => plain(v),
        }
    }
}

/// Chart data after filtering, grouping, sorting and limiting.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Dataset {
    /// Name of the x column (`""` for inline data).
    pub x_name: String,
    /// Category labels (x), formatted.
    pub labels: Vec<String>,
    /// Numeric x per category (used by scatter).
    pub xs: Vec<Option<f64>>,
    pub series: Vec<Series>,
    /// The x column holds dates (already in chronological order).
    pub chronological: bool,
}

/// Numeric view of a value (same rules as `Value::as_number`): numbers as-is, booleans 1/0,
/// dates as days since 1970-01-01; `None` otherwise.
pub(crate) fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) if n.is_finite() => Some(*n),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Date(d) => Some(d.and_utc().timestamp() as f64 / 86_400.0),
        _ => None,
    }
}

fn date_label(v: &Value) -> Option<String> {
    let Value::Date(d) = v else { return None };
    if d.and_utc().timestamp().rem_euclid(86_400) == 0 {
        Some(d.date().to_string())
    } else {
        Some(d.format("%Y-%m-%d %H:%M").to_string())
    }
}

/// Label text of a cell value, with the column pattern when there is one.
fn label(v: &Value, pattern: Option<&str>, locale: &Locale) -> String {
    if let Some(p) = pattern {
        return nodio_sheet::format_value(v, Some(p), locale);
    }
    match v {
        Value::Blank => String::new(),
        Value::Number(n) => plain(*n),
        Value::Text(s) => s.clone(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        Value::Date(_) => date_label(v).unwrap_or_default(),
        Value::Error(e) => e.kind.code().to_string(),
    }
}

pub(crate) fn build(
    spec: &ChartSpec,
    table: Option<&EvaluatedTable>,
    locale: &Locale,
) -> Result<Dataset, ChartError> {
    let mut ds = if spec.values.is_empty() {
        let Some(table) = table else {
            return Err(ChartError(match &spec.data {
                Some(d) => format!("no table \"{d}\" found in this note"),
                None => "no table found above the chart (add a table or set data:)".to_string(),
            }));
        };
        from_table(spec, table, locale)?
    } else {
        inline(spec)
    };
    sort(&mut ds, spec.sort);
    if let Some(limit) = spec.limit {
        ds.truncate(limit);
    }
    if ds.labels.is_empty() {
        return Err(ChartError("no data to chart".to_string()));
    }
    Ok(ds)
}

fn inline(spec: &ChartSpec) -> Dataset {
    let labels: Vec<String> = (0..spec.values.len())
        .map(|i| {
            spec.labels
                .get(i)
                .cloned()
                .unwrap_or_else(|| (i + 1).to_string())
        })
        .collect();
    let xs = labels
        .iter()
        .enumerate()
        .map(|(i, l)| Some(l.parse().unwrap_or((i + 1) as f64)))
        .collect();
    Dataset {
        x_name: String::new(),
        labels,
        xs,
        series: vec![Series {
            name: "Value".to_string(),
            values: spec.values.iter().map(|v| Some(*v)).collect(),
            format: None,
        }],
        chronological: false,
    }
}

fn resolve(table: &EvaluatedTable, name: &str) -> Result<usize, ChartError> {
    table.column(name).ok_or_else(|| {
        let available: Vec<&str> = table.headers.iter().map(String::as_str).collect();
        ChartError(format!(
            "unknown column \"{name}\" (available: {})",
            available.join(", ")
        ))
    })
}

/// More than half of the column's non-blank data cells are numbers.
fn mostly_numeric(rows: &[Vec<Cell>], col: usize) -> bool {
    let (mut numeric, mut filled) = (0usize, 0usize);
    for row in rows {
        let Some(cell) = row.get(col) else { continue };
        if cell.value.is_blank() {
            continue;
        }
        filled += 1;
        if matches!(cell.value, Value::Number(_)) {
            numeric += 1;
        }
    }
    numeric > 0 && numeric * 2 > filled
}

fn cell_value(row: &[Cell], col: usize) -> &Value {
    static BLANK: Value = Value::Blank;
    row.get(col).map_or(&BLANK, |c| &c.value)
}

fn from_table(
    spec: &ChartSpec,
    table: &EvaluatedTable,
    locale: &Locale,
) -> Result<Dataset, ChartError> {
    if table.headers.is_empty() {
        return Err(ChartError(format!("table \"{}\" has no columns", table.id)));
    }
    let all_rows = table.data_rows();
    let ncols = table.headers.len();
    let scatter = spec.kind == ChartType::Scatter;

    let x = match &spec.x {
        Some(name) => resolve(table, name)?,
        None if scatter => (0..ncols)
            .find(|&c| mostly_numeric(all_rows, c))
            .unwrap_or(0),
        None => (0..ncols)
            .find(|&c| !mostly_numeric(all_rows, c))
            .unwrap_or(0),
    };
    let mut ys = Vec::new();
    for name in &spec.y {
        ys.push(resolve(table, name)?);
    }
    if spec.y.is_empty() {
        ys = (0..ncols)
            .filter(|&c| c != x && mostly_numeric(all_rows, c))
            .collect();
    }
    let count_rows = ys.is_empty() && spec.group == Group::Count && !scatter;
    if ys.is_empty() && !count_rows {
        return Err(ChartError(format!(
            "no numeric data to chart (no numeric column besides \"{}\")",
            table.headers[x]
        )));
    }

    let mut rows: Vec<&Vec<Cell>> = all_rows.iter().collect();
    if let Some((col, criterion)) = &spec.filter {
        let c = resolve(table, col)?;
        rows.retain(|r| nodio_sheet::matches_criterion(cell_value(r, c), criterion, locale));
    }

    let has_dates = rows
        .iter()
        .any(|r| matches!(cell_value(r, x), Value::Date(_)));
    let chronological = has_dates
        && rows.iter().all(|r| {
            let v = cell_value(r, x);
            v.is_blank() || matches!(v, Value::Date(_))
        });
    if chronological {
        rows.sort_by(|a, b| match (cell_value(a, x), cell_value(b, x)) {
            (Value::Date(da), Value::Date(db)) => da.cmp(db),
            (Value::Date(_), _) => std::cmp::Ordering::Less,
            (_, Value::Date(_)) => std::cmp::Ordering::Greater,
            _ => std::cmp::Ordering::Equal,
        });
    }

    let x_format = table.formats.get(x).and_then(Option::as_deref);
    let x_label = |r: &[Cell]| label(cell_value(r, x), x_format, locale);

    if scatter {
        return scatter_points(table, &rows, x, &ys, chronological, &x_label);
    }

    let groups = group_rows(spec.group, &rows, &x_label);
    let series: Vec<Series> = if count_rows {
        vec![Series {
            name: "Count".to_string(),
            values: groups.iter().map(|(_, g)| Some(g.len() as f64)).collect(),
            format: None,
        }]
    } else {
        ys.iter()
            .map(|&c| Series {
                name: table.headers[c].clone(),
                values: groups
                    .iter()
                    .map(|(_, g)| aggregate(spec.group, g, c))
                    .collect(),
                format: if spec.group == Group::Count {
                    None
                } else {
                    table.formats.get(c).cloned().flatten()
                },
            })
            .collect()
    };
    let xs = groups
        .iter()
        .map(|(_, g)| g.first().and_then(|r| num(cell_value(r, x))))
        .collect();
    let ds = Dataset {
        x_name: table.headers[x].clone(),
        labels: groups.into_iter().map(|(l, _)| l).collect(),
        xs,
        series,
        chronological,
    };
    if !count_rows {
        check_numeric(&ds, table, &ys)?;
    }
    Ok(ds)
}

/// Group rows by x label (first-occurrence order); `Group::None` keeps every row.
fn group_rows<'a>(
    group: Group,
    rows: &[&'a Vec<Cell>],
    x_label: &dyn Fn(&[Cell]) -> String,
) -> Vec<(String, Vec<&'a Vec<Cell>>)> {
    let mut groups: Vec<(String, Vec<&Vec<Cell>>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for r in rows {
        let l = x_label(r);
        if group == Group::None {
            groups.push((l, vec![*r]));
            continue;
        }
        if let Some(&i) = index.get(&l) {
            groups[i].1.push(r);
        } else {
            index.insert(l.clone(), groups.len());
            groups.push((l, vec![*r]));
        }
    }
    groups
}

fn scatter_points(
    table: &EvaluatedTable,
    rows: &[&Vec<Cell>],
    x: usize,
    ys: &[usize],
    chronological: bool,
    x_label: &dyn Fn(&[Cell]) -> String,
) -> Result<Dataset, ChartError> {
    let xs: Vec<Option<f64>> = rows.iter().map(|r| num(cell_value(r, x))).collect();
    if xs.iter().all(Option::is_none) {
        return Err(ChartError(format!(
            "scatter needs a numeric x column (\"{}\" has no numbers)",
            table.headers[x]
        )));
    }
    let series = ys
        .iter()
        .map(|&c| Series {
            name: table.headers[c].clone(),
            values: rows.iter().map(|r| num(cell_value(r, c))).collect(),
            format: table.formats.get(c).cloned().flatten(),
        })
        .collect();
    let ds = Dataset {
        x_name: table.headers[x].clone(),
        labels: rows.iter().map(|r| x_label(r)).collect(),
        xs,
        series,
        chronological,
    };
    check_numeric(&ds, table, ys)?;
    Ok(ds)
}

fn check_numeric(ds: &Dataset, table: &EvaluatedTable, ys: &[usize]) -> Result<(), ChartError> {
    if ds.labels.is_empty() {
        return Ok(());
    }
    if ds
        .series
        .iter()
        .all(|s| s.values.iter().all(Option::is_none))
    {
        let names: Vec<String> = ys
            .iter()
            .map(|&c| format!("\"{}\"", table.headers[c]))
            .collect();
        return Err(ChartError(format!(
            "no numeric data in {}",
            names.join(", ")
        )));
    }
    Ok(())
}

fn aggregate(group: Group, rows: &[&Vec<Cell>], col: usize) -> Option<f64> {
    if group == Group::Count {
        return Some(
            rows.iter()
                .filter(|r| !cell_value(r, col).is_blank())
                .count() as f64,
        );
    }
    let nums: Vec<f64> = rows
        .iter()
        .filter_map(|r| num(cell_value(r, col)))
        .collect();
    if nums.is_empty() {
        return None;
    }
    Some(match group {
        Group::Sum | Group::None | Group::Count => nums.iter().sum(),
        Group::Avg => nums.iter().sum::<f64>() / nums.len() as f64,
        Group::Min => nums.iter().copied().fold(f64::INFINITY, f64::min),
        Group::Max => nums.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    })
}

impl Dataset {
    fn truncate(&mut self, n: usize) {
        self.labels.truncate(n);
        self.xs.truncate(n);
        for s in &mut self.series {
            s.values.truncate(n);
        }
    }

    fn permute(&mut self, order: &[usize]) {
        self.labels = order.iter().map(|&i| self.labels[i].clone()).collect();
        self.xs = order.iter().map(|&i| self.xs[i]).collect();
        for s in &mut self.series {
            s.values = order.iter().map(|&i| s.values[i]).collect();
        }
    }
}

fn sort(ds: &mut Dataset, by: SortBy) {
    let mut order: Vec<usize> = (0..ds.labels.len()).collect();
    match by {
        SortBy::None => return,
        SortBy::X if ds.chronological => return,
        SortBy::X => {
            let numeric: Option<Vec<f64>> = if ds.xs.iter().all(Option::is_some) {
                Some(ds.xs.iter().map(|x| x.unwrap_or_default()).collect())
            } else {
                ds.labels
                    .iter()
                    .map(|l| l.trim().parse::<f64>().ok())
                    .collect()
            };
            match numeric {
                Some(keys) => order.sort_by(|&a, &b| keys[a].total_cmp(&keys[b])),
                None => order.sort_by_cached_key(|&i| ds.labels[i].to_lowercase()),
            }
        }
        SortBy::Y => {
            let Some(first) = ds.series.first() else {
                return;
            };
            let key = |i: usize| first.values[i].unwrap_or(f64::NEG_INFINITY);
            order.sort_by(|&a, &b| key(b).total_cmp(&key(a)));
        }
    }
    ds.permute(&order);
}
