//! SVG rendering of charts.

use std::f64::consts::PI;
use std::fmt::Write as _;

use nodio_sheet::{EvaluatedTable, Locale};

use crate::data::{self, Dataset};
use crate::fmt::{compact, esc, n, nice_ticks, percent, text_width, truncate};
use crate::spec::{DEFAULT_HEIGHT, MAX_HEIGHT, MIN_HEIGHT};
use crate::{ChartError, ChartSpec, ChartType, Legend};

/// viewBox width of every chart.
pub(crate) const WIDTH: f64 = 640.0;
const FONT: &str = "-apple-system, BlinkMacSystemFont, system-ui, sans-serif";
const LEGEND_ROW: f64 = 18.0;
const X_LABEL_SPACE: f64 = 20.0;

/// A rectangle in viewBox coordinates.
#[derive(Debug, Clone, Copy)]
struct Area {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Area {
    fn width(&self) -> f64 {
        self.x1 - self.x0
    }
    fn height(&self) -> f64 {
        self.y1 - self.y0
    }
}

/// Everything a chart body needs to draw itself.
struct Ctx<'a> {
    spec: &'a ChartSpec,
    ds: &'a Dataset,
    locale: &'a Locale,
    out: String,
}

impl Ctx<'_> {
    fn push(&mut self, s: &str) {
        self.out.push_str(s);
        self.out.push('\n');
    }

    /// Palette class number of series (or pie slice) `i`.
    fn color(&self, i: usize) -> u8 {
        palette(self.spec, i)
    }

    fn tip(&self, cat: usize, series: usize, v: f64) -> String {
        let s = &self.ds.series[series];
        esc(&format!(
            "{} · {}: {}",
            self.ds.labels[cat],
            s.name,
            s.format_value(v, self.locale)
        ))
    }
}

pub(crate) fn palette(spec: &ChartSpec, i: usize) -> u8 {
    spec.colors.get(i).copied().unwrap_or((i % 8) as u8 + 1)
}

pub(crate) fn height(spec: &ChartSpec) -> u32 {
    if spec.height == 0 {
        DEFAULT_HEIGHT
    } else {
        spec.height.clamp(MIN_HEIGHT, MAX_HEIGHT)
    }
}

fn kind_name(kind: ChartType) -> &'static str {
    match kind {
        ChartType::Bar => "Bar",
        ChartType::Hbar => "Horizontal bar",
        ChartType::Line => "Line",
        ChartType::Area => "Area",
        ChartType::Pie => "Pie",
        ChartType::Donut => "Donut",
        ChartType::Scatter => "Scatter",
    }
}

pub(crate) fn render(
    spec: &ChartSpec,
    table: Option<&EvaluatedTable>,
    locale: &Locale,
) -> Result<String, ChartError> {
    let ds = data::build(spec, table, locale)?;
    check_pie(spec, &ds)?;
    let h = f64::from(height(spec));
    let mut ctx = Ctx {
        spec,
        ds: &ds,
        locale,
        out: String::new(),
    };
    ctx.push(&format!(
        "<svg class=\"nodio-chart\" viewBox=\"0 0 {w} {hh}\" width=\"100%\" height=\"{hh}\" role=\"img\" aria-label=\"{a}\" \
         xmlns=\"http://www.w3.org/2000/svg\" font-family=\"{FONT}\" font-size=\"11\">",
        w = n(WIDTH),
        hh = n(h),
        a = esc(&aria_label(spec, &ds))
    ));

    let mut top = 4.0;
    if let Some(title) = &spec.title {
        ctx.push(&format!(
            "<text class=\"title\" x=\"2\" y=\"15\" font-size=\"13\" font-weight=\"600\">{}</text>",
            esc(&truncate(title, 90))
        ));
        top = 26.0;
    }
    let (top, bottom) = legend(&mut ctx, top, h - 4.0);

    let plot = Area {
        x0: 0.0,
        y0: top,
        x1: WIDTH,
        y1: bottom,
    };
    match spec.kind {
        ChartType::Bar | ChartType::Line | ChartType::Area => cartesian(&mut ctx, plot),
        ChartType::Hbar => hbar(&mut ctx, plot),
        ChartType::Pie | ChartType::Donut => pie_chart(&mut ctx, plot),
        ChartType::Scatter => scatter(&mut ctx, plot),
    }
    ctx.out.push_str("</svg>");
    Ok(ctx.out)
}

fn is_pie(spec: &ChartSpec) -> bool {
    matches!(spec.kind, ChartType::Pie | ChartType::Donut)
}

fn check_pie(spec: &ChartSpec, ds: &Dataset) -> Result<(), ChartError> {
    if !is_pie(spec) {
        return Ok(());
    }
    if ds.series.len() > 1 {
        let names: Vec<&str> = ds.series.iter().map(|s| s.name.as_str()).collect();
        return Err(ChartError(format!(
            "{} charts take one series (got {}: {})",
            kind_name(spec.kind).to_lowercase(),
            names.len(),
            names.join(", ")
        )));
    }
    if !ds.series[0].values.iter().flatten().any(|v| *v > 0.0) {
        return Err(ChartError("no positive values to chart".to_string()));
    }
    Ok(())
}

fn aria_label(spec: &ChartSpec, ds: &Dataset) -> String {
    if let Some(title) = &spec.title {
        return title.clone();
    }
    let names: Vec<&str> = ds.series.iter().map(|s| s.name.as_str()).collect();
    let by = if ds.x_name.is_empty() {
        String::new()
    } else {
        format!(" by {}", ds.x_name)
    };
    format!("{} chart: {}{by}", kind_name(spec.kind), names.join(", "))
}

/// Draw the legend (when shown) and return the remaining `(top, bottom)` of the chart area.
fn legend(ctx: &mut Ctx, mut top: f64, mut bottom: f64) -> (f64, f64) {
    let (spec, ds) = (ctx.spec, ctx.ds);
    let pie = is_pie(spec);
    let entries: Vec<(String, u8)> = if pie {
        let values = &ds.series[0].values;
        ds.labels
            .iter()
            .enumerate()
            .filter(|(i, _)| values[*i].is_some_and(|v| v > 0.0))
            .map(|(i, l)| (l.clone(), ctx.color(i)))
            .collect()
    } else {
        ds.series
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.clone(), ctx.color(i)))
            .collect()
    };
    let show_legend = match spec.legend {
        Legend::None => false,
        Legend::Auto => entries.len() > 1 || pie,
        Legend::Top | Legend::Bottom => !entries.is_empty(),
    };
    if show_legend {
        let rows = layout_legend(&entries);
        let height = rows.last().map_or(0.0, |r| r.1 + 1.0) * LEGEND_ROW;
        let y = if spec.legend == Legend::Bottom {
            bottom -= height + 4.0;
            bottom + 8.0
        } else {
            let y = top;
            top += height + 6.0;
            y
        };
        let mut g = String::from("<g class=\"legend\">");
        for ((name, color), (x, row)) in entries.iter().zip(&rows) {
            let ty = y + row * LEGEND_ROW;
            let _ = write!(
                g,
                "\n<rect class=\"c{color} fill\" x=\"{}\" y=\"{}\" width=\"8\" height=\"8\" rx=\"2\"/>\
                 <text class=\"label\" x=\"{}\" y=\"{}\">{}</text>",
                n(*x),
                n(ty + 2.0),
                n(x + 12.0),
                n(ty + 10.0),
                esc(&truncate(name, 24))
            );
        }
        g.push_str("\n</g>");
        ctx.push(&g);
    }
    (top, bottom)
}

/// Positions `(x, row)` of legend items, wrapping rows to the chart width.
fn layout_legend(entries: &[(String, u8)]) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(entries.len());
    let (mut x, mut row) = (2.0, 0.0);
    for (name, _) in entries {
        let w = 12.0 + text_width(&truncate(name, 24)) + 14.0;
        if x > 2.0 && x + w > WIDTH - 2.0 {
            x = 2.0;
            row += 1.0;
        }
        out.push((x, row));
        x += w;
    }
    out
}

/// A linear value scale from a tick list.
#[derive(Debug, Clone)]
struct Scale {
    ticks: Vec<f64>,
    lo: f64,
    hi: f64,
    p0: f64,
    p1: f64,
}

impl Scale {
    fn new(lo: f64, hi: f64, target: usize, p0: f64, p1: f64) -> Self {
        let ticks = nice_ticks(lo, hi, target);
        let lo = ticks.first().copied().unwrap_or(0.0);
        let hi = ticks.last().copied().unwrap_or(1.0);
        Self {
            ticks,
            lo,
            hi,
            p0,
            p1,
        }
    }

    fn at(&self, v: f64) -> f64 {
        let span = if self.hi > self.lo {
            self.hi - self.lo
        } else {
            1.0
        };
        self.p0 + (v - self.lo) / span * (self.p1 - self.p0)
    }

    /// Position of the zero baseline (clamped into the domain).
    fn base(&self) -> f64 {
        self.at(0.0_f64.clamp(self.lo, self.hi))
    }

    fn label_width(&self) -> f64 {
        self.ticks
            .iter()
            .map(|t| text_width(&compact(*t)))
            .fold(0.0, f64::max)
    }
}

/// Min / max of the plotted values (stack totals when stacked).
fn extent(ds: &Dataset, stacked: bool) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    if stacked {
        for i in 0..ds.labels.len() {
            let (mut pos, mut neg) = (0.0, 0.0);
            for s in &ds.series {
                match s.values[i] {
                    Some(v) if v >= 0.0 => pos += v,
                    Some(v) => neg += v,
                    None => {}
                }
            }
            lo = lo.min(neg);
            hi = hi.max(pos);
        }
    } else {
        for v in ds.series.iter().flat_map(|s| s.values.iter().flatten()) {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
    }
    if lo > hi { (0.0, 1.0) } else { (lo, hi) }
}

/// Domain including the zero baseline (bars, areas) or, for lines, only when the data
/// is not far from zero anyway.
fn domain(ds: &Dataset, stacked: bool, force_zero: bool) -> (f64, f64) {
    let (lo, hi) = extent(ds, stacked);
    if force_zero || (lo > 0.0 && lo <= hi * 0.5) || (hi < 0.0 && hi >= lo * 0.5) {
        (lo.min(0.0), hi.max(0.0))
    } else {
        (lo, hi)
    }
}

fn tick_target(len: f64, per: f64, max: usize) -> usize {
    ((len / per) as usize).clamp(3, max)
}

/// Horizontal gridlines with y tick labels on the left.
fn y_grid(ctx: &mut Ctx, scale: &Scale, x0: f64, x1: f64) {
    for t in &scale.ticks {
        let y = scale.at(*t);
        ctx.push(&format!(
            "<line class=\"grid\" x1=\"{}\" y1=\"{y}\" x2=\"{}\" y2=\"{y}\" stroke-width=\"1\" shape-rendering=\"crispEdges\"/>",
            n(x0),
            n(x1),
            y = n(y)
        ));
        ctx.push(&format!(
            "<text class=\"label\" x=\"{}\" y=\"{}\" text-anchor=\"end\">{}</text>",
            n(x0 - 6.0),
            n(y + 3.5),
            esc(&compact(*t))
        ));
    }
}

fn h_axis(ctx: &mut Ctx, y: f64, x0: f64, x1: f64) {
    ctx.push(&format!(
        "<line class=\"axis\" x1=\"{}\" y1=\"{y}\" x2=\"{}\" y2=\"{y}\" stroke-width=\"1\" shape-rendering=\"crispEdges\"/>",
        n(x0),
        n(x1),
        y = n(y)
    ));
}

/// Category labels along the x axis, truncated and thinned to avoid overlap. `edge`: the
/// first / last label are anchored to the plot edges (line and area charts).
fn x_labels(ctx: &mut Ctx, positions: &[f64], spacing: f64, y: f64, edge: bool) {
    let labels = &ctx.ds.labels;
    let longest = labels.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let fit = ((spacing - 6.0) / 6.2).floor().max(0.0) as usize;
    let (max_chars, step) = if fit >= 6 || fit >= longest {
        (fit.min(16), 1)
    } else {
        let chars = longest.min(10);
        let w = chars as f64 * 6.2;
        (
            chars,
            ((w + 8.0) / spacing.max(1.0)).ceil().max(1.0) as usize,
        )
    };
    let last = labels.len().saturating_sub(1);
    let mut items = String::new();
    for (i, (l, x)) in labels.iter().zip(positions).enumerate() {
        if i % step != 0 {
            continue;
        }
        let anchor = match (edge && last > 0, i) {
            (true, 0) => "start",
            (true, i) if i == last => "end",
            _ => "middle",
        };
        let _ = writeln!(
            items,
            "<text class=\"label\" x=\"{}\" y=\"{}\" text-anchor=\"{anchor}\">{}</text>",
            n(*x),
            n(y),
            esc(&truncate(l, max_chars))
        );
    }
    ctx.out.push_str(&items);
}

/// Vertical bars, lines and areas: categories along x, values along y.
fn cartesian(ctx: &mut Ctx, area: Area) {
    let spec = ctx.spec;
    let ds = ctx.ds;
    let kind = spec.kind;
    let stacked = spec.stacked && kind != ChartType::Line && ds.series.len() > 1;
    let (lo, hi) = domain(ds, stacked, kind != ChartType::Line);
    let plot_y0 = area.y0 + 6.0;
    let plot_y1 = area.y1 - X_LABEL_SPACE;
    let scale = Scale::new(
        lo,
        hi,
        tick_target(plot_y1 - plot_y0, 45.0, 6),
        plot_y1,
        plot_y0,
    );
    let x0 = area.x0 + (scale.label_width() + 10.0).max(24.0);
    let x1 = area.x1 - 8.0;
    y_grid(ctx, &scale, x0, x1);

    let count = ds.labels.len();
    let label_y = plot_y1 + 15.0;
    if kind == ChartType::Bar {
        let band = (x1 - x0) / count as f64;
        bars(ctx, &scale, x0, band, stacked, false);
        h_axis(ctx, scale.base(), x0, x1);
        let positions: Vec<f64> = (0..count).map(|i| x0 + band * (i as f64 + 0.5)).collect();
        x_labels(ctx, &positions, band, label_y, false);
        return;
    }

    // Lines and areas run edge to edge.
    let spacing = if count > 1 {
        (x1 - x0) / (count - 1) as f64
    } else {
        x1 - x0
    };
    let xs: Vec<f64> = (0..count)
        .map(|i| {
            if count > 1 {
                x0 + spacing * i as f64
            } else {
                f64::midpoint(x0, x1)
            }
        })
        .collect();
    h_axis(ctx, scale.base(), x0, x1);
    lines_and_areas(ctx, &scale, &xs, stacked);
    x_labels(ctx, &xs, spacing, label_y, count > 1);
}

/// Area fills (when `type: area`), line strokes and point markers.
fn lines_and_areas(ctx: &mut Ctx, scale: &Scale, xs: &[f64], stacked: bool) {
    let ds = ctx.ds;
    let kind = ctx.spec.kind;
    let count = xs.len();
    let mut lines = Vec::with_capacity(ds.series.len());
    if kind == ChartType::Area {
        let mut below = vec![0.0; count];
        for (si, s) in ds.series.iter().enumerate() {
            let top: Vec<f64> = (0..count)
                .map(|i| {
                    let v = s.values[i].unwrap_or(0.0);
                    if stacked { below[i] + v } else { v }
                })
                .collect();
            let base: Vec<f64> = if stacked {
                below.clone()
            } else {
                vec![0.0; count]
            };
            let mut d = String::new();
            for i in 0..count {
                let _ = write!(
                    d,
                    "{}{} {}",
                    if i == 0 { "M" } else { "L" },
                    n(xs[i]),
                    n(scale.at(top[i]))
                );
            }
            for i in (0..count).rev() {
                let _ = write!(d, "L{} {}", n(xs[i]), n(scale.at(base[i])));
            }
            d.push('Z');
            ctx.push(&format!(
                "<path class=\"c{} fill\" fill-opacity=\"0.25\" d=\"{d}\"/>",
                ctx.color(si)
            ));
            lines.push(top.into_iter().map(Some).collect::<Vec<_>>());
            if stacked {
                below = lines
                    .last()
                    .map(|l| l.iter().map(|v| v.unwrap_or(0.0)).collect())
                    .unwrap_or_default();
            }
        }
    } else {
        lines = ds.series.iter().map(|s| s.values.clone()).collect();
    }
    for (si, line) in lines.iter().enumerate() {
        let mut d = String::new();
        let mut pen_down = false;
        for (i, v) in line.iter().enumerate() {
            match v {
                Some(v) => {
                    let _ = write!(
                        d,
                        "{}{} {}",
                        if pen_down { "L" } else { "M" },
                        n(xs[i]),
                        n(scale.at(*v))
                    );
                    pen_down = true;
                }
                None => pen_down = false,
            }
        }
        if !d.is_empty() {
            ctx.push(&format!(
                "<path class=\"c{} stroke\" fill=\"none\" stroke-width=\"1.75\" stroke-linejoin=\"round\" stroke-linecap=\"round\" d=\"{d}\"/>",
                ctx.color(si)
            ));
        }
    }
    let r = if count > 40 { "1.75" } else { "2.5" };
    for (si, line) in lines.iter().enumerate() {
        for (i, v) in line.iter().enumerate() {
            let (Some(pos), Some(own)) = (v, ds.series[si].values[i]) else {
                continue;
            };
            ctx.push(&format!(
                "<circle class=\"c{} fill\" cx=\"{}\" cy=\"{}\" r=\"{r}\" data-tip=\"{}\"/>",
                ctx.color(si),
                n(xs[i]),
                n(scale.at(*pos)),
                ctx.tip(i, si, own)
            ));
        }
    }
}

/// Bars along bands starting at `start` (`band` px each); values mapped by `scale`.
/// `horizontal`: bands run top to bottom and values left to right.
fn bars(ctx: &mut Ctx, scale: &Scale, start: f64, band: f64, stacked: bool, horizontal: bool) {
    let ds = ctx.ds;
    let ns = ds.series.len();
    let (bar_w, slots) = if stacked {
        ((band * 0.6).min(56.0), 1)
    } else {
        ((band * 0.72 / ns as f64).min(48.0), ns)
    };
    let gap = if slots > 1 {
        (bar_w * 0.12).min(2.0)
    } else {
        0.0
    };
    let rx = if stacked { "" } else { " rx=\"2\"" };
    for i in 0..ds.labels.len() {
        let group_start = start + band * i as f64 + (band - bar_w * slots as f64) / 2.0;
        let (mut pos, mut neg) = (0.0, 0.0);
        for (si, s) in ds.series.iter().enumerate() {
            let Some(v) = s.values[i] else { continue };
            let (from, to) = if stacked {
                let acc = if v >= 0.0 { &mut pos } else { &mut neg };
                let from = *acc;
                *acc += v;
                (from, *acc)
            } else {
                (0.0, v)
            };
            let offset = if stacked {
                group_start
            } else {
                group_start + bar_w * si as f64
            };
            let (p_from, p_to) = (scale.at(from), scale.at(to));
            let (vmin, vlen) = (p_from.min(p_to), (p_from - p_to).abs());
            let rect = if horizontal {
                [vmin, offset + gap / 2.0, vlen, bar_w - gap]
            } else {
                [offset + gap / 2.0, vmin, bar_w - gap, vlen]
            };
            ctx.push(&format!(
                "<rect class=\"c{} fill\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{rx} data-tip=\"{}\"/>",
                ctx.color(si),
                n(rect[0]),
                n(rect[1]),
                n(rect[2]),
                n(rect[3]),
                ctx.tip(i, si, v)
            ));
        }
    }
}

/// Horizontal bars: categories top to bottom, values left to right.
fn hbar(ctx: &mut Ctx, area: Area) {
    let ds = ctx.ds;
    let stacked = ctx.spec.stacked && ds.series.len() > 1;
    let (lo, hi) = domain(ds, stacked, true);
    let longest = ds
        .labels
        .iter()
        .map(|l| truncate(l, 22))
        .map(|l| text_width(&l))
        .fold(0.0, f64::max);
    let x0 = area.x0 + longest.min(WIDTH * 0.35) + 10.0;
    let x1 = area.x1 - 12.0;
    let y0 = area.y0 + 2.0;
    let y1 = area.y1 - X_LABEL_SPACE;
    let scale = Scale::new(lo, hi, tick_target(x1 - x0, 90.0, 8), x0, x1);
    for t in &scale.ticks {
        let x = scale.at(*t);
        ctx.push(&format!(
            "<line class=\"grid\" x1=\"{x}\" y1=\"{}\" x2=\"{x}\" y2=\"{}\" stroke-width=\"1\" shape-rendering=\"crispEdges\"/>",
            n(y0),
            n(y1),
            x = n(x)
        ));
        ctx.push(&format!(
            "<text class=\"label\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
            n(x),
            n(y1 + 15.0),
            esc(&compact(*t))
        ));
    }
    let count = ds.labels.len();
    let band = (y1 - y0) / count as f64;
    bars(ctx, &scale, y0, band, stacked, true);
    let base = scale.base();
    ctx.push(&format!(
        "<line class=\"axis\" x1=\"{x}\" y1=\"{}\" x2=\"{x}\" y2=\"{}\" stroke-width=\"1\" shape-rendering=\"crispEdges\"/>",
        n(y0),
        n(y1),
        x = n(base)
    ));
    let max_chars = (((x0 - area.x0 - 9.0) / 6.2).floor() as usize).max(3);
    let step = (14.0 / band).ceil().max(1.0) as usize;
    for (i, l) in ds.labels.iter().enumerate() {
        if i % step != 0 {
            continue;
        }
        ctx.push(&format!(
            "<text class=\"label\" x=\"{}\" y=\"{}\" text-anchor=\"end\">{}</text>",
            n(x0 - 8.0),
            n(y0 + band * (i as f64 + 0.5) + 3.5),
            esc(&truncate(l, max_chars))
        ));
    }
}

/// A point on a circle; angle 0 = 12 o'clock, clockwise.
fn polar(cx: f64, cy: f64, r: f64, a: f64) -> (f64, f64) {
    (cx + r * a.sin(), cy - r * a.cos())
}

/// Path of a wedge (`ri == 0`) or ring segment between angles `a0..a1`; segments over half a
/// turn are split so full circles draw correctly.
fn arc_path(cx: f64, cy: f64, r: f64, ri: f64, a0: f64, a1: f64) -> String {
    if a1 - a0 > PI {
        let mid = f64::midpoint(a0, a1);
        return format!(
            "{}{}",
            arc_path(cx, cy, r, ri, a0, mid),
            arc_path(cx, cy, r, ri, mid, a1)
        );
    }
    let (ox0, oy0) = polar(cx, cy, r, a0);
    let (ox1, oy1) = polar(cx, cy, r, a1);
    let (outer_r, ox0, oy0, ox1, oy1) = (n(r), n(ox0), n(oy0), n(ox1), n(oy1));
    if ri > 0.0 {
        let (ix0, iy0) = polar(cx, cy, ri, a0);
        let (ix1, iy1) = polar(cx, cy, ri, a1);
        let inner_r = n(ri);
        format!(
            "M{ox0} {oy0}A{outer_r} {outer_r} 0 0 1 {ox1} {oy1}L{} {}A{inner_r} {inner_r} 0 0 0 {} {}Z",
            n(ix1),
            n(iy1),
            n(ix0),
            n(iy0)
        )
    } else {
        format!(
            "M{} {}L{ox0} {oy0}A{outer_r} {outer_r} 0 0 1 {ox1} {oy1}Z",
            n(cx),
            n(cy)
        )
    }
}

fn pie_chart(ctx: &mut Ctx, area: Area) {
    let ds = ctx.ds;
    let s = &ds.series[0];
    let total: f64 = s.values.iter().flatten().filter(|v| **v > 0.0).sum();
    let r = (area.width().min(area.height()) / 2.0 - 4.0).max(10.0);
    let ri = if ctx.spec.kind == ChartType::Donut {
        r * 0.6
    } else {
        0.0
    };
    let (cx, cy) = (
        f64::midpoint(area.x0, area.x1),
        f64::midpoint(area.y0, area.y1),
    );
    let mut a = 0.0;
    for (i, v) in s.values.iter().enumerate() {
        let Some(v) = v.filter(|v| *v > 0.0) else {
            continue;
        };
        let frac = v / total;
        let a1 = a + frac * 2.0 * PI;
        let tip = esc(&format!(
            "{} · {}: {} ({}%)",
            ds.labels[i],
            s.name,
            s.format_value(v, ctx.locale),
            percent(frac)
        ));
        ctx.push(&format!(
            "<path class=\"c{} fill slice\" d=\"{}\" data-tip=\"{tip}\"/>",
            ctx.color(i),
            arc_path(cx, cy, r, ri, a, a1)
        ));
        a = a1;
    }
}

fn scatter(ctx: &mut Ctx, area: Area) {
    let ds = ctx.ds;
    let (ylo, yhi) = domain(ds, false, false);
    let xs: Vec<f64> = ds.xs.iter().flatten().copied().collect();
    let xlo = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let xhi = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let plot_y0 = area.y0 + 6.0;
    let plot_y1 = area.y1 - X_LABEL_SPACE;
    let yscale = Scale::new(
        ylo,
        yhi,
        tick_target(plot_y1 - plot_y0, 45.0, 6),
        plot_y1,
        plot_y0,
    );
    let x0 = area.x0 + (yscale.label_width() + 10.0).max(24.0);
    let x1 = area.x1 - 12.0;
    let xscale = Scale::new(xlo, xhi, tick_target(x1 - x0, 80.0, 8), x0 + 4.0, x1 - 4.0);
    y_grid(ctx, &yscale, x0, x1);
    h_axis(ctx, plot_y1, x0, x1);
    for t in &xscale.ticks {
        ctx.push(&format!(
            "<text class=\"label\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
            n(xscale.at(*t)),
            n(plot_y1 + 15.0),
            esc(&compact(*t))
        ));
    }
    for (si, s) in ds.series.iter().enumerate() {
        for (i, (x, y)) in ds.xs.iter().zip(&s.values).enumerate() {
            let (Some(x), Some(y)) = (x, y) else { continue };
            ctx.push(&format!(
                "<circle class=\"c{} fill\" cx=\"{}\" cy=\"{}\" r=\"3.5\" data-tip=\"{}\"/>",
                ctx.color(si),
                n(xscale.at(*x)),
                n(yscale.at(*y)),
                ctx.tip(i, si, *y)
            ));
        }
    }
}

/// `=SPARK(…)` cell chart.
pub(crate) fn sparkline(values: &[f64]) -> String {
    const W: f64 = 80.0;
    const H: f64 = 18.0;
    const PAD: f64 = 1.5;
    let mut out = String::from(
        "<svg class=\"nodio-spark\" viewBox=\"0 0 80 18\" width=\"80\" height=\"18\" xmlns=\"http://www.w3.org/2000/svg\">",
    );
    let vals: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if !vals.is_empty() {
        let lo = vals.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let y = |v: f64| {
            if hi > lo {
                H - PAD - (v - lo) / (hi - lo) * (H - 2.0 * PAD)
            } else {
                H / 2.0
            }
        };
        let points: Vec<String> = if vals.len() == 1 {
            vec![
                format!("{},{}", n(PAD), n(y(vals[0]))),
                format!("{},{}", n(W - PAD), n(y(vals[0]))),
            ]
        } else {
            let step = (W - 2.0 * PAD) / (vals.len() - 1) as f64;
            vals.iter()
                .enumerate()
                .map(|(i, v)| format!("{},{}", n(PAD + step * i as f64), n(y(*v))))
                .collect()
        };
        let _ = write!(
            out,
            "<polyline class=\"c1 stroke\" fill=\"none\" stroke-width=\"1.25\" stroke-linejoin=\"round\" stroke-linecap=\"round\" points=\"{}\"/>",
            points.join(" ")
        );
    }
    out.push_str("</svg>");
    out
}
