//! Parsing of literal cell contents (SPEC §8.4 "Values").

use chrono::{NaiveDate, NaiveDateTime};

use crate::markdown::strip_inline;
use crate::{Locale, Value};

/// Currency symbols and codes accepted before or after a number.
const CURRENCIES: &[&str] = &[
    "€", "$", "£", "¥", "₹", "₽", "₴", "₺", "₪", "₩", "₿", "zł", "Kč", "kr", "Fr", "US$", "PLN",
    "USD", "EUR", "GBP", "CHF", "JPY", "CNY", "CZK", "SEK", "NOK", "DKK", "HUF", "CAD", "AUD",
    "NZD", "INR", "RUB", "UAH", "BRL", "MXN", "ZAR", "KRW", "SGD", "HKD", "TRY", "ILS", "RON",
    "BGN",
];

pub(crate) fn parse_cell(text: &str, locale: &Locale) -> Value {
    let stripped = strip_inline(text);
    let s = stripped.trim();
    if s.is_empty() {
        return Value::Blank;
    }
    if let Some(b) = parse_bool(s) {
        return Value::Bool(b);
    }
    if let Some(d) = parse_datetime(s) {
        return Value::Date(d);
    }
    if let Some(n) = parse_number(s, locale) {
        return Value::Number(n);
    }
    Value::Text(s.to_string())
}

pub(crate) fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_lowercase().as_str() {
        "[x]" | "true" | "yes" | "✓" | "✔" => Some(true),
        "[ ]" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// ISO `YYYY-MM-DD`, `YYYY-MM-DD HH:MM` (also with `T` and optional `:SS`).
pub(crate) fn parse_datetime(s: &str) -> Option<NaiveDateTime> {
    let b = s.as_bytes();
    if !matches!(b.len(), 10 | 16 | 19) {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<u32> {
        let part = &b[from..to];
        if part.iter().all(u8::is_ascii_digit) {
            std::str::from_utf8(part).ok()?.parse().ok()
        } else {
            None
        }
    };
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let date = NaiveDate::from_ymd_opt(i32::try_from(num(0, 4)?).ok()?, num(5, 7)?, num(8, 10)?)?;
    if b.len() == 10 {
        return date.and_hms_opt(0, 0, 0);
    }
    if !matches!(b[10], b' ' | b'T') || b[13] != b':' {
        return None;
    }
    let secs = if b.len() == 19 {
        if b[16] != b':' {
            return None;
        }
        num(17, 19)?
    } else {
        0
    };
    date.and_hms_opt(num(11, 13)?, num(14, 16)?, secs)
}

fn take_sign(s: &str) -> (bool, &str) {
    if let Some(rest) = s.strip_prefix('-').or_else(|| s.strip_prefix('−')) {
        (true, rest.trim_start())
    } else if let Some(rest) = s.strip_prefix('+') {
        (false, rest.trim_start())
    } else {
        (false, s)
    }
}

/// Parse a number with locale separators, currency and `%` (SPEC §8.4).
pub(crate) fn parse_number(text: &str, locale: &Locale) -> Option<f64> {
    let s = text.trim();
    let (neg1, mut s) = take_sign(s);
    let mut currency = false;
    if let Some(c) = CURRENCIES.iter().find(|c| s.starts_with(**c)) {
        s = s[c.len()..].trim_start();
        currency = true;
    }
    let (neg2, mut s) = take_sign(s);
    if neg1 && neg2 {
        return None;
    }
    let mut percent = false;
    if let Some(rest) = s.strip_suffix('%') {
        s = rest.trim_end();
        percent = true;
    }
    if !currency
        && !percent
        && let Some(c) = CURRENCIES.iter().find(|c| s.ends_with(**c))
    {
        s = s[..s.len() - c.len()].trim_end();
    }
    let n = parse_plain(s, locale)?;
    let n = if percent { n / 100.0 } else { n };
    let n = if neg1 || neg2 { -n } else { n };
    n.is_finite().then_some(n)
}

/// Digits with thousands groups, one decimal mark and an optional exponent.
fn parse_plain(s: &str, locale: &Locale) -> Option<f64> {
    let is_thousands = |c: char| {
        c != locale.decimal
            && (c == locale.thousands || matches!(c, ' ' | '\'' | '\u{a0}' | '\u{202f}' | '’'))
    };
    let (mantissa, exponent) = match s.find(['e', 'E']) {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    let (int_part, frac_part) = match mantissa.find(locale.decimal) {
        Some(i) => (
            &mantissa[..i],
            Some(&mantissa[i + locale.decimal.len_utf8()..]),
        ),
        None => (mantissa, None),
    };
    let mut canonical = String::with_capacity(s.len());
    let groups: Vec<&str> = int_part.split(is_thousands).collect();
    for (i, g) in groups.iter().enumerate() {
        if !g.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let ok = match (groups.len(), i) {
            (1, _) => true,
            (_, 0) => (1..=3).contains(&g.len()),
            _ => g.len() == 3,
        };
        if !ok {
            return None;
        }
        canonical.push_str(g);
    }
    if let Some(frac) = frac_part {
        if !frac.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        if canonical.is_empty() && frac.is_empty() {
            return None;
        }
        canonical.push('.');
        canonical.push_str(frac);
    }
    if canonical.is_empty() || canonical == "." {
        return None;
    }
    if let Some(exp) = exponent {
        let digits = exp.strip_prefix(['+', '-']).unwrap_or(exp);
        if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        canonical.push('e');
        canonical.push_str(exp);
    }
    canonical.parse::<f64>().ok().filter(|n| n.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn eu() -> Locale {
        Locale {
            decimal: ',',
            thousands: '.',
        }
    }

    fn num(s: &str) -> Option<f64> {
        parse_number(s, &Locale::default())
    }

    #[test]
    fn numbers_default_locale() {
        assert_eq!(num("1200"), Some(1200.0));
        assert_eq!(num("430.5"), Some(430.5));
        assert_eq!(num("-3"), Some(-3.0));
        assert_eq!(num("+3"), Some(3.0));
        assert_eq!(num("1,234.5"), Some(1234.5));
        assert_eq!(num("1 234"), Some(1234.0));
        assert_eq!(num("1'234"), Some(1234.0));
        assert_eq!(num("1 234 567.25"), Some(1_234_567.25));
        assert_eq!(num(".5"), Some(0.5));
        assert_eq!(num("1e3"), Some(1000.0));
        assert_eq!(num("1,23"), None);
        assert_eq!(num("12a"), None);
        assert_eq!(num("1.2.3"), None);
        assert_eq!(num(""), None);
        assert_eq!(num("-"), None);
        assert_eq!(num("."), None);
        assert_eq!(num("1e999"), None);
    }

    #[test]
    fn numbers_comma_decimal_locale() {
        let l = eu();
        assert_eq!(parse_number("1.234,5", &l), Some(1234.5));
        assert_eq!(parse_number("12,75", &l), Some(12.75));
        assert_eq!(parse_number("1 234,5", &l), Some(1234.5));
        assert_eq!(parse_number("1'234", &l), Some(1234.0));
        assert_eq!(parse_number("1.5", &l), None);
        assert_eq!(parse_number("12,5 zł", &l), Some(12.5));
    }

    #[test]
    fn numbers_currency_and_percent() {
        assert_eq!(num("12 €"), Some(12.0));
        assert_eq!(num("€12"), Some(12.0));
        assert_eq!(num("$5"), Some(5.0));
        assert_eq!(num("-$5"), Some(-5.0));
        assert_eq!(num("$-5"), Some(-5.0));
        assert_eq!(num("PLN 10"), Some(10.0));
        assert_eq!(num("10 PLN"), Some(10.0));
        assert_eq!(num("10zł"), Some(10.0));
        assert_eq!(num("USD 1,000.50"), Some(1000.5));
        assert_eq!(num("15%"), Some(0.15));
        assert_eq!(num("15 %"), Some(0.15));
        assert_eq!(num("XYZ 10"), None);
        assert_eq!(num("$"), None);
    }

    #[test]
    fn cells() {
        let l = Locale::default();
        assert_eq!(parse_cell("", &l), Value::Blank);
        assert_eq!(parse_cell("  ", &l), Value::Blank);
        assert_eq!(parse_cell("**12**", &l), Value::Number(12.0));
        assert_eq!(parse_cell("`x`", &l), Value::Text("x".into()));
        assert_eq!(
            parse_cell("[Food](http://x)", &l),
            Value::Text("Food".into())
        );
        assert_eq!(parse_cell("[x]", &l), Value::Bool(true));
        assert_eq!(parse_cell("[X]", &l), Value::Bool(true));
        assert_eq!(parse_cell("[ ]", &l), Value::Bool(false));
        assert_eq!(parse_cell("TRUE", &l), Value::Bool(true));
        assert_eq!(parse_cell("yes", &l), Value::Bool(true));
        assert_eq!(parse_cell("✓", &l), Value::Bool(true));
        assert_eq!(parse_cell("No", &l), Value::Bool(false));
        assert_eq!(parse_cell("false", &l), Value::Bool(false));
        let d = NaiveDate::from_ymd_opt(2024, 3, 15).unwrap();
        assert_eq!(
            parse_cell("2024-03-15", &l),
            Value::Date(d.and_hms_opt(0, 0, 0).unwrap())
        );
        assert_eq!(
            parse_cell("2024-03-15 14:30", &l),
            Value::Date(d.and_hms_opt(14, 30, 0).unwrap())
        );
        assert_eq!(
            parse_cell("2024-02-30", &l),
            Value::Text("2024-02-30".into())
        );
        assert_eq!(parse_cell("Rent", &l), Value::Text("Rent".into()));
        assert_eq!(parse_cell("żółć ✨", &l), Value::Text("żółć ✨".into()));
    }
}
