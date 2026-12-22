//! End-to-end tests of the workbook: tables, references, functions, errors, formats.

use std::time::Instant;

use chrono::{NaiveDate, NaiveDateTime};

use crate::*;

fn src(id: Option<&str>, headers: &[&str], rows: &[&[&str]]) -> TableSource {
    TableSource {
        id: id.map(str::to_string),
        headers: headers.iter().map(ToString::to_string).collect(),
        rows: rows
            .iter()
            .map(|r| r.iter().map(ToString::to_string).collect())
            .collect(),
        formats: Vec::new(),
    }
}

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2024, 6, 15)
        .unwrap()
        .and_hms_opt(10, 30, 0)
        .unwrap()
}

fn book(tables: Vec<TableSource>) -> Workbook {
    Workbook::new(tables, Locale::default()).with_now(now())
}

fn date(y: i32, m: u32, d: u32) -> Value {
    Value::Date(
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap(),
    )
}

fn n(x: f64) -> Value {
    Value::Number(x)
}

fn t(s: &str) -> Value {
    Value::Text(s.to_string())
}

/// A small table in scope for `f`: Item | Category | Amount | Done | When.
fn sample() -> Workbook {
    book(vec![src(
        Some("data"),
        &["Item", "Category", "Amount", "Done", "When"],
        &[
            &["Rent", "Housing", "1200", "[x]", "2024-01-01"],
            &["Groceries", "Food", "430.5", "[ ]", "2024-01-05"],
            &["Pizza", "Food", "25", "[x]", "2024-02-10"],
            &["Note", "Misc", "", "", ""],
            &["Bonus", "Income", "-100", "[x]", "2024-03-01"],
        ],
    )])
}

fn f(formula: &str) -> Value {
    sample().eval_formula(formula, Some(0), Some(0))
}

fn kind(v: &Value) -> Option<ErrorKind> {
    match v {
        Value::Error(e) => Some(e.kind),
        _ => None,
    }
}

fn approx(v: &Value, expected: f64) {
    match v {
        Value::Number(x) => assert!((x - expected).abs() < 1e-9, "{x} != {expected}"),
        other => panic!("expected {expected}, got {other:?}"),
    }
}

#[test]
fn spec_example_table() {
    let mut s = src(
        Some("expenses"),
        &["Month", "Category", "Amount", "Share"],
        &[
            &["Jan", "Rent", "1200", "=[@Amount]/SUM([Amount])"],
            &["Jan", "Food", "430.5", "=[@Amount]/SUM([Amount])"],
            &["Total", "", "=SUM([Amount])", ""],
        ],
    );
    s.formats = parse_format_attr("Amount: 0.00 €; Share: 0%");
    let wb = book(vec![s]);
    let out = wb.evaluate();
    let tb = &out[0];
    assert_eq!(tb.id, "expenses");
    assert_eq!(tb.summary_start, 2);
    assert_eq!(tb.data_rows().len(), 2);
    assert_eq!(
        tb.formats,
        vec![None, None, Some("0.00 €".into()), Some("0%".into())]
    );
    let share = &tb.rows[0][3];
    approx(&share.value, 1200.0 / 1630.5);
    assert_eq!(share.display, "74%");
    assert_eq!(share.formula.as_deref(), Some("[@Amount]/SUM([Amount])"));
    assert_eq!(tb.rows[1][3].display, "26%");
    assert_eq!(tb.rows[0][2].display, "1,200.00 €");
    assert_eq!(tb.rows[0][2].raw, "1200");
    assert_eq!(tb.rows[0][2].formula, None);
    assert_eq!(tb.rows[2][2].value, n(1630.5));
    assert_eq!(tb.rows[2][2].display, "1,630.50 €");
    assert_eq!(tb.rows[2][3].display, "");
    assert_eq!(tb.rows[0][0].display, "Jan");
    assert_eq!(
        wb.eval_formula_display("=SUM(expenses![Amount])", None, None),
        "1,630.50 €"
    );
    assert_eq!(
        wb.eval_formula_display("SUM(expenses!C)", None, None),
        "1,630.50 €"
    );
    assert_eq!(
        wb.eval_formula_display("=expenses!C1 + expenses!D1", None, None),
        "1200.736"
    );
}

#[test]
fn summary_rows_golden() {
    let wb = book(vec![src(
        None,
        &["Item", "Amount", "Check"],
        &[
            &["a", "10"],
            &["b", "20"],
            &["c", "30"],
            &["Total", "=SUM(B)", ""],
            &["Average", "=AVG([Amount])"],
            // Explicit ranges mean exactly what they say: B1:B6 includes the footer rows.
            &["Max", "=MAX(B:B)", "=COUNT(B1:B6)"],
        ],
    )]);
    let tb = &wb.evaluate()[0];
    assert_eq!(tb.summary_start, 3);
    let col: Vec<Value> = tb.rows.iter().map(|r| r[1].value.clone()).collect();
    assert_eq!(col[3..], [n(60.0), n(20.0), n(30.0)]);
    assert_eq!(tb.rows[5][2].value, n(6.0));

    let cases: &[(&[&[&str]], usize)] = &[
        // No formulas at all.
        (&[&["a", "1"], &["b", "2"]], 2),
        // Literal after the footer: no summary rows.
        (&[&["a", "1"], &["Total", "=SUM(B)"], &["c", "3"]], 3),
        // Non-aggregating formula row is not a summary row.
        (&[&["a", "1"], &["b", "=B1*2"]], 2),
        // Same-row formulas are row computations even when they aggregate.
        (&[&["a", "=[@Amount]/SUM(B)"]], 1),
        // Empty first cell, formula in the second.
        (&[&["a", "1"], &["", "=SUM(B)"]], 1),
        // Everything is a footer.
        (&[&["Total", "=SUM(B)"]], 0),
        // Empty trailing row stops nothing but does not count either.
        (&[&["a", "1"], &["Total", "=SUM(B)"], &["", ""]], 3),
    ];
    for (rows, expected) in cases {
        let wb = book(vec![src(None, &["Item", "Amount"], rows)]);
        assert_eq!(wb.evaluate()[0].summary_start, *expected, "{rows:?}");
    }
}

#[test]
fn summary_rows_with_cross_table_aggregate() {
    let wb = book(vec![
        src(None, &["A"], &[&["1"], &["2"]]),
        src(
            None,
            &["Name", "X", "Y"],
            &[&["p", "5", "6"], &["Sum", "=SUM(table1!A)", "=SUM(Y)"]],
        ),
    ]);
    let out = wb.evaluate();
    assert_eq!(out[1].summary_start, 1);
    assert_eq!(out[1].rows[1][1].value, n(3.0));
    assert_eq!(out[1].rows[1][2].value, n(6.0));
}

#[test]
fn number_parsing_per_locale_in_tables() {
    let eu = Locale {
        decimal: ',',
        thousands: '.',
    };
    let wb = Workbook::new(
        vec![src(
            None,
            &["Amount"],
            &[
                &["1.234,5"],
                &["1 000"],
                &["1'000"],
                &["12 €"],
                &["15%"],
                &["PLN 10"],
                &["=SUM(A)"],
            ],
        )],
        eu,
    );
    let tb = &wb.evaluate()[0];
    approx(
        &tb.rows[6][0].value,
        1234.5 + 1000.0 + 1000.0 + 12.0 + 0.15 + 10.0,
    );
    assert_eq!(tb.rows[6][0].display, "3256,65");

    let us = book(vec![src(
        None,
        &["Amount"],
        &[
            &["1,234.5"],
            &["$5"],
            &["USD 10"],
            &["**7**"],
            &["15%"],
            &["=SUM(A)"],
        ],
    )]);
    approx(
        &us.evaluate()[0].rows[5][0].value,
        1234.5 + 5.0 + 10.0 + 7.0 + 0.15,
    );
}

#[test]
fn error_kinds_and_messages() {
    let cases = [
        ("=Z1", ErrorKind::Ref, "column Z doesn't exist"),
        ("=C99", ErrorKind::Ref, "outside the table"),
        ("=SUM([Amout])", ErrorKind::Ref, "unknown column \"Amout\""),
        ("=nope!A1", ErrorKind::Ref, "unknown table \"nope\""),
        ("=FOO(1)", ErrorKind::Name, "unknown function FOO"),
        ("=foo_bar + 1", ErrorKind::Name, "unknown name \"foo_bar\""),
        ("=\"abc\" + 1", ErrorKind::Value, "\"abc\" is not a number"),
        ("=C", ErrorKind::Value, "range of 5 cells"),
        (
            "=SUM()",
            ErrorKind::Value,
            "SUM takes at least 1 argument, got 0",
        ),
        (
            "=ROUND(1,2,3)",
            ErrorKind::Value,
            "ROUND takes 1 to 2 arguments, got 3",
        ),
        ("=1/0", ErrorKind::Div0, "division by zero"),
        ("=MOD(5, 0)", ErrorKind::Div0, "MOD by zero"),
        ("=1 +* 2", ErrorKind::Parse, "syntax error at position 5"),
        ("=SUM(1", ErrorKind::Parse, "syntax error at position 7"),
    ];
    let wb = sample();
    for (formula, expected, message) in cases {
        match wb.eval_formula(formula, Some(0), Some(0)) {
            Value::Error(e) => {
                assert_eq!(e.kind, expected, "{formula}: {}", e.message);
                assert!(e.message.contains(message), "{formula}: {}", e.message);
            }
            other => panic!("{formula}: expected an error, got {other:?}"),
        }
    }
    // Errors propagate through operators and functions.
    assert_eq!(kind(&f("=SUM(1, 1/0) + 1")), Some(ErrorKind::Div0));
    assert_eq!(kind(&f("=UPPER(FOO())")), Some(ErrorKind::Name));
    assert_eq!(wb.eval_formula_display("=1/0", None, None), "#DIV/0!");
    assert_eq!(wb.eval_formula_display("=(", None, None), "#PARSE!");
}

#[test]
fn error_cells_display_codes_and_propagate() {
    let wb = book(vec![src(
        None,
        &["A", "B"],
        &[&["=1/0", "=A1+1"], &["=SUM(", "=IFERROR(A1, 0)"]],
    )]);
    let tb = &wb.evaluate()[0];
    assert_eq!(tb.rows[0][0].display, "#DIV/0!");
    assert_eq!(tb.rows[0][1].display, "#DIV/0!");
    assert_eq!(tb.rows[1][0].display, "#PARSE!");
    assert_eq!(tb.rows[1][1].value, n(0.0));
}

#[test]
fn cycles() {
    let wb = book(vec![
        src(Some("one"), &["A", "B"], &[&["=two!A1 + 1", "=A1 * 2"]]),
        src(Some("two"), &["A", "B"], &[&["=one!A1 + 1", "5"]]),
        src(None, &["Self"], &[&["1"], &["=SUM(A)"]]),
        src(None, &["Self"], &[&["=A1 + 1"]]),
    ]);
    let out = wb.evaluate();
    for cell in [&out[0].rows[0][0], &out[1].rows[0][0]] {
        match &cell.value {
            Value::Error(e) => {
                assert_eq!(e.kind, ErrorKind::Cycle);
                assert!(
                    e.message.contains("one!A1") && e.message.contains("two!A1"),
                    "{}",
                    e.message
                );
            }
            other => panic!("expected #CYCLE!, got {other:?}"),
        }
        assert_eq!(cell.display, "#CYCLE!");
    }
    // A cell that depends on a cycle shows the cycle error too.
    assert_eq!(kind(&out[0].rows[0][1].value), Some(ErrorKind::Cycle));
    assert_eq!(out[1].rows[0][1].value, n(5.0));
    // =SUM(A) in the last row is a summary row, so it doesn't read itself.
    assert_eq!(out[2].rows[1][0].value, n(1.0));
    match &out[3].rows[0][0].value {
        Value::Error(e) => assert!(e.message.contains("refers to itself"), "{}", e.message),
        other => panic!("{other:?}"),
    }
}

#[test]
fn whole_column_reference_in_data_row_is_a_cycle() {
    let wb = book(vec![src(
        None,
        &["A", "B"],
        &[&["1", "=SUM(B)"], &["2", "x"]],
    )]);
    assert_eq!(
        kind(&wb.evaluate()[0].rows[0][1].value),
        Some(ErrorKind::Cycle)
    );
}

#[test]
fn long_dependency_chain_does_not_overflow() {
    let mut rows: Vec<Vec<String>> = vec![vec!["1".to_string()]];
    for r in 1..5000 {
        rows.push(vec![format!("=A{r} + 1")]);
    }
    let wb = book(vec![TableSource {
        id: None,
        headers: vec!["A".into()],
        rows,
        formats: vec![],
    }]);
    assert_eq!(wb.evaluate()[0].rows[4999][0].value, n(5000.0));
}

#[test]
fn cross_table_references() {
    let wb = book(vec![
        src(
            Some("expenses"),
            &["Item", "Amount"],
            &[&["a", "10"], &["b", "32"], &["Total", "=SUM(B)"]],
        ),
        src(
            None,
            &["X"],
            &[
                &["=expenses!B2"],
                &["=SUM(expenses![Amount])"],
                &["=SUM(table1!B:B)"],
            ],
        ),
        src(
            Some("third"),
            &["Y"],
            &[
                &["=table2!A1 * 2"],
                &["=EXPENSES!B1"],
                &["=SUM(expenses!B1:B3)"],
            ],
        ),
    ]);
    let out = wb.evaluate();
    assert_eq!(out[1].id, "table2");
    let col = |t: usize| {
        out[t]
            .rows
            .iter()
            .map(|r| r[0].value.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(col(1), vec![n(32.0), n(42.0), n(42.0)]);
    assert_eq!(col(2), vec![n(64.0), n(10.0), n(84.0)]);
    assert_eq!(wb.eval_formula("=table3!A1", None, None), n(64.0));
    assert_eq!(wb.eval_formula("=third!A1", None, None), n(64.0));
    assert_eq!(
        kind(&wb.eval_formula("=table4!A1", None, None)),
        Some(ErrorKind::Ref)
    );
}

#[test]
fn dashed_table_ids() {
    let wb = book(vec![
        src(Some("my-table"), &["A"], &[&["7"]]),
        src(None, &["A"], &[&["=my-table!A1 + 1"], &["=A1-my-table!A1"]]),
    ]);
    let out = wb.evaluate();
    assert_eq!(out[1].rows[0][0].value, n(8.0));
    assert_eq!(out[1].rows[1][0].value, n(1.0));
}

#[test]
fn same_row_formulas() {
    let wb = book(vec![src(
        None,
        &["**Qty**", "Price", "Total", "Label"],
        &[
            &["2", "3.5", "=[@Qty]*[@Price]", "=@A & \" × \" & [@price]"],
            &["4", "1", "=@A*@B", "=[@Total] > 3"],
            &["", "", "=[ @Qty ] + 1", ""],
        ],
    )]);
    let tb = &wb.evaluate()[0];
    assert_eq!(tb.headers[0], "Qty");
    assert_eq!(tb.rows[0][2].value, n(7.0));
    assert_eq!(tb.rows[0][3].value, t("2 × 3.5"));
    assert_eq!(tb.rows[1][2].value, n(4.0));
    assert_eq!(tb.rows[1][3].value, Value::Bool(true));
    assert_eq!(tb.rows[2][2].value, n(1.0));
    assert_eq!(wb.eval_formula("=[@Total]", Some(0), Some(1)), n(4.0));
    assert_eq!(
        kind(&wb.eval_formula("=[@Total]", Some(0), None)),
        Some(ErrorKind::Ref)
    );
    assert_eq!(
        kind(&wb.eval_formula("=[@Total]", Some(0), Some(9))),
        Some(ErrorKind::Ref)
    );
}

#[test]
fn checkboxes_progress_and_checked() {
    let wb = book(vec![src(
        None,
        &["Task", "Done"],
        &[
            &["a", "[x]"],
            &["b", "[ ]"],
            &["c", "[X]"],
            &["d", "[x]"],
            &["Progress", "=PROGRESS([Done])"],
            &["Checked", "=CHECKED(B)"],
        ],
    )]);
    let tb = &wb.evaluate()[0];
    assert_eq!(tb.summary_start, 4);
    assert_eq!(tb.rows[0][1].value, Value::Bool(true));
    assert_eq!(tb.rows[0][1].display, "[x]");
    assert_eq!(tb.rows[4][1].value, n(0.75));
    assert_eq!(tb.rows[4][1].display, "75%");
    assert_eq!(tb.rows[5][1].value, n(3.0));
    assert_eq!(tb.rows[5][1].display, "3");
    assert_eq!(
        wb.eval_formula_display("=PROGRESS(table1!B1:B2)", None, None),
        "50%"
    );
    assert_eq!(f("=PROGRESS(D)"), n(0.75));
    assert_eq!(f("=CHECKED(D1:D5)"), n(3.0));
    let empty = book(vec![src(None, &["Done"], &[&[""], &["=PROGRESS(A)"]])]);
    assert_eq!(empty.evaluate()[0].rows[1][0].display, "0%");
}

#[test]
fn bar_format() {
    let mut s = src(
        None,
        &["Task", "Done", "P"],
        &[
            &["a", "[x]", "1.5"],
            &["b", "[ ]", "-1"],
            &["", "", "=PROGRESS(B)"],
        ],
    );
    s.formats = vec![("P".into(), "bar".into())];
    let tb = &book(vec![s]).evaluate()[0];
    assert_eq!(tb.rows[0][2].bar, Some(1.0));
    assert_eq!(tb.rows[0][2].display, "150%");
    assert_eq!(tb.rows[1][2].bar, Some(0.0));
    assert_eq!(tb.rows[2][2].bar, Some(0.5));
    assert_eq!(tb.rows[2][2].display, "50%");
}

#[test]
fn date_arithmetic_and_functions() {
    let wb = book(vec![src(
        None,
        &["Start", "End", "Days", "Due"],
        &[&[
            "2024-01-01",
            "2024-03-01",
            "=[@End]-[@Start]",
            "=[@Start] + 30",
        ]],
    )]);
    let tb = &wb.evaluate()[0];
    assert_eq!(tb.rows[0][2].value, n(60.0));
    assert_eq!(tb.rows[0][3].value, date(2024, 1, 31));
    assert_eq!(tb.rows[0][3].display, "2024-01-31");
    assert_eq!(f("=DATE(2024, 1, 31) + 1"), date(2024, 2, 1));
    assert_eq!(f("=1 + DATE(2024, 1, 31)"), date(2024, 2, 1));
    assert_eq!(f("=DATE(2024, 3, 1) - 1"), date(2024, 2, 29));
    assert_eq!(f("=DATE(2024, 13, 1)"), date(2025, 1, 1));
    assert_eq!(f("=DATE(2024, 3, 0)"), date(2024, 2, 29));
    assert_eq!(f("=DAYS(\"2024-03-01\", \"2024-01-01\")"), n(60.0));
    assert_eq!(f("=DAYS(E3, E1)"), n(40.0));
    assert_eq!(f("=YEAR(E1)"), n(2024.0));
    assert_eq!(f("=MONTH(E3)"), n(2.0));
    assert_eq!(f("=DAY(E3)"), n(10.0));
    assert_eq!(f("=WEEKDAY(\"2024-06-15\")"), n(7.0));
    assert_eq!(f("=WEEKDAY(\"2024-06-16\")"), n(1.0));
    assert_eq!(f("=WEEKDAY(\"2024-06-16\", 2)"), n(7.0));
    assert_eq!(f("=WEEKDAY(\"2024-06-17\", 3)"), n(0.0));
    assert_eq!(f("=TODAY()"), date(2024, 6, 15));
    assert_eq!(f("=NOW()"), Value::Date(now()));
    assert_eq!(f("=TODAY() - DATE(2024, 6, 1)"), n(14.0));
    assert_eq!(f("=MAX(E)"), date(2024, 3, 1));
    assert_eq!(f("=MIN(E)"), date(2024, 1, 1));
    assert_eq!(f("=E1 < E2"), Value::Bool(true));
    assert_eq!(kind(&f("=E1 + E2")), Some(ErrorKind::Value));
    assert_eq!(kind(&f("=5 - E2")), Some(ErrorKind::Value));
    assert_eq!(kind(&f("=E1 * 2")), Some(ErrorKind::Value));
    assert_eq!(kind(&f("=YEAR(\"soon\")")), Some(ErrorKind::Value));
    assert_eq!(kind(&f("=DATE(1e9, 1, 1)")), Some(ErrorKind::Value));
    let t = Value::Date(
        NaiveDate::from_ymd_opt(2024, 1, 2)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap(),
    );
    assert_eq!(t.as_number(), Some(19724.5));
}

#[test]
fn lookup() {
    assert_eq!(f("=LOOKUP(\"Pizza\", A, C)"), n(25.0));
    assert_eq!(f("=LOOKUP(\"pizza\", A1:A5, B1:B5)"), t("Food"));
    assert_eq!(f("=LOOKUP(430.5, C, A)"), t("Groceries"));
    assert_eq!(f("=LOOKUP(\"Food\", B, A)"), t("Groceries"));
    assert_eq!(f("=LOOKUP(\"Note\", A, C)"), Value::Blank);
    assert_eq!(kind(&f("=LOOKUP(\"Car\", A, C)")), Some(ErrorKind::Value));
    assert_eq!(
        kind(&f("=LOOKUP(\"Bonus\", A, C1:C2)")),
        Some(ErrorKind::Ref)
    );
    assert_eq!(kind(&f("=LOOKUP(1, 2, 3)")), Some(ErrorKind::Value));
}

#[test]
fn conditional_aggregates() {
    assert_eq!(f("=COUNTIF(C, \">100\")"), n(2.0));
    assert_eq!(f("=COUNTIF(B, \"Food\")"), n(2.0));
    assert_eq!(f("=COUNTIF(B, \"food\")"), n(2.0));
    assert_eq!(f("=COUNTIF(B, \"<>Food\")"), n(3.0));
    assert_eq!(f("=COUNTIF(D, TRUE)"), n(3.0));
    assert_eq!(f("=COUNTIF(D, FALSE)"), n(1.0));
    assert_eq!(f("=COUNTIF(C, 25)"), n(1.0));
    assert_eq!(f("=COUNTIF(C, \"\")"), n(1.0));
    assert_eq!(f("=COUNTIF(A, \"P*\")"), n(1.0));
    assert_eq!(f("=SUMIF(B, \"Food\", C)"), n(455.5));
    assert_eq!(f("=SUMIF(C, \">0\")"), n(1655.5));
    assert_eq!(f("=SUMIF(D, TRUE, [Amount])"), n(1125.0));
    assert_eq!(f("=AVGIF(B, \"Food\", C)"), n(227.75));
    assert_eq!(kind(&f("=AVGIF(B, \"Car\", C)")), Some(ErrorKind::Div0));
    assert_eq!(kind(&f("=COUNTIF(5, 5)")), Some(ErrorKind::Value));
}

#[test]
fn aggregate_functions() {
    assert_eq!(f("=SUM(C)"), n(1555.5));
    assert_eq!(f("=SUM(1, 2, \"3\", TRUE)"), n(7.0));
    assert_eq!(f("=SUM(A1:E5)"), n(1555.5 + 4.0 * 0.0 + date_sum()));
    approx(&f("=AVG(C)"), 1555.5 / 4.0);
    approx(&f("=AVERAGE(C1:C3)"), 1655.5 / 3.0);
    assert_eq!(f("=MIN(C)"), n(-100.0));
    assert_eq!(f("=MAX(C, 2000)"), n(2000.0));
    assert_eq!(f("=MAX(A)"), n(0.0));
    assert_eq!(f("=COUNT(C)"), n(4.0));
    assert_eq!(f("=COUNT(A)"), n(0.0));
    assert_eq!(f("=COUNT(1, \"2\", \"x\")"), n(2.0));
    assert_eq!(f("=COUNTA(C)"), n(4.0));
    assert_eq!(f("=COUNTA(A, 1, 1/0)"), n(7.0));
    assert_eq!(f("=COUNTBLANK(C:E)"), n(3.0));
    assert_eq!(f("=MEDIAN(C)"), n(227.75));
    assert_eq!(f("=MEDIAN(3, 1, 2)"), n(2.0));
    assert_eq!(f("=PRODUCT(C1:C3)"), n(1200.0 * 430.5 * 25.0));
    assert_eq!(f("=PRODUCT(A)"), n(0.0));
    approx(&f("=STDEV(2, 4, 4, 4, 5, 5, 7, 9)"), 2.138_089_935_299_395);
    assert_eq!(kind(&f("=STDEV(1)")), Some(ErrorKind::Div0));
    assert_eq!(kind(&f("=AVG(A)")), Some(ErrorKind::Div0));
    assert_eq!(kind(&f("=MEDIAN(A)")), Some(ErrorKind::Value));
    assert_eq!(kind(&f("=SUM(\"x\")")), Some(ErrorKind::Value));
}

fn date_sum() -> f64 {
    ["2024-01-01", "2024-01-05", "2024-02-10", "2024-03-01"]
        .iter()
        .map(|d| parse_cell(d, &Locale::default()).as_number().unwrap())
        .sum()
}

#[test]
fn math_functions() {
    assert_eq!(f("=ROUND(2.675, 2)"), n(2.68));
    assert_eq!(f("=ROUND(-2.5)"), n(-3.0));
    assert_eq!(f("=ROUND(1234, -2)"), n(1200.0));
    assert_eq!(f("=FLOOR(2.7)"), n(2.0));
    assert_eq!(f("=FLOOR(-2.5)"), n(-3.0));
    assert_eq!(f("=FLOOR(17, 5)"), n(15.0));
    approx(&f("=FLOOR(0.3, 0.1)"), 0.3);
    assert_eq!(f("=CEIL(2.1)"), n(3.0));
    assert_eq!(f("=CEIL(17, 5)"), n(20.0));
    assert_eq!(kind(&f("=CEIL(1, 0)")), Some(ErrorKind::Div0));
    assert_eq!(f("=ABS(-4)"), n(4.0));
    assert_eq!(f("=SQRT(16)"), n(4.0));
    assert_eq!(kind(&f("=SQRT(-1)")), Some(ErrorKind::Value));
    assert_eq!(f("=POW(2, 10)"), n(1024.0));
    assert_eq!(kind(&f("=POW(0, -1)")), Some(ErrorKind::Div0));
    assert_eq!(f("=MOD(7, 3)"), n(1.0));
    assert_eq!(f("=MOD(-7, 3)"), n(2.0));
    assert_eq!(f("=MOD(7, -3)"), n(-2.0));
}

#[test]
fn operators() {
    assert_eq!(f("=1 + 2 * 3"), n(7.0));
    assert_eq!(f("=(1 + 2) * 3"), n(9.0));
    assert_eq!(f("=-2^2"), n(-4.0));
    assert_eq!(f("=2^3^2"), n(512.0));
    assert_eq!(f("=50%"), n(0.5));
    assert_eq!(f("=200 * 15%"), n(30.0));
    assert_eq!(f("=--3"), n(3.0));
    assert_eq!(f("=\"a\" & 1 & TRUE"), t("a1TRUE"));
    assert_eq!(f("=0.1 + 0.2 = 0.3"), Value::Bool(true));
    assert_eq!(f("=\"ABC\" = \"abc\""), Value::Bool(true));
    assert_eq!(f("=1 <> 2"), Value::Bool(true));
    assert_eq!(f("=2 <= 2"), Value::Bool(true));
    assert_eq!(f("=3 >= 4"), Value::Bool(false));
    assert_eq!(f("=\"b\" > \"a\""), Value::Bool(true));
    assert_eq!(f("=C4 + 1"), n(1.0));
    assert_eq!(f("=C4 = 0"), Value::Bool(true));
    assert_eq!(f("=C4 = \"\""), Value::Bool(true));
    assert_eq!(f("=D1 + 1"), n(2.0));
    assert_eq!(f("=\"5\" * 2"), n(10.0));
    assert_eq!(kind(&f("=1e308 * 10")), Some(ErrorKind::Value));
    assert_eq!(kind(&f("=(-8)^0.5")), Some(ErrorKind::Value));
    assert_eq!(f("=sum(1, 2)"), n(3.0));
}

#[test]
fn logic_functions() {
    assert_eq!(f("=IF(C1 > 100, \"big\", \"small\")"), t("big"));
    assert_eq!(f("=IF(FALSE, 1)"), Value::Blank);
    assert_eq!(f("=IF(TRUE, 1, 1/0)"), n(1.0));
    assert_eq!(kind(&f("=IF(\"maybe\", 1, 2)")), Some(ErrorKind::Value));
    assert_eq!(f("=AND(TRUE, 1, D1)"), Value::Bool(true));
    assert_eq!(f("=AND(D)"), Value::Bool(false));
    assert_eq!(f("=OR(D)"), Value::Bool(true));
    assert_eq!(f("=OR(FALSE, 0)"), Value::Bool(false));
    assert_eq!(kind(&f("=AND(A)")), Some(ErrorKind::Value));
    assert_eq!(f("=NOT(D2)"), Value::Bool(true));
    assert_eq!(f("=ISBLANK(C4)"), Value::Bool(true));
    assert_eq!(f("=ISBLANK(C3)"), Value::Bool(false));
    assert_eq!(f("=ISBLANK(1/0)"), Value::Bool(false));
    assert_eq!(f("=IFERROR(1/0, \"none\")"), t("none"));
    assert_eq!(f("=IFERROR(5, 0)"), n(5.0));
}

#[test]
fn text_functions() {
    assert_eq!(f("=CONCAT(A1, \"-\", 3, A1:A2)"), t("Rent-3RentGroceries"));
    assert_eq!(f("=LEN(\"żółw\")"), n(4.0));
    assert_eq!(f("=UPPER(\"żółw\")"), t("ŻÓŁW"));
    assert_eq!(f("=LOWER(A1)"), t("rent"));
    assert_eq!(f("=TRIM(\"  a   b  \")"), t("a b"));
    assert_eq!(f("=LEFT(\"hello\", 2)"), t("he"));
    assert_eq!(f("=LEFT(\"hello\")"), t("h"));
    assert_eq!(f("=RIGHT(\"hello\", 3)"), t("llo"));
    assert_eq!(f("=RIGHT(\"hi\", 10)"), t("hi"));
    assert_eq!(kind(&f("=LEFT(\"hi\", -1)")), Some(ErrorKind::Value));
    assert_eq!(f("=LEN(C2)"), n(5.0));
}

#[test]
fn spark() {
    let wb = book(vec![src(
        None,
        &["Name", "Jan", "Feb", "Mar", "Trend"],
        &[
            &["a", "1", "3", "2", "=SPARK([@Jan]:[@Mar])"],
            &["b", "", "", "", "=SPARK(@B:@D)"],
        ],
    )]);
    let tb = &wb.evaluate()[0];
    assert_eq!(tb.rows[0][4].spark, Some(vec![1.0, 3.0, 2.0]));
    assert_eq!(tb.rows[0][4].value, n(2.0));
    assert_eq!(tb.rows[1][4].spark, Some(vec![]));
    assert_eq!(tb.rows[1][4].value, Value::Blank);
    assert_eq!(tb.rows[0][1].spark, None);
}

#[test]
fn eval_formula_contexts() {
    let wb = sample();
    assert_eq!(wb.eval_formula("SUM(data!C)", None, None), n(1555.5));
    assert_eq!(wb.eval_formula("=1+1", None, None), n(2.0));
    match wb.eval_formula("=SUM(C)", None, None) {
        Value::Error(e) => {
            assert_eq!(e.kind, ErrorKind::Ref);
            assert!(e.message.contains("needs a table"), "{}", e.message);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(wb.eval_formula("=SUM(C)", Some(0), None), n(1555.5));
    assert_eq!(wb.eval_formula("=[@Amount] * 2", Some(0), Some(2)), n(50.0));
    assert_eq!(
        kind(&wb.eval_formula("=C1", Some(7), None)),
        Some(ErrorKind::Ref)
    );
}

#[test]
fn eval_formula_display_formats() {
    let mut s = src(
        Some("t"),
        &["Name", "Amount", "Share"],
        &[&["a", "1234.5", "0.25"], &["b", "10", "0.5"]],
    );
    s.formats = vec![
        ("amount".into(), "0.00 €".into()),
        ("Share".into(), "0.0%".into()),
    ];
    let wb = book(vec![s]);
    assert_eq!(
        wb.eval_formula_display("=SUM(t![Amount])", None, None),
        "1,244.50 €"
    );
    assert_eq!(
        wb.eval_formula_display("=MAX(B)", Some(0), None),
        "1,234.50 €"
    );
    assert_eq!(
        wb.eval_formula_display("=[@Share]", Some(0), Some(1)),
        "50.0%"
    );
    // Two columns: automatic format.
    assert_eq!(
        wb.eval_formula_display("=SUM(B) + SUM(C)", Some(0), None),
        "1245.25"
    );
    // Conditional sums take the summed column's format; counts never take a column's unit.
    assert_eq!(
        wb.eval_formula_display("=SUMIF(t![Name], \"a\", t![Amount])", None, None),
        "1,234.50 €"
    );
    assert_eq!(
        wb.eval_formula_display("=avgif(t![Name], \"b\", t![Amount])", None, None),
        "10.00 €"
    );
    assert_eq!(
        wb.eval_formula_display("=COUNTIF(t![Amount], \">100\")", None, None),
        "1"
    );
    assert_eq!(
        wb.eval_formula_display("=COUNT(t![Amount])", None, None),
        "2"
    );
    assert_eq!(
        wb.eval_formula_display("=LOOKUP(\"b\", t![Name], t![Amount])", None, None),
        "10.00 €"
    );
    assert_eq!(wb.eval_formula_display("=1/3", None, None), "0.3333");
    assert_eq!(wb.eval_formula_display("=\"x\"", None, None), "x");
}

#[test]
fn cell_display_rules() {
    let mut s = src(
        None,
        &["A", "B", "C"],
        &[
            &["**12**", "1200", "text"],
            &["2024-01-05", "TRUE", "1 234"],
            &["", "x"],
        ],
    );
    s.formats = vec![
        ("B".into(), "0.00".into()),
        ("A".into(), "date:D MMM YYYY".into()),
    ];
    let tb = &book(vec![s]).evaluate()[0];
    assert_eq!(tb.rows[0][0].value, n(12.0));
    assert_eq!(tb.rows[0][0].display, "12");
    assert_eq!(tb.rows[1][0].display, "5 Jan 2024");
    assert_eq!(tb.rows[0][1].display, "1,200.00");
    assert_eq!(tb.rows[1][1].display, "TRUE");
    assert_eq!(tb.rows[2][1].display, "x");
    assert_eq!(tb.rows[1][2].display, "1 234");
    assert_eq!(tb.rows[1][2].value, n(1234.0));
    // Rows shorter than the header are padded with blanks.
    assert_eq!(tb.rows[2].len(), 3);
    assert_eq!(tb.rows[2][2].value, Value::Blank);
    assert_eq!(tb.rows[2][2].raw, "");
}

#[test]
fn format_by_column_letter_and_unknown_columns() {
    let mut s = src(None, &["X"], &[&["0.5"]]);
    s.formats = vec![("A".into(), "0%".into()), ("Nope".into(), "0".into())];
    let tb = &book(vec![s]).evaluate()[0];
    assert_eq!(tb.formats, vec![Some("0%".to_string())]);
    assert_eq!(tb.rows[0][0].display, "50%");
}

#[test]
fn absolute_references() {
    let out = book(vec![src(
        None,
        &["A", "B"],
        &[&["2", "=$A$1+A$1+$A1"], &["3", "=SUM($A$1:A2)"]],
    )])
    .evaluate();
    assert_eq!(out[0].rows[0][1].value, n(6.0));
    assert_eq!(out[0].rows[1][1].value, n(5.0));
    assert!(matches!(
        book(vec![src(None, &["A"], &[&["=1+$"]])]).evaluate()[0].rows[0][0].value,
        Value::Error(_)
    ));
}

#[test]
fn cell_limits() {
    let rows: Vec<Vec<String>> = (0..10_001).map(|i| vec![i.to_string()]).collect();
    let big = TableSource {
        id: None,
        headers: vec!["A".into()],
        rows,
        formats: vec![],
    };
    let wb = book(vec![
        big.clone(),
        src(None, &["A"], &[&["=SUM(table1!A1:A3)"]]),
    ]);
    let out = wb.evaluate();
    assert_eq!(out[0].rows[9_999][0].value, n(9_999.0));
    match &out[0].rows[10_000][0].value {
        Value::Error(e) => {
            assert_eq!(e.kind, ErrorKind::Ref);
            assert!(e.message.contains("10,000"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(out[0].rows[10_000][0].display, "#REF!");
    assert_eq!(out[1].rows[0][0].value, n(3.0));

    let tables: Vec<TableSource> = (0..6).map(|_| big.clone()).collect();
    let out = book(tables).evaluate();
    assert_eq!(out[4].rows[9_999][0].value, n(9_999.0));
    match &out[5].rows[0][0].value {
        Value::Error(e) => assert!(e.message.contains("50,000"), "{}", e.message),
        other => panic!("{other:?}"),
    }
}

#[test]
fn thousand_rows_evaluate_quickly() {
    let mut rows: Vec<Vec<String>> = (0..1000)
        .map(|i| {
            vec![
                format!("item {i}"),
                format!("{}.5", i % 97),
                "=[@Amount]/SUM([Amount])".to_string(),
                "=[@Amount]*2".to_string(),
            ]
        })
        .collect();
    rows.push(vec![
        "Total".into(),
        "=SUM([Amount])".into(),
        "=SUM(C)".into(),
        "=AVG(D)".into(),
    ]);
    rows.push(vec![
        "Max".into(),
        "=MAX([Amount])".into(),
        "=MAX(C)".into(),
        "=MEDIAN(D)".into(),
    ]);
    let mut s = TableSource {
        id: None,
        headers: vec![
            "Item".into(),
            "Amount".into(),
            "Share".into(),
            "Double".into(),
        ],
        rows,
        formats: vec![],
    };
    s.formats = parse_format_attr("Amount: 0.00 €; Share: 0.0%");
    let wb = book(vec![s]);
    let start = Instant::now();
    let out = wb.evaluate();
    let elapsed = start.elapsed();
    assert!(elapsed.as_millis() < 200, "evaluation took {elapsed:?}");
    assert_eq!(out[0].summary_start, 1000);
    approx(&out[0].rows[1000][2].value, 1.0);
}

#[test]
fn functions_list_is_sorted_and_callable() {
    let list = functions();
    assert_eq!(list.len(), 46);
    assert!(list.windows(2).all(|w| w[0].name < w[1].name));
    for name in [
        "SUM", "AVG", "AVERAGE", "SPARK", "LOOKUP", "WEEKDAY", "PROGRESS", "COUNTIF", "AVGIF",
    ] {
        assert!(list.iter().any(|i| i.name == name), "{name}");
    }
    for info in list {
        assert!(info.signature.starts_with(info.name) && !info.help.is_empty());
        let v = f(&format!("={}(1, 1, 1, 1)", info.name));
        assert_ne!(kind(&v), Some(ErrorKind::Name), "{}", info.name);
    }
}

#[test]
fn value_helpers() {
    assert_eq!(n(2.5).as_number(), Some(2.5));
    assert_eq!(Value::Bool(true).as_number(), Some(1.0));
    assert_eq!(date(1970, 1, 2).as_number(), Some(1.0));
    assert_eq!(t("x").as_number(), None);
    assert_eq!(Value::Blank.as_number(), None);
    assert_eq!(n(0.5).to_string(), "0.5");
    assert_eq!(date(2024, 1, 2).to_string(), "2024-01-02");
    assert!(matches_criterion(&n(150.0), ">100", &Locale::default()));
}

/// Minimal deterministic PRNG for property tests.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Random arithmetic expression and its expected value.
fn random_expr(rng: &mut Lcg, depth: u32) -> (String, f64) {
    if depth == 0 || rng.below(3) == 0 {
        let v = rng.below(20) as f64;
        return (format!("{v}"), v);
    }
    let (a, x) = random_expr(rng, depth - 1);
    let (b, y) = random_expr(rng, depth - 1);
    match rng.below(4) {
        0 => (format!("({a} + {b})"), x + y),
        1 => (format!("({a}-{b})"), x - y),
        2 => (format!("{a}*{b}"), x * y),
        _ => (format!("-({a})"), -x),
    }
}

#[test]
fn property_random_arithmetic_matches_reference() {
    let mut rng = Lcg(42);
    let wb = book(vec![]);
    for _ in 0..500 {
        let (text, expected) = random_expr(&mut rng, 6);
        let v = wb.eval_formula(&text, None, None);
        match v {
            Value::Number(x) => assert!(
                (x - expected).abs() <= 1e-9 * expected.abs().max(1.0),
                "{text}: {x} != {expected}"
            ),
            other => panic!("{text}: {other:?}"),
        }
    }
}

#[test]
fn property_random_input_never_panics() {
    const PIECES: &[&str] = &[
        "SUM(",
        "IF(",
        "LOOKUP(",
        "SPARK(",
        ")",
        "(",
        ",",
        ";",
        ":",
        "!",
        "[",
        "]",
        "[@",
        "@",
        "A",
        "B2",
        "Z99",
        "table1!",
        "x!",
        "\"",
        "\"txt\"",
        "1",
        "0",
        "1e308",
        "-",
        "+",
        "*",
        "/",
        "^",
        "%",
        "&",
        "=",
        "<>",
        "<",
        ">",
        " ",
        "TRUE",
        "żółw",
        "✓",
        "\u{0}",
        "[Amount]",
        "[@Amount]",
        "B:B",
        "1/0",
        "DATE(",
        "9999999999999999999",
    ];
    let mut rng = Lcg(7);
    let wb = sample();
    for _ in 0..3000 {
        let len = rng.below(14) as usize;
        let s: String = (0..len)
            .map(|_| PIECES[rng.below(PIECES.len() as u64) as usize])
            .collect();
        let _ = wb.eval_formula(&s, Some(0), Some(rng.below(6) as usize));
        let _ = wb.eval_formula_display(&s, None, None);
        let _ = parse_cell(&s, &Locale::default());
        let _ = matches_criterion(&n(1.0), &s, &Locale::default());
        let _ = format_value(&n(1234.5), Some(&s), &Locale::default());
    }
    // Random tables of formulas referencing each other.
    for seed in 0..40 {
        let mut rng = Lcg(seed);
        let rows: Vec<Vec<String>> = (0..8)
            .map(|_| {
                (0..3)
                    .map(|_| {
                        let len = rng.below(6) as usize;
                        let body: String = (0..len)
                            .map(|_| PIECES[rng.below(PIECES.len() as u64) as usize])
                            .collect();
                        if rng.below(2) == 0 {
                            format!("={body}")
                        } else {
                            body
                        }
                    })
                    .collect()
            })
            .collect();
        let s = TableSource {
            id: None,
            headers: vec!["A".into(), "Amount".into(), "C".into()],
            rows,
            formats: vec![],
        };
        let _ = book(vec![s.clone(), s]).evaluate();
    }
}

#[test]
fn huge_values_and_deep_input_are_safe() {
    let wb = sample();
    assert_eq!(
        kind(&wb.eval_formula(&format!("={}", "(".repeat(10_000)), None, None)),
        Some(ErrorKind::Parse)
    );
    assert_eq!(
        kind(&wb.eval_formula(&"=1+".repeat(5_000), None, None)),
        Some(ErrorKind::Parse)
    );
    assert_eq!(
        kind(&wb.eval_formula("=ZZZZZZZZZZ1", Some(0), None)),
        Some(ErrorKind::Ref)
    );
    assert_eq!(
        kind(&wb.eval_formula("=A99999999999999999999999", Some(0), None)),
        Some(ErrorKind::Ref)
    );
    assert_eq!(
        kind(&wb.eval_formula("=SUM(A1:A99999999999999999999)", Some(0), None)),
        None
    );
    assert_eq!(kind(&wb.eval_formula("=ROUND(1, 1e300)", None, None)), None);
    assert_eq!(
        kind(&wb.eval_formula("=LEFT(\"x\", 1e300)", None, None)),
        None
    );
    assert_eq!(
        kind(&wb.eval_formula("=DATE(2024, 1, 1) + 1e300", None, None)),
        Some(ErrorKind::Value)
    );
    let v = parse_cell(&"9".repeat(400), &Locale::default());
    assert!(matches!(v, Value::Text(_)));
}
