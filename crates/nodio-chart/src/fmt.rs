//! Small formatting helpers: XML escaping, compact SVG numbers, value labels and nice ticks.

use std::fmt::Write as _;

/// Escape text for XML element content and attribute values.
pub(crate) fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A number for an SVG attribute: at most two decimals, trailing zeros trimmed.
pub(crate) fn n(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    let r = if r == 0.0 { 0.0 } else { r };
    trim_zeros(format!("{r:.2}"))
}

fn trim_zeros(s: String) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// Plain number formatting (mirrors `nodio_sheet::format_value` with no pattern): integers
/// as-is, other numbers with up to four decimals, trailing zeros trimmed.
pub(crate) fn plain(v: f64) -> String {
    if !v.is_finite() {
        return String::new();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return format!("{v:.0}");
    }
    let s = trim_zeros(format!("{v:.4}"));
    if s == "-0" { "0".to_string() } else { s }
}

/// Compact axis label: `950`, `1.2k`, `3.4M`, `2B`, `0.25`.
pub(crate) fn compact(v: f64) -> String {
    let a = v.abs();
    let (scaled, suffix) = if a >= 1e9 {
        (v / 1e9, "B")
    } else if a >= 1e6 {
        (v / 1e6, "M")
    } else if a >= 1e3 {
        (v / 1e3, "k")
    } else {
        return plain(v);
    };
    let s = trim_zeros(format!("{:.1}", (scaled * 10.0).round() / 10.0));
    format!("{s}{suffix}")
}

/// "Nice" tick values (steps of 1, 2 or 5 × 10^n) covering `lo..=hi`, about `target` ticks.
pub(crate) fn nice_ticks(lo: f64, hi: f64, target: usize) -> Vec<f64> {
    let (mut lo, mut hi) = (lo, hi);
    if !(lo.is_finite() && hi.is_finite()) {
        lo = 0.0;
        hi = 1.0;
    }
    if (hi - lo).abs() < f64::EPSILON {
        if hi == 0.0 {
            hi = 1.0;
        } else if hi > 0.0 {
            lo = 0.0;
        } else {
            hi = 0.0;
        }
    }
    let target = target.max(2) as f64;
    let step = nice_step((hi - lo) / target);
    let start = (lo / step).floor();
    let end = (hi / step).ceil();
    let count = (end - start).round() as usize;
    (0..=count)
        .map(|i| clean((start + i as f64) * step))
        .collect()
}

fn nice_step(raw: f64) -> f64 {
    let exp = raw.log10().floor();
    let base = 10f64.powf(exp);
    let f = raw / base;
    let nf = if f <= 1.0 {
        1.0
    } else if f <= 2.0 {
        2.0
    } else if f <= 5.0 {
        5.0
    } else {
        10.0
    };
    nf * base
}

/// Remove float noise such as `0.30000000000000004`.
fn clean(v: f64) -> f64 {
    let r: f64 = format!("{v:.10}").parse().unwrap_or(v);
    if r == 0.0 { 0.0 } else { r }
}

/// Approximate rendered width of `s` at 11px in the system UI font.
pub(crate) fn text_width(s: &str) -> f64 {
    s.chars().count() as f64 * 6.2
}

/// Truncate to at most `max` characters, ending with an ellipsis when cut.
pub(crate) fn truncate(s: &str, max: usize) -> String {
    let max = max.max(2);
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out = out.trim_end().to_string();
    out.push('…');
    out
}

/// Percent with at most one decimal: `25`, `33.3`.
pub(crate) fn percent(frac: f64) -> String {
    let mut s = String::new();
    let _ = write!(s, "{:.1}", frac * 100.0);
    trim_zeros(s)
}
