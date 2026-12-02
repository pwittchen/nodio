//! Value comparison and Excel-style criteria (`">100"`, `"Food"`, `TRUE`).

use std::cmp::Ordering;

use crate::literal::parse_cell;
use crate::{Locale, Value};

/// Comparison operator of a formula or criterion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub(crate) fn test(self, ord: Ordering) -> bool {
        match self {
            CmpOp::Eq => ord == Ordering::Equal,
            CmpOp::Ne => ord != Ordering::Equal,
            CmpOp::Lt => ord == Ordering::Less,
            CmpOp::Le => ord != Ordering::Greater,
            CmpOp::Gt => ord == Ordering::Greater,
            CmpOp::Ge => ord != Ordering::Less,
        }
    }
}

/// Numbers are equal when they agree to ~12 significant digits (`0.1 + 0.2 = 0.3`).
pub(crate) fn cmp_f64(a: f64, b: f64) -> Ordering {
    let scale = a.abs().max(b.abs()).max(1.0);
    if (a - b).abs() <= scale * 1e-12 {
        Ordering::Equal
    } else {
        a.partial_cmp(&b).unwrap_or(Ordering::Equal)
    }
}

fn rank(v: &Value) -> u8 {
    match v {
        Value::Number(_) | Value::Date(_) | Value::Blank => 0,
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        Value::Error(_) => 3,
    }
}

/// Total order used by `=`, `<`, … : blank acts as the other side's zero value; numbers
/// (and dates) < text < booleans; text compares case-insensitively.
pub(crate) fn compare(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Blank, Value::Blank) => Ordering::Equal,
        (Value::Blank, Value::Text(t)) => "".cmp(t.as_str()),
        (Value::Text(t), Value::Blank) => t.as_str().cmp(""),
        (Value::Blank, Value::Bool(x)) => false.cmp(x),
        (Value::Bool(x), Value::Blank) => x.cmp(&false),
        (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Date(x), Value::Date(y)) => x.cmp(y),
        _ if rank(a) == 0 && rank(b) == 0 => {
            cmp_f64(a.as_number().unwrap_or(0.0), b.as_number().unwrap_or(0.0))
        }
        _ => rank(a).cmp(&rank(b)),
    }
}

/// Exact match used by `LOOKUP`: same kind of value and equal.
pub(crate) fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Blank, Value::Blank) => true,
        (Value::Error(_) | Value::Blank, _) | (_, Value::Error(_) | Value::Blank) => false,
        _ => rank(a) == rank(b) && compare(a, b) == Ordering::Equal,
    }
}

fn split_op(c: &str) -> (CmpOp, &str) {
    for (prefix, op) in [
        (">=", CmpOp::Ge),
        ("<=", CmpOp::Le),
        ("<>", CmpOp::Ne),
        ("!=", CmpOp::Ne),
        (">", CmpOp::Gt),
        ("<", CmpOp::Lt),
        ("=", CmpOp::Eq),
    ] {
        if let Some(rest) = c.strip_prefix(prefix) {
            return (op, rest);
        }
    }
    (CmpOp::Eq, c)
}

pub(crate) fn matches_criterion(value: &Value, criterion: &str, locale: &Locale) -> bool {
    let (op, rest) = split_op(criterion.trim());
    let target = parse_cell(rest, locale);
    matches_target(value, op, &target)
}

/// Match a cell value against a criterion given as a value (`COUNTIF(B, 5)`, `COUNTIF(B, TRUE)`).
pub(crate) fn matches_value(value: &Value, criterion: &Value, locale: &Locale) -> bool {
    match criterion {
        Value::Text(s) => matches_criterion(value, s, locale),
        other => matches_target(value, CmpOp::Eq, other),
    }
}

fn matches_target(value: &Value, op: CmpOp, target: &Value) -> bool {
    if matches!(value, Value::Error(_)) {
        return false;
    }
    let is_blank = match value {
        Value::Blank => true,
        Value::Text(t) => t.is_empty(),
        _ => false,
    };
    let ord = match (target, value) {
        (Value::Blank, _) => {
            return match op {
                CmpOp::Eq => is_blank,
                CmpOp::Ne => !is_blank,
                _ => false,
            };
        }
        (Value::Text(pattern), Value::Text(text)) if matches!(op, CmpOp::Eq | CmpOp::Ne) => {
            let hit = wildcard_match(&pattern.to_lowercase(), &text.to_lowercase());
            return (op == CmpOp::Eq) == hit;
        }
        (Value::Number(_), Value::Number(_))
        | (Value::Date(_), Value::Date(_))
        | (Value::Text(_), Value::Text(_))
        | (Value::Bool(_), Value::Bool(_)) => compare(value, target),
        _ => return op == CmpOp::Ne,
    };
    op.test(ord)
}

/// Case-sensitive glob with `*`, `?` and `~` escapes (callers lowercase both sides).
fn wildcard_match(pattern: &str, text: &str) -> bool {
    #[derive(Clone, Copy, PartialEq)]
    enum P {
        Lit(char),
        Any,
        One,
    }
    let mut pat = Vec::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        pat.push(match c {
            '~' => P::Lit(chars.next().unwrap_or('~')),
            '*' => P::Any,
            '?' => P::One,
            c => P::Lit(c),
        });
    }
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pat.get(p) {
            Some(P::Any) => {
                star = Some((p, t));
                p += 1;
            }
            Some(P::One) => {
                p += 1;
                t += 1;
            }
            Some(P::Lit(c)) if *c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    p = sp + 1;
                    t = st + 1;
                    star = Some((sp, st + 1));
                }
                None => return false,
            },
        }
    }
    pat[p.min(pat.len())..].iter().all(|x| *x == P::Any)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(v: &Value, c: &str) -> bool {
        matches_criterion(v, c, &Locale::default())
    }

    #[test]
    fn numeric_criteria() {
        assert!(m(&Value::Number(150.0), ">100"));
        assert!(!m(&Value::Number(100.0), ">100"));
        assert!(m(&Value::Number(100.0), ">=100"));
        assert!(m(&Value::Number(5.0), "<=5"));
        assert!(m(&Value::Number(5.0), "5"));
        assert!(m(&Value::Number(5.0), "=5"));
        assert!(m(&Value::Number(4.0), "<>5"));
        assert!(!m(&Value::Text("Food".into()), ">100"));
        assert!(m(&Value::Text("Food".into()), "<>5"));
        assert!(!m(&Value::Blank, ">0"));
    }

    #[test]
    fn text_criteria() {
        assert!(m(&Value::Text("Food".into()), "Food"));
        assert!(m(&Value::Text("food".into()), "FOOD"));
        assert!(!m(&Value::Text("Rent".into()), "Food"));
        assert!(m(&Value::Text("Rent".into()), "<>Food"));
        assert!(m(&Value::Blank, "<>Food"));
        assert!(m(&Value::Text("Food court".into()), "food*"));
        assert!(m(&Value::Text("cat".into()), "c?t"));
        assert!(!m(&Value::Text("cart".into()), "c?t"));
        assert!(m(&Value::Text("b".into()), ">a"));
        assert!(!m(&Value::Number(5.0), "Food"));
    }

    #[test]
    fn bool_and_blank_criteria() {
        assert!(m(&Value::Bool(true), "TRUE"));
        assert!(m(&Value::Bool(true), "[x]"));
        assert!(!m(&Value::Bool(false), "TRUE"));
        assert!(m(&Value::Bool(false), "false"));
        assert!(m(&Value::Blank, ""));
        assert!(m(&Value::Blank, "="));
        assert!(!m(&Value::Number(1.0), ""));
        assert!(m(&Value::Number(1.0), "<>"));
        assert!(matches_value(
            &Value::Bool(true),
            &Value::Bool(true),
            &Locale::default()
        ));
        assert!(matches_value(
            &Value::Number(3.0),
            &Value::Number(3.0),
            &Locale::default()
        ));
    }

    #[test]
    fn date_criteria() {
        let d = parse_cell("2024-05-01", &Locale::default());
        assert!(m(&d, ">2024-04-30"));
        assert!(!m(&d, "<2024-04-30"));
    }

    #[test]
    fn ordering() {
        assert_eq!(
            compare(&Value::Number(1.0), &Value::Text("a".into())),
            Ordering::Less
        );
        assert_eq!(
            compare(&Value::Text("a".into()), &Value::Bool(false)),
            Ordering::Less
        );
        assert_eq!(compare(&Value::Blank, &Value::Number(0.0)), Ordering::Equal);
        assert_eq!(
            compare(&Value::Text("ABC".into()), &Value::Text("abc".into())),
            Ordering::Equal
        );
        assert!(same_value(&Value::Number(2.0), &Value::Number(2.0)));
        assert!(!same_value(&Value::Number(0.0), &Value::Blank));
    }

    #[test]
    fn wildcards() {
        assert!(wildcard_match("*", ""));
        assert!(wildcard_match("a*b*c", "axxbyyc"));
        assert!(!wildcard_match("a*b", "axxc"));
        assert!(wildcard_match("~*", "*"));
    }
}
