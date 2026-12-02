//! Display formats (SPEC §8.5).

use chrono::{Datelike, NaiveDateTime, Timelike};

use crate::{Locale, Value};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub(crate) fn format_value(value: &Value, pattern: Option<&str>, locale: &Locale) -> String {
    let pattern = pattern.map(str::trim).filter(|p| !p.is_empty());
    match value {
        Value::Blank => String::new(),
        Value::Text(s) => s.clone(),
        Value::Bool(true) => "TRUE".to_string(),
        Value::Bool(false) => "FALSE".to_string(),
        Value::Error(e) => e.kind.code().to_string(),
        Value::Number(x) => format_number(*x, pattern, locale),
        Value::Date(d) => match pattern.and_then(|p| p.strip_prefix("date:")) {
            Some(p) => format_date(d, p),
            None => auto_date(d),
        },
    }
}

/// `true` for the `bar` pattern.
pub(crate) fn is_bar(pattern: Option<&str>) -> bool {
    pattern.is_some_and(|p| p.trim().eq_ignore_ascii_case("bar"))
}

fn format_number(x: f64, pattern: Option<&str>, locale: &Locale) -> String {
    let Some(p) = pattern else {
        return auto_number(x, locale);
    };
    if p == "#" || p.starts_with("date:") {
        return auto_number(x, locale);
    }
    if p.eq_ignore_ascii_case("bar") {
        return format!("{}%", fixed(x * 100.0, 0, 0, locale));
    }
    let Some(start) = p.find(['0', '#']) else {
        return auto_number(x, locale);
    };
    let core_len = p[start..]
        .find(|c: char| !matches!(c, '0' | '#' | '.' | ','))
        .unwrap_or(p.len() - start);
    let (prefix, core, suffix) = (
        &p[..start],
        &p[start..start + core_len],
        &p[start + core_len..],
    );
    let percent = suffix.contains('%') || prefix.contains('%');
    let v = if percent { x * 100.0 } else { x };
    let decimal_at = core.find('.').or_else(|| {
        if locale.decimal == ',' {
            core.rfind(',')
        } else {
            None
        }
    });
    let (min_dec, max_dec) = match decimal_at {
        Some(i) => {
            let frac = &core[i + 1..];
            let zeros = frac.chars().filter(|&c| c == '0').count();
            (zeros, zeros + frac.chars().filter(|&c| c == '#').count())
        }
        None => (0, 0),
    };
    let body = if decimal_at.is_none() && !core.contains('0') {
        auto_number(v.abs(), locale)
    } else {
        fixed(v.abs(), min_dec, max_dec, locale)
    };
    let negative = v < 0.0 && body.chars().any(|c| c.is_ascii_digit() && c != '0');
    format!("{}{prefix}{body}{suffix}", if negative { "-" } else { "" })
}

/// Round half away from zero to `digits` decimals, tolerant of binary representation error
/// (`2.675` → `2.68`).
pub(crate) fn round_to(x: f64, digits: i32) -> f64 {
    if !x.is_finite() || digits > 15 {
        return x;
    }
    let factor = 10f64.powi(digits.max(-300));
    let scaled = x * factor;
    if !scaled.is_finite() || scaled.abs() >= 1e15 {
        return x;
    }
    // Nudge away from zero by a relative 1e-12 so that 267.49999999999997 rounds like 267.5.
    let snapped = scaled + scaled * 1e-12;
    let r = snapped.round() / factor;
    if r == 0.0 { 0.0 } else { r }
}

/// Fixed decimals with locale separators and thousands grouping; trailing zeros beyond
/// `min_dec` trimmed (for `#` placeholders).
fn fixed(x: f64, min_dec: usize, max_dec: usize, locale: &Locale) -> String {
    let max_dec = max_dec.min(15);
    let min_dec = min_dec.min(max_dec);
    let rounded = round_to(x, i32::try_from(max_dec).unwrap_or(15));
    let s = format!("{:.*}", max_dec, rounded.abs());
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), f.to_string()),
        None => (s, String::new()),
    };
    let mut frac = frac;
    while frac.len() > min_dec && frac.ends_with('0') {
        frac.pop();
    }
    let mut out = String::new();
    if rounded < 0.0 {
        out.push('-');
    }
    out.push_str(&group(&int, locale.thousands));
    if !frac.is_empty() {
        out.push(locale.decimal);
        out.push_str(&frac);
    }
    out
}

fn group(int: &str, sep: char) -> String {
    let digits: Vec<char> = int.chars().collect();
    let mut out = String::with_capacity(int.len() + int.len() / 3);
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(*c);
    }
    out
}

/// Automatic number display: integers as-is, other numbers with up to 4 decimals trimmed
/// (tiny numbers keep 4 significant digits).
pub(crate) fn auto_number(x: f64, locale: &Locale) -> String {
    if !x.is_finite() {
        return "#VALUE!".to_string();
    }
    if x.fract() == 0.0 {
        return if x == 0.0 {
            "0".to_string()
        } else {
            format!("{x:.0}")
        };
    }
    let mut decimals = 4usize;
    if x.abs() < 0.000_05 {
        let magnitude = x.abs().log10().floor();
        let needed = 3.0 - magnitude;
        if needed > 20.0 {
            return format!("{x:e}").replace('.', &locale.decimal.to_string());
        }
        decimals = needed as usize;
    }
    let s = format!(
        "{:.*}",
        decimals,
        round_to(x, i32::try_from(decimals).unwrap_or(4))
    );
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        &s
    };
    let s = if s == "-0" { "0" } else { s };
    s.replace('.', &locale.decimal.to_string())
}

pub(crate) fn auto_date(d: &NaiveDateTime) -> String {
    if d.time() == chrono::NaiveTime::MIN {
        d.format("%Y-%m-%d").to_string()
    } else {
        d.format("%Y-%m-%d %H:%M").to_string()
    }
}

/// Date pattern tokens: `YYYY`, `YY`, `MMMM`, `MMM`, `MM`, `M`, `DD`, `D`, `HH`, `H`, `mm`, `ss`.
fn format_date(d: &NaiveDateTime, pattern: &str) -> String {
    const TOKENS: [&str; 12] = [
        "YYYY", "YY", "MMMM", "MMM", "MM", "M", "DD", "D", "HH", "H", "mm", "ss",
    ];
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(ch) = rest.chars().next() {
        let Some(tok) = TOKENS.iter().find(|t| rest.starts_with(**t)) else {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
            continue;
        };
        let month = MONTHS[d.month0() as usize];
        match *tok {
            "YYYY" => push_fmt(&mut out, format_args!("{:04}", d.year())),
            "YY" => push_fmt(&mut out, format_args!("{:02}", d.year().rem_euclid(100))),
            "MMMM" => out.push_str(month),
            "MMM" => out.push_str(&month[..3]),
            "MM" => push_fmt(&mut out, format_args!("{:02}", d.month())),
            "M" => out.push_str(&d.month().to_string()),
            "DD" => push_fmt(&mut out, format_args!("{:02}", d.day())),
            "D" => out.push_str(&d.day().to_string()),
            "HH" => push_fmt(&mut out, format_args!("{:02}", d.hour())),
            "H" => out.push_str(&d.hour().to_string()),
            "mm" => push_fmt(&mut out, format_args!("{:02}", d.minute())),
            _ => push_fmt(&mut out, format_args!("{:02}", d.second())),
        }
        rest = &rest[tok.len()..];
    }
    out
}

fn push_fmt(out: &mut String, args: std::fmt::Arguments<'_>) {
    use std::fmt::Write;
    let _ = out.write_fmt(args);
}

pub(crate) fn parse_format_attr(attr: &str) -> Vec<(String, String)> {
    let attr = attr.trim();
    let attr = attr
        .strip_prefix('"')
        .and_then(|a| a.strip_suffix('"'))
        .unwrap_or(attr);
    attr.split(';')
        .filter_map(|part| {
            let (name, pattern) = part.split_once(':')?;
            let (name, pattern) = (name.trim(), pattern.trim());
            (!name.is_empty() && !pattern.is_empty())
                .then(|| (name.to_string(), pattern.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn f(x: f64, p: Option<&str>) -> String {
        format_value(&Value::Number(x), p, &Locale::default())
    }

    #[test]
    fn automatic() {
        assert_eq!(f(1200.0, None), "1200");
        assert_eq!(f(-3.0, None), "-3");
        assert_eq!(f(0.0, None), "0");
        assert_eq!(f(1_234_567.0, None), "1234567");
        assert_eq!(f(1.0 / 3.0, None), "0.3333");
        assert_eq!(f(2.5, None), "2.5");
        assert_eq!(f(0.1 + 0.2, None), "0.3");
        assert_eq!(f(0.000_012_34, None), "0.00001234");
        assert_eq!(f(-0.000_01, Some("#")), "-0.00001");
        assert_eq!(f(1e20, None), "100000000000000000000");
        assert_eq!(
            format_value(
                &Value::Number(2.5),
                None,
                &Locale {
                    decimal: ',',
                    thousands: '.'
                }
            ),
            "2,5"
        );
    }

    #[test]
    fn fixed_patterns() {
        assert_eq!(f(1234.5, Some("0.00")), "1,234.50");
        assert_eq!(f(1234.5, Some("0")), "1,235");
        assert_eq!(f(2.675, Some("0.00")), "2.68");
        assert_eq!(f(0.125, Some("0.00")), "0.13");
        assert_eq!(f(-1234.5, Some("0.0")), "-1,234.5");
        assert_eq!(f(-0.001, Some("0.00")), "0.00");
        assert_eq!(f(1.5, Some("0.0#")), "1.5");
        assert_eq!(f(1.555, Some("0.0#")), "1.56");
        let eu = Locale {
            decimal: ',',
            thousands: '.',
        };
        assert_eq!(
            format_value(&Value::Number(1234.5), Some("0.00 €"), &eu),
            "1.234,50 €"
        );
        assert_eq!(
            format_value(&Value::Number(1234.5), Some("0,00 €"), &eu),
            "1.234,50 €"
        );
    }

    #[test]
    fn percent_prefix_suffix_bar() {
        assert_eq!(f(0.25, Some("0%")), "25%");
        assert_eq!(f(0.256, Some("0.0%")), "25.6%");
        assert_eq!(f(1200.0, Some("0.00 €")), "1,200.00 €");
        assert_eq!(f(5.0, Some("$0")), "$5");
        assert_eq!(f(-5.0, Some("$0")), "-$5");
        assert_eq!(f(12.0, Some("0 km")), "12 km");
        assert_eq!(f(12.25, Some("# km")), "12.25 km");
        assert_eq!(f(0.5, Some("bar")), "50%");
        assert_eq!(f(3.5, Some("#")), "3.5");
        assert_eq!(f(3.5, Some("km")), "3.5");
    }

    #[test]
    fn dates() {
        let d = NaiveDate::from_ymd_opt(2024, 3, 5)
            .unwrap()
            .and_hms_opt(9, 7, 0)
            .unwrap();
        let v = Value::Date(d);
        let l = Locale::default();
        assert_eq!(format_value(&v, None, &l), "2024-03-05 09:07");
        assert_eq!(format_value(&v, Some("date:YYYY-MM-DD"), &l), "2024-03-05");
        assert_eq!(format_value(&v, Some("date:D MMM YYYY"), &l), "5 Mar 2024");
        assert_eq!(
            format_value(&v, Some("date:MMMM D, YY HH:mm"), &l),
            "March 5, 24 09:07"
        );
        assert_eq!(format_value(&v, Some("date:M/D"), &l), "3/5");
        let midnight = Value::Date(
            NaiveDate::from_ymd_opt(2024, 3, 5)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        );
        assert_eq!(format_value(&midnight, Some("0.00"), &l), "2024-03-05");
    }

    #[test]
    fn other_values() {
        let l = Locale::default();
        assert_eq!(format_value(&Value::Blank, Some("0.00"), &l), "");
        assert_eq!(format_value(&Value::Bool(true), None, &l), "TRUE");
        assert_eq!(format_value(&Value::Text("x".into()), Some("0%"), &l), "x");
    }

    #[test]
    fn format_attr() {
        assert_eq!(
            parse_format_attr("Amount: 0.00 €; Share: 0%"),
            vec![
                ("Amount".to_string(), "0.00 €".to_string()),
                ("Share".to_string(), "0%".to_string())
            ]
        );
        assert_eq!(
            parse_format_attr("\"Due: date:YYYY-MM-DD;;bad; :x\""),
            vec![("Due".to_string(), "date:YYYY-MM-DD".to_string())]
        );
        assert_eq!(parse_format_attr(""), Vec::<(String, String)>::new());
    }
}
