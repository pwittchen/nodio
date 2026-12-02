//! nodio-chart — parser for ` ```chart ` blocks and an SVG renderer (SPEC §8.7).
//!
//! PUBLIC CONTRACT — `nodio-core` is written against the items in this file. Do not rename or
//! remove them or change their signatures; adding items is fine.
//!
//! Output rules (so `nodio-core` can embed the SVG and the UI can style / interact with it):
//! - The returned SVG is trusted markup generated here; every piece of user text in it
//!   (titles, labels, values) MUST be XML-escaped.
//! - No inline colors: series use classes `c1` … `c8` (palette index, `colors:` remaps them);
//!   gridlines `grid`, axes `axis`, labels `label`, title `title`, legend `legend`. The app's
//!   CSS maps `c<n>` to `var(--chart-<n>)` for `fill`/`stroke`.
//! - Root: `<svg class="nodio-chart" viewBox="0 0 W H" width="100%" height="H" role="img"
//!   aria-label="…">`, W = 640 (the SVG scales to the preview width), H = spec height.
//! - Every data mark (bar, point, slice) carries `data-tip="<x label> · <series>: <formatted
//!   value>"` for the app's hover tooltip.
//!
//! CSS class conventions (everything the app's stylesheet has to style; no colors are inlined):
//! - `c1` … `c8` — palette slot of a series (or pie slice), always combined with one of:
//!   - `fill`   — filled marks (bars, points, pie / donut slices, area fills, legend swatches):
//!     `.nodio-chart .fill.c<n> { fill: var(--chart-<n>) }`;
//!   - `stroke` — line strokes (line / area outlines, sparklines):
//!     `.stroke.c<n> { stroke: var(--chart-<n>); fill: none }`.
//!     Area fills carry `fill-opacity="0.25"` as an attribute.
//! - `slice`  — pie / donut slices (in addition to `c<n> fill`), e.g. for a `var(--bg)` separator stroke.
//! - `grid`   — hairline gridlines (`stroke: var(--border)`).
//! - `axis`   — the zero baseline / axis line (`stroke: var(--border)`, slightly stronger if wanted).
//! - `label`  — tick labels, category labels and legend text (`fill: var(--text-muted)`).
//! - `title`  — the chart title (`fill: var(--text)`).
//! - `legend` — the `<g>` wrapping legend swatches and texts.
//! - Roots: `nodio-chart` (charts) and `nodio-spark` (sparklines).
//!
//! Font size / weight, stroke widths and `fill="none"` on strokes are set as presentation
//! attributes so the SVG also looks right standalone (Copy SVG); CSS may override them.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::must_use_candidate
)]

mod data;
mod fmt;
mod render;
mod spec;

use nodio_sheet::{EvaluatedTable, Locale};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChartType {
    #[default]
    Bar,
    Hbar,
    Line,
    Area,
    Pie,
    Donut,
    Scatter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    #[default]
    Sum,
    Avg,
    Min,
    Max,
    Count,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Legend {
    #[default]
    Auto,
    Top,
    Bottom,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SortBy {
    #[default]
    None,
    X,
    Y,
}

/// A parsed ` ```chart ` block. Keys are `key: value` lines; `#` starts a comment (outside
/// values that need it, i.e. a `#` preceded by whitespace); unknown keys are ignored.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct ChartSpec {
    pub kind: ChartType,
    /// `data:` — table id / `tableN`; `None` = the nearest table above the block.
    pub data: Option<String>,
    /// `x:` column; `None` = first non-numeric column (or the first column).
    pub x: Option<String>,
    /// `y:` columns (comma-separated); empty = every numeric column except `x`.
    pub y: Vec<String>,
    pub group: Group,
    pub title: Option<String>,
    pub stacked: bool,
    /// px, clamped to 120–600, default 240.
    pub height: u32,
    pub legend: Legend,
    /// `filter: Category = Food` → `("Category", "Food")`; `filter: Amount > 100` →
    /// `("Amount", ">100")` (criterion syntax of `nodio_sheet::matches_criterion`).
    pub filter: Option<(String, String)>,
    pub sort: SortBy,
    pub limit: Option<usize>,
    /// `colors: 1, 3` — 1-based palette indices used for the series in order.
    pub colors: Vec<u8>,
    /// Inline data: `values: 3, 5, 2` (+ `labels: A, B, C`), used instead of a table.
    pub values: Vec<f64>,
    pub labels: Vec<String>,
}

/// A chart problem shown in a small muted error box instead of the chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartError(pub String);

impl std::fmt::Display for ChartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ChartError {}

/// Parse the body of a ` ```chart ` block (without the fences).
///
/// # Errors
/// An unknown `type` / `group` / `legend` / `sort` value or a malformed `height`, `limit`,
/// `filter`, `colors` or `values` (the message names the offending key and value).
pub fn parse_spec(src: &str) -> Result<ChartSpec, ChartError> {
    spec::parse(src)
}

/// Render a chart to SVG. `table` is the resolved data table (`None` when the spec uses inline
/// `values:` or no table was found — then an error unless `values` is set). Values come from
/// the computed cells (`Cell::value`); summary rows are excluded (`EvaluatedTable::data_rows`);
/// labels on marks use the column's format (`nodio_sheet::format_value` with
/// `table.formats[col]`). A date `x` column is sorted chronologically.
/// Errors: unknown column (name it), no numeric data, pie with several series, etc.
///
/// # Errors
/// Unknown column (`unknown column "X" (available: A, B)`), no table, no numeric data, empty
/// data (e.g. after `filter:`), pie / donut with several series or no positive value,
/// scatter without a numeric `x`.
pub fn render(
    spec: &ChartSpec,
    table: Option<&EvaluatedTable>,
    locale: &Locale,
) -> Result<String, ChartError> {
    render::render(spec, table, locale)
}

/// A tiny inline line chart for `=SPARK(…)` cells: `<svg class="nodio-spark" viewBox="0 0 80 18"
/// width="80" height="18">` with a single `c1` polyline (no axes, no text).
pub fn sparkline(values: &[f64]) -> String {
    render::sparkline(values)
}
