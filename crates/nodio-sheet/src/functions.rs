//! Built-in functions (SPEC §8.4 "Functions").

use chrono::{Datelike, NaiveDate, NaiveDateTime};

use crate::eval::{
    Arg, Ctx, R, Rect, cell_value, date_add, days_between, err, to_bool, to_date, to_num, to_text,
    value_err,
};
use crate::format::round_to;
use crate::ops::{matches_value, same_value};
use crate::parser::Expr;
use crate::{ErrorKind, FunctionInfo, Value};

const fn info(name: &'static str, signature: &'static str, help: &'static str) -> FunctionInfo {
    FunctionInfo {
        name,
        signature,
        help,
    }
}

/// Every built-in function, sorted by name.
pub(crate) static FUNCTIONS: [FunctionInfo; 46] = [
    info("ABS", "ABS(x)", "Absolute value."),
    info("AND", "AND(value, …)", "TRUE when every value is true."),
    info(
        "AVERAGE",
        "AVERAGE(range, …)",
        "Average of the numbers (alias of AVG).",
    ),
    info(
        "AVG",
        "AVG(range, …)",
        "Average of the numbers; blanks and text are skipped.",
    ),
    info(
        "AVGIF",
        "AVGIF(range, criterion[, avg_range])",
        "Average of the cells whose range cell matches the criterion.",
    ),
    info(
        "CEIL",
        "CEIL(x[, significance])",
        "Round up to a multiple of significance (default 1).",
    ),
    info(
        "CHECKED",
        "CHECKED(range)",
        "Number of checked boxes / TRUE values.",
    ),
    info(
        "CONCAT",
        "CONCAT(value, …)",
        "Join texts (ranges included) into one text.",
    ),
    info("COUNT", "COUNT(range, …)", "Number of numeric cells."),
    info("COUNTA", "COUNTA(range, …)", "Number of non-blank cells."),
    info(
        "COUNTBLANK",
        "COUNTBLANK(range, …)",
        "Number of blank cells.",
    ),
    info(
        "COUNTIF",
        "COUNTIF(range, criterion)",
        "Number of cells matching a criterion such as \">100\", \"Food\" or TRUE.",
    ),
    info(
        "DATE",
        "DATE(year, month, day)",
        "A date from its parts (months and days roll over).",
    ),
    info("DAY", "DAY(date)", "Day of the month, 1–31."),
    info(
        "DAYS",
        "DAYS(end, start)",
        "Number of days from start to end.",
    ),
    info(
        "FLOOR",
        "FLOOR(x[, significance])",
        "Round down to a multiple of significance (default 1).",
    ),
    info(
        "IF",
        "IF(condition, then[, else])",
        "then when the condition is true, otherwise else (blank when omitted).",
    ),
    info(
        "IFERROR",
        "IFERROR(value, fallback)",
        "value, or fallback when value is an error.",
    ),
    info(
        "ISBLANK",
        "ISBLANK(value)",
        "TRUE when the value or cell is blank.",
    ),
    info(
        "LEFT",
        "LEFT(text[, count])",
        "The first count characters (default 1).",
    ),
    info("LEN", "LEN(text)", "Number of characters."),
    info(
        "LOOKUP",
        "LOOKUP(value, search_range, result_range)",
        "The result cell at the position of the first exact match.",
    ),
    info("LOWER", "LOWER(text)", "Text in lowercase."),
    info(
        "MAX",
        "MAX(range, …)",
        "Largest number (0 when there are none).",
    ),
    info("MEDIAN", "MEDIAN(range, …)", "Median of the numbers."),
    info(
        "MIN",
        "MIN(range, …)",
        "Smallest number (0 when there are none).",
    ),
    info(
        "MOD",
        "MOD(x, divisor)",
        "Remainder of x ÷ divisor, with the divisor's sign.",
    ),
    info("MONTH", "MONTH(date)", "Month, 1–12."),
    info("NOT", "NOT(value)", "Logical negation."),
    info("NOW", "NOW()", "Current local date and time."),
    info("OR", "OR(value, …)", "TRUE when any value is true."),
    info("POW", "POW(x, y)", "x raised to the power y."),
    info("PRODUCT", "PRODUCT(range, …)", "Product of the numbers."),
    info(
        "PROGRESS",
        "PROGRESS(range)",
        "Checked ÷ non-blank cells, shown as a percent.",
    ),
    info(
        "RIGHT",
        "RIGHT(text[, count])",
        "The last count characters (default 1).",
    ),
    info(
        "ROUND",
        "ROUND(x[, digits])",
        "Round half away from zero to digits decimals (default 0).",
    ),
    info(
        "SPARK",
        "SPARK(range)",
        "Draws the numbers as a sparkline; the value is the last number.",
    ),
    info("SQRT", "SQRT(x)", "Square root."),
    info(
        "STDEV",
        "STDEV(range, …)",
        "Sample standard deviation of the numbers.",
    ),
    info(
        "SUM",
        "SUM(range, …)",
        "Sum of the numbers; blanks and text are skipped.",
    ),
    info(
        "SUMIF",
        "SUMIF(range, criterion[, sum_range])",
        "Sum of the cells whose range cell matches the criterion.",
    ),
    info("TODAY", "TODAY()", "Current local date."),
    info(
        "TRIM",
        "TRIM(text)",
        "Text without leading, trailing and repeated spaces.",
    ),
    info("UPPER", "UPPER(text)", "Text in uppercase."),
    info(
        "WEEKDAY",
        "WEEKDAY(date[, type])",
        "Day of the week: type 1 Sunday=1 (default), 2 Monday=1, 3 Monday=0.",
    ),
    info("YEAR", "YEAR(date)", "Year of a date."),
];

const MANY: usize = usize::MAX;

/// (minimum, maximum) argument counts.
fn arity(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "SUM" | "AVG" | "AVERAGE" | "MIN" | "MAX" | "COUNT" | "COUNTA" | "COUNTBLANK"
        | "MEDIAN" | "PRODUCT" | "STDEV" | "CHECKED" | "PROGRESS" | "AND" | "OR" | "CONCAT"
        | "SPARK" => (1, MANY),
        "COUNTIF" | "POW" | "MOD" | "IFERROR" | "DAYS" => (2, 2),
        "SUMIF" | "AVGIF" | "IF" => (2, 3),
        "ROUND" | "FLOOR" | "CEIL" | "LEFT" | "RIGHT" | "WEEKDAY" => (1, 2),
        "ABS" | "SQRT" | "NOT" | "ISBLANK" | "LEN" | "UPPER" | "LOWER" | "TRIM" | "YEAR"
        | "MONTH" | "DAY" => (1, 1),
        "TODAY" | "NOW" => (0, 0),
        "DATE" | "LOOKUP" => (3, 3),
        _ => return None,
    })
}

fn check_arity(name: &str, n: usize) -> R<()> {
    let Some((min, max)) = arity(name) else {
        return Err(err(ErrorKind::Name, format!("unknown function {name}")));
    };
    if (min..=max).contains(&n) {
        return Ok(());
    }
    let plural = |k: usize| if k == 1 { "" } else { "s" };
    let expected = match (min, max) {
        (0, 0) => "no arguments".to_string(),
        (a, MANY) => format!("at least {a} argument{}", plural(a)),
        (a, b) if a == b => format!("{a} argument{}", plural(a)),
        (a, b) => format!("{a} to {b} arguments"),
    };
    Err(value_err(format!("{name} takes {expected}, got {n}")))
}

pub(crate) fn call(ctx: &mut Ctx, name: &str, args: &[Expr]) -> R<Value> {
    check_arity(name, args.len())?;
    match name {
        "SUM" | "AVG" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "PRODUCT" | "STDEV" => {
            aggregate(ctx, name, args)
        }
        "COUNT" | "COUNTA" | "COUNTBLANK" | "CHECKED" | "PROGRESS" => counting(ctx, name, args),
        "COUNTIF" | "SUMIF" | "AVGIF" => conditional(ctx, name, args),
        "ROUND" | "FLOOR" | "CEIL" | "ABS" | "SQRT" | "POW" | "MOD" => math(ctx, name, args),
        "IF" | "AND" | "OR" | "NOT" | "ISBLANK" | "IFERROR" => logic(ctx, name, args),
        "CONCAT" | "LEN" | "UPPER" | "LOWER" | "TRIM" | "LEFT" | "RIGHT" => text(ctx, name, args),
        "TODAY" | "NOW" | "DATE" | "DAYS" | "YEAR" | "MONTH" | "DAY" | "WEEKDAY" => {
            date(ctx, name, args)
        }
        "LOOKUP" => lookup(ctx, args),
        _ => spark(ctx, args),
    }
}

/// Call `f` with every value of the arguments: range cells (`true`) and scalar values (`false`).
fn visit(ctx: &mut Ctx, args: &[Expr], mut f: impl FnMut(&Value, bool) -> R<()>) -> R<()> {
    for a in args {
        match ctx.arg(a)? {
            Arg::Range(rect) => {
                for v in ctx.cells(rect) {
                    f(v, true)?;
                }
            }
            Arg::Value(v) => f(&v, false)?,
        }
    }
    Ok(())
}

/// Numbers of aggregate arguments: ranges contribute numbers and dates (blanks, text and
/// booleans skipped); scalars are converted. Returns whether every number was a date.
fn numbers(ctx: &mut Ctx, args: &[Expr]) -> R<(Vec<f64>, bool)> {
    let locale = ctx.locale();
    let mut out = Vec::new();
    let mut all_dates = true;
    visit(ctx, args, |v, in_range| {
        match v {
            Value::Error(e) => return Err(e.clone()),
            Value::Date(_) => out.push(v.as_number().unwrap_or(0.0)),
            Value::Number(n) => {
                out.push(*n);
                all_dates = false;
            }
            Value::Blank => {}
            Value::Bool(_) | Value::Text(_) if in_range => {}
            other => {
                out.push(to_num(other, locale)?);
                all_dates = false;
            }
        }
        Ok(())
    })?;
    let all_dates = all_dates && !out.is_empty();
    Ok((out, all_dates))
}

fn day_number_to_value(n: f64, as_date: bool) -> R<Value> {
    if as_date {
        date_add(crate::eval::epoch(), n)
    } else {
        Ok(Value::Number(n))
    }
}

fn aggregate(ctx: &mut Ctx, name: &str, args: &[Expr]) -> R<Value> {
    let (nums, dates) = numbers(ctx, args)?;
    let n = nums.len() as f64;
    let sum = || nums.iter().sum::<f64>();
    match name {
        "SUM" => Ok(Value::Number(sum())),
        "AVG" | "AVERAGE" => {
            if nums.is_empty() {
                Err(err(ErrorKind::Div0, format!("{name} of no numbers")))
            } else {
                day_number_to_value(sum() / n, dates)
            }
        }
        "MIN" | "MAX" => {
            let pick = if name == "MIN" { f64::min } else { f64::max };
            match nums.iter().copied().reduce(pick) {
                Some(x) => day_number_to_value(x, dates),
                None => Ok(Value::Number(0.0)),
            }
        }
        "MEDIAN" => {
            let mut sorted = nums;
            sorted.sort_by(f64::total_cmp);
            let k = sorted.len();
            match k {
                0 => Err(value_err("MEDIAN of no numbers")),
                _ if k % 2 == 1 => Ok(Value::Number(sorted[k / 2])),
                _ => Ok(Value::Number(f64::midpoint(
                    sorted[k / 2 - 1],
                    sorted[k / 2],
                ))),
            }
        }
        "PRODUCT" => Ok(Value::Number(if nums.is_empty() {
            0.0
        } else {
            nums.iter().product()
        })),
        _ => {
            if nums.len() < 2 {
                return Err(err(ErrorKind::Div0, "STDEV needs at least two numbers"));
            }
            let mean = sum() / n;
            let var = nums.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
            Ok(Value::Number(var.sqrt()))
        }
    }
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Blank => true,
        Value::Text(t) => t.is_empty(),
        _ => false,
    }
}

fn counting(ctx: &mut Ctx, name: &str, args: &[Expr]) -> R<Value> {
    let locale = ctx.locale();
    let mut count = 0usize;
    match name {
        "COUNT" => visit(ctx, args, |v, in_range| {
            let numeric = match v {
                Value::Number(_) | Value::Date(_) => true,
                Value::Bool(_) | Value::Text(_) => !in_range && to_num(v, locale).is_ok(),
                Value::Blank | Value::Error(_) => false,
            };
            count += usize::from(numeric);
            Ok(())
        })?,
        "COUNTA" => {
            for a in args {
                match ctx.arg(a) {
                    Ok(Arg::Range(rect)) => {
                        count += ctx.cells(rect).filter(|v| !is_empty(v)).count();
                    }
                    Ok(Arg::Value(v)) => count += usize::from(!v.is_blank()),
                    Err(_) => count += 1,
                }
            }
        }
        "COUNTBLANK" => visit(ctx, args, |v, _| {
            count += usize::from(is_empty(v));
            Ok(())
        })?,
        _ => {
            let mut filled = 0usize;
            visit(ctx, args, |v, _| {
                match v {
                    Value::Error(e) => return Err(e.clone()),
                    Value::Bool(true) => count += 1,
                    _ => {}
                }
                filled += usize::from(!is_empty(v));
                Ok(())
            })?;
            if name == "PROGRESS" {
                let ratio = if filled == 0 {
                    0.0
                } else {
                    count as f64 / filled as f64
                };
                return Ok(Value::Number(ratio));
            }
        }
    }
    Ok(Value::Number(count as f64))
}

fn range_arg(ctx: &mut Ctx, name: &str, e: &Expr) -> R<Rect> {
    match ctx.arg(e)? {
        Arg::Range(rect) => Ok(rect),
        Arg::Value(_) => Err(value_err(format!(
            "{name} expects a range such as B or [Amount]"
        ))),
    }
}

fn conditional(ctx: &mut Ctx, name: &str, args: &[Expr]) -> R<Value> {
    let range = range_arg(ctx, name, &args[0])?;
    let criterion = ctx.eval(&args[1])?;
    let locale = ctx.locale();
    if name == "COUNTIF" {
        let n = ctx
            .cells(range)
            .filter(|v| matches_value(v, &criterion, locale))
            .count();
        return Ok(Value::Number(n as f64));
    }
    let target = match args.get(2) {
        Some(e) => range_arg(ctx, name, e)?,
        None => range,
    };
    let mut nums = Vec::new();
    for dr in 0..range.r1.saturating_sub(range.r0) {
        for dc in 0..range.width() {
            let hit = ctx
                .cell_offset(range, dr, dc)
                .is_some_and(|v| matches_value(v, &criterion, locale));
            if !hit {
                continue;
            }
            match ctx.cell_offset(target, dr, dc) {
                Some(Value::Error(e)) => return Err(e.clone()),
                Some(v @ (Value::Number(_) | Value::Date(_))) => {
                    nums.push(v.as_number().unwrap_or(0.0));
                }
                _ => {}
            }
        }
    }
    let sum: f64 = nums.iter().sum();
    if name == "SUMIF" {
        Ok(Value::Number(sum))
    } else if nums.is_empty() {
        Err(err(ErrorKind::Div0, "AVGIF: no matching numbers"))
    } else {
        Ok(Value::Number(sum / nums.len() as f64))
    }
}

fn scalar_num(ctx: &mut Ctx, e: &Expr) -> R<f64> {
    let v = ctx.eval(e)?;
    to_num(&v, ctx.locale())
}

fn opt_num(ctx: &mut Ctx, e: Option<&Expr>, default: f64) -> R<f64> {
    e.map_or(Ok(default), |e| scalar_num(ctx, e))
}

/// Round `x / significance` to an integer with `f`, tolerating representation error.
fn to_multiple(x: f64, significance: f64, f: fn(f64) -> f64) -> R<Value> {
    if significance == 0.0 {
        return Err(err(ErrorKind::Div0, "significance is zero"));
    }
    let q = x / significance;
    let q = if (q - q.round()).abs() < 1e-9 {
        q.round()
    } else {
        f(q)
    };
    Ok(Value::Number(q * significance))
}

fn math(ctx: &mut Ctx, name: &str, args: &[Expr]) -> R<Value> {
    let x = scalar_num(ctx, &args[0])?;
    let second = args.get(1);
    let n = match name {
        "ROUND" => {
            let digits = opt_num(ctx, second, 0.0)?.trunc().clamp(-300.0, 300.0) as i32;
            round_to(x, digits)
        }
        "FLOOR" => return to_multiple(x, opt_num(ctx, second, 1.0)?, f64::floor),
        "CEIL" => return to_multiple(x, opt_num(ctx, second, 1.0)?, f64::ceil),
        "ABS" => x.abs(),
        "SQRT" if x < 0.0 => return Err(value_err("SQRT of a negative number")),
        "SQRT" => x.sqrt(),
        "POW" => {
            let y = opt_num(ctx, second, 1.0)?;
            if x == 0.0 && y < 0.0 {
                return Err(err(ErrorKind::Div0, "zero raised to a negative power"));
            }
            x.powf(y)
        }
        _ => {
            let d = opt_num(ctx, second, 1.0)?;
            if d == 0.0 {
                return Err(err(ErrorKind::Div0, "MOD by zero"));
            }
            x - d * (x / d).floor()
        }
    };
    if n.is_nan() {
        Err(value_err(format!("{name} has no real result")))
    } else {
        Ok(Value::Number(n))
    }
}

fn logic(ctx: &mut Ctx, name: &str, args: &[Expr]) -> R<Value> {
    match name {
        "IF" => {
            let cond = ctx.eval(&args[0])?;
            if to_bool(&cond)? {
                ctx.eval(&args[1])
            } else {
                args.get(2).map_or(Ok(Value::Blank), |e| ctx.eval(e))
            }
        }
        "AND" | "OR" => {
            let mut seen = 0usize;
            let mut trues = 0usize;
            visit(ctx, args, |v, in_range| {
                let b = match v {
                    Value::Error(e) => return Err(e.clone()),
                    Value::Blank => return Ok(()),
                    Value::Text(_) if in_range => return Ok(()),
                    other => to_bool(other)?,
                };
                seen += 1;
                trues += usize::from(b);
                Ok(())
            })?;
            if seen == 0 {
                return Err(value_err(format!("{name} has no logical values")));
            }
            Ok(Value::Bool(if name == "AND" {
                trues == seen
            } else {
                trues > 0
            }))
        }
        "NOT" => {
            let v = ctx.eval(&args[0])?;
            Ok(Value::Bool(!to_bool(&v)?))
        }
        "ISBLANK" => Ok(Value::Bool(match ctx.arg(&args[0]) {
            Ok(Arg::Range(rect)) if rect.len() == 1 => {
                ctx.cell_at(rect, 0).is_none_or(Value::is_blank)
            }
            Ok(Arg::Range(rect)) => rect.len() == 0,
            Ok(Arg::Value(v)) => v.is_blank(),
            Err(_) => false,
        })),
        _ => match ctx.eval(&args[0]) {
            Ok(v) => Ok(v),
            Err(_) => ctx.eval(&args[1]),
        },
    }
}

fn scalar_text(ctx: &mut Ctx, e: &Expr) -> R<String> {
    let v = ctx.eval(e)?;
    Ok(to_text(&v, ctx.locale()))
}

fn count_arg(ctx: &mut Ctx, e: Option<&Expr>) -> R<usize> {
    let n = opt_num(ctx, e, 1.0)?;
    if n < 0.0 {
        return Err(value_err("the character count can't be negative"));
    }
    Ok(n.min(1e9) as usize)
}

fn text(ctx: &mut Ctx, name: &str, args: &[Expr]) -> R<Value> {
    if name == "CONCAT" {
        let locale = ctx.locale();
        let mut out = String::new();
        visit(ctx, args, |v, _| {
            if let Value::Error(e) = v {
                return Err(e.clone());
            }
            out.push_str(&to_text(v, locale));
            Ok(())
        })?;
        return Ok(Value::Text(out));
    }
    let s = scalar_text(ctx, &args[0])?;
    Ok(match name {
        "LEN" => Value::Number(s.chars().count() as f64),
        "UPPER" => Value::Text(s.to_uppercase()),
        "LOWER" => Value::Text(s.to_lowercase()),
        "TRIM" => Value::Text(s.split_whitespace().collect::<Vec<_>>().join(" ")),
        "LEFT" => Value::Text(s.chars().take(count_arg(ctx, args.get(1))?).collect()),
        _ => {
            let n = count_arg(ctx, args.get(1))?;
            let len = s.chars().count();
            Value::Text(s.chars().skip(len.saturating_sub(n)).collect())
        }
    })
}

fn scalar_date(ctx: &mut Ctx, e: &Expr) -> R<NaiveDateTime> {
    let v = ctx.eval(e)?;
    to_date(&v)
}

fn make_date(y: f64, m: f64, d: f64) -> R<Value> {
    let out_of_range = || value_err("DATE: the date is out of range");
    if !(-1e6..=1e6).contains(&y) || !(-1e7..=1e7).contains(&m) || !(-1e8..=1e8).contains(&d) {
        return Err(out_of_range());
    }
    let months = (y.trunc() as i64) * 12 + (m.trunc() as i64) - 1;
    let year = i32::try_from(months.div_euclid(12)).map_err(|_| out_of_range())?;
    let month = u32::try_from(months.rem_euclid(12) + 1).map_err(|_| out_of_range())?;
    let first = NaiveDate::from_ymd_opt(year, month, 1).ok_or_else(out_of_range)?;
    date_add(first.and_time(chrono::NaiveTime::MIN), d.trunc() - 1.0)
}

fn date(ctx: &mut Ctx, name: &str, args: &[Expr]) -> R<Value> {
    match name {
        "TODAY" => Ok(Value::Date(ctx.now.date().and_time(chrono::NaiveTime::MIN))),
        "NOW" => Ok(Value::Date(ctx.now)),
        "DATE" => {
            let y = scalar_num(ctx, &args[0])?;
            let m = scalar_num(ctx, &args[1])?;
            let d = scalar_num(ctx, &args[2])?;
            make_date(y, m, d)
        }
        "DAYS" => {
            let end = scalar_date(ctx, &args[0])?;
            let start = scalar_date(ctx, &args[1])?;
            Ok(Value::Number(days_between(
                start.date().and_time(chrono::NaiveTime::MIN),
                end.date().and_time(chrono::NaiveTime::MIN),
            )))
        }
        "WEEKDAY" => {
            let d = scalar_date(ctx, &args[0])?;
            let kind = opt_num(ctx, args.get(1), 1.0)?;
            let wd = d.weekday();
            let n = match kind.trunc() as i64 {
                1 => wd.number_from_sunday(),
                2 => wd.number_from_monday(),
                3 => wd.num_days_from_monday(),
                _ => return Err(value_err("WEEKDAY type must be 1, 2 or 3")),
            };
            Ok(Value::Number(f64::from(n)))
        }
        _ => {
            let d = scalar_date(ctx, &args[0])?;
            Ok(Value::Number(match name {
                "YEAR" => f64::from(d.year()),
                "MONTH" => f64::from(d.month()),
                _ => f64::from(d.day()),
            }))
        }
    }
}

fn lookup(ctx: &mut Ctx, args: &[Expr]) -> R<Value> {
    let needle = ctx.eval(&args[0])?;
    let search = range_arg(ctx, "LOOKUP", &args[1])?;
    let result = range_arg(ctx, "LOOKUP", &args[2])?;
    let found = ctx.cells(search).position(|v| same_value(v, &needle));
    let Some(i) = found else {
        let shown = to_text(&needle, ctx.locale());
        return Err(value_err(format!("LOOKUP: \"{shown}\" was not found")));
    };
    match ctx.cell_at(result, i) {
        Some(v) => cell_value(v),
        None => Err(err(
            ErrorKind::Ref,
            "LOOKUP: the result range is shorter than the search range",
        )),
    }
}

fn spark(ctx: &mut Ctx, args: &[Expr]) -> R<Value> {
    let mut series = Vec::new();
    visit(ctx, args, |v, _| {
        match v {
            Value::Error(e) => return Err(e.clone()),
            Value::Number(_) | Value::Date(_) => series.push(v.as_number().unwrap_or(0.0)),
            _ => {}
        }
        Ok(())
    })?;
    let last = series.last().map_or(Value::Blank, |&n| Value::Number(n));
    ctx.spark = Some(series);
    Ok(last)
}
