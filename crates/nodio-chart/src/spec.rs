//! Parser for the body of a ` ```chart ` block (SPEC §8.7).

use crate::{ChartError, ChartSpec, ChartType, Group, Legend, SortBy};

pub(crate) const DEFAULT_HEIGHT: u32 = 240;
pub(crate) const MIN_HEIGHT: u32 = 120;
pub(crate) const MAX_HEIGHT: u32 = 600;

pub(crate) fn parse(src: &str) -> Result<ChartSpec, ChartError> {
    let mut spec = ChartSpec {
        height: DEFAULT_HEIGHT,
        ..ChartSpec::default()
    };
    for line in src.lines() {
        let line = strip_comment(line).trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_lowercase();
        let value = value.trim();
        apply(&mut spec, &key, value)?;
    }
    Ok(spec)
}

fn apply(spec: &mut ChartSpec, key: &str, value: &str) -> Result<(), ChartError> {
    match key {
        "type" => spec.kind = parse_type(value)?,
        "data" => spec.data = non_empty(value),
        "x" => spec.x = non_empty(value),
        "y" => spec.y = list(value),
        "group" => spec.group = parse_group(value)?,
        "title" => spec.title = non_empty(value),
        "stacked" => spec.stacked = parse_bool(key, value)?,
        "height" => spec.height = parse_height(value)?,
        "legend" => spec.legend = parse_legend(value)?,
        "filter" => spec.filter = parse_filter(value)?,
        "sort" => spec.sort = parse_sort(value)?,
        "limit" => {
            spec.limit = if value.is_empty() {
                None
            } else {
                Some(value.parse().map_err(|_| {
                    err(format!(
                        "invalid limit \"{value}\" (expected a whole number)"
                    ))
                })?)
            };
        }
        "colors" | "colours" => spec.colors = parse_colors(value)?,
        "values" => spec.values = parse_values(value)?,
        "labels" => spec.labels = list(value),
        _ => {}
    }
    Ok(())
}

/// Drop a `#` comment: a `#` at the start of the line or preceded by whitespace.
fn strip_comment(line: &str) -> &str {
    let mut prev_ws = true;
    for (i, ch) in line.char_indices() {
        if ch == '#' && prev_ws {
            return &line[..i];
        }
        prev_ws = ch.is_whitespace();
    }
    line
}

fn err(msg: String) -> ChartError {
    ChartError(msg)
}

fn non_empty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn parse_type(value: &str) -> Result<ChartType, ChartError> {
    Ok(match value.to_lowercase().as_str() {
        "bar" | "column" => ChartType::Bar,
        "hbar" => ChartType::Hbar,
        "line" => ChartType::Line,
        "area" => ChartType::Area,
        "pie" => ChartType::Pie,
        "donut" | "doughnut" => ChartType::Donut,
        "scatter" => ChartType::Scatter,
        _ => {
            return Err(err(format!(
                "unknown chart type \"{value}\" (expected bar, hbar, line, area, pie, donut or scatter)"
            )));
        }
    })
}

fn parse_group(value: &str) -> Result<Group, ChartError> {
    Ok(match value.to_lowercase().as_str() {
        "sum" => Group::Sum,
        "avg" | "average" | "mean" => Group::Avg,
        "min" => Group::Min,
        "max" => Group::Max,
        "count" => Group::Count,
        "none" => Group::None,
        _ => {
            return Err(err(format!(
                "unknown group \"{value}\" (expected sum, avg, min, max, count or none)"
            )));
        }
    })
}

fn parse_legend(value: &str) -> Result<Legend, ChartError> {
    Ok(match value.to_lowercase().as_str() {
        "auto" => Legend::Auto,
        "top" => Legend::Top,
        "bottom" => Legend::Bottom,
        "none" | "off" | "false" | "hide" | "hidden" => Legend::None,
        _ => {
            return Err(err(format!(
                "unknown legend \"{value}\" (expected auto, top, bottom or none)"
            )));
        }
    })
}

fn parse_sort(value: &str) -> Result<SortBy, ChartError> {
    Ok(match value.to_lowercase().as_str() {
        "x" => SortBy::X,
        "y" => SortBy::Y,
        "none" | "" => SortBy::None,
        _ => {
            return Err(err(format!(
                "unknown sort \"{value}\" (expected x, y or none)"
            )));
        }
    })
}

fn parse_bool(key: &str, value: &str) -> Result<bool, ChartError> {
    match value.to_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" | "" => Ok(false),
        _ => Err(err(format!(
            "invalid {key} \"{value}\" (expected true or false)"
        ))),
    }
}

fn parse_height(value: &str) -> Result<u32, ChartError> {
    let v = value.trim_end_matches("px").trim();
    let h: f64 = v.parse().map_err(|_| {
        err(format!(
            "invalid height \"{value}\" (expected a number of pixels)"
        ))
    })?;
    if !h.is_finite() {
        return Err(err(format!(
            "invalid height \"{value}\" (expected a number of pixels)"
        )));
    }
    let h = h
        .round()
        .clamp(f64::from(MIN_HEIGHT), f64::from(MAX_HEIGHT)) as u32;
    Ok(h)
}

/// `Category = Food` → `("Category", "Food")`, `Amount > 100` → `("Amount", ">100")`,
/// `Kind != x` / `Kind <> x` → `("Kind", "<>x")`.
fn parse_filter(value: &str) -> Result<Option<(String, String)>, ChartError> {
    if value.is_empty() {
        return Ok(None);
    }
    let invalid = || {
        err(format!(
            "invalid filter \"{value}\" (expected e.g. Category = Food or Amount > 100)"
        ))
    };
    let pos = value.find(['=', '<', '>', '!']).ok_or_else(invalid)?;
    let rest = &value[pos..];
    let (op, len) = ["<>", ">=", "<=", "!=", "==", "=", ">", "<"]
        .iter()
        .find(|op| rest.starts_with(*op))
        .map(|op| (*op, op.len()))
        .ok_or_else(invalid)?;
    let col = value[..pos].trim();
    let rhs = unquote(rest[len..].trim());
    if col.is_empty() {
        return Err(invalid());
    }
    let criterion = match op {
        "=" | "==" => rhs.to_string(),
        "!=" | "<>" => format!("<>{rhs}"),
        _ => format!("{op}{rhs}"),
    };
    Ok(Some((col.to_string(), criterion)))
}

fn unquote(s: &str) -> &str {
    for q in ['"', '\''] {
        if s.len() >= 2 && s.starts_with(q) && s.ends_with(q) {
            return &s[1..s.len() - 1];
        }
    }
    s
}

fn parse_colors(value: &str) -> Result<Vec<u8>, ChartError> {
    list(value)
        .iter()
        .map(|c| match c.parse::<u8>() {
            Ok(n @ 1..=8) => Ok(n),
            _ => Err(err(format!(
                "invalid color \"{c}\" (expected palette indices 1–8)"
            ))),
        })
        .collect()
}

fn parse_values(value: &str) -> Result<Vec<f64>, ChartError> {
    list(value)
        .iter()
        .map(|v| {
            let cleaned: String = v
                .chars()
                .filter(|c| !c.is_whitespace() && *c != '_')
                .collect();
            cleaned
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| err(format!("invalid number \"{v}\" in values")))
        })
        .collect()
}
