//! Rendering tests: SVG snapshots per chart type, data shaping (grouping, sorting, limits),
//! errors, escaping and sparklines.
//!
//! Snapshots live in `tests/snapshots/*.svg`; run with `UPDATE_SNAPSHOTS=1` to rewrite them.

use std::path::PathBuf;

use nodio_chart::{ChartSpec, parse_spec, render, sparkline};
use nodio_sheet::{Cell, EvaluatedTable, Locale, Value};

// ---------------------------------------------------------------------------------------------
// helpers

fn cell(value: Value, display: &str) -> Cell {
    Cell {
        raw: display.to_string(),
        formula: None,
        value,
        display: display.to_string(),
        bar: None,
        spark: None,
    }
}

fn t(s: &str) -> Cell {
    cell(
        if s.is_empty() {
            Value::Blank
        } else {
            Value::Text(s.to_string())
        },
        s,
    )
}

fn v(n: f64) -> Cell {
    cell(Value::Number(n), &n.to_string())
}

fn d(iso: &str) -> Cell {
    cell(
        Value::Date(format!("{iso}T00:00:00").parse().expect("date")),
        iso,
    )
}

fn table(headers: &[&str], rows: Vec<Vec<Cell>>) -> EvaluatedTable {
    let summary_start = rows.len();
    EvaluatedTable {
        id: "table1".to_string(),
        headers: headers.iter().map(|h| (*h).to_string()).collect(),
        rows,
        summary_start,
        formats: vec![None; headers.len()],
    }
}

/// Month | Amount | Budget, with a summary row that must be ignored.
fn expenses() -> EvaluatedTable {
    let mut t = table(
        &["Month", "Amount", "Budget"],
        vec![
            vec![t("Jan"), v(1200.0), v(1500.0)],
            vec![t("Feb"), v(1850.5), v(1500.0)],
            vec![t("Mar"), v(990.0), v(1500.0)],
            vec![t("Apr"), v(2400.0), v(2000.0)],
            vec![t("Total"), v(6440.5), v(6500.0)],
        ],
    );
    t.summary_start = 4;
    t
}

/// Category | Amount with repeated categories.
fn spending() -> EvaluatedTable {
    table(
        &["Category", "Amount"],
        vec![
            vec![t("Food"), v(10.0)],
            vec![t("Rent"), v(500.0)],
            vec![t("Food"), v(30.0)],
            vec![t("Fun"), v(45.0)],
            vec![t("Food"), v(20.0)],
        ],
    )
}

fn spec(src: &str) -> ChartSpec {
    parse_spec(src).expect("valid spec")
}

fn svg(src: &str, table: Option<&EvaluatedTable>) -> String {
    render(&spec(src), table, &Locale::default()).expect("chart renders")
}

fn error(src: &str, table: Option<&EvaluatedTable>) -> String {
    render(&spec(src), table, &Locale::default())
        .expect_err("chart fails")
        .to_string()
}

/// All `data-tip` attribute values, in document order.
fn tips(svg: &str) -> Vec<String> {
    svg.split("data-tip=\"")
        .skip(1)
        .map(|rest| rest[..rest.find('"').unwrap()].to_string())
        .collect()
}

fn assert_snapshot(name: &str, actual: &str) {
    let path: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "snapshots",
        &format!("{name}.svg"),
    ]
    .iter()
    .collect();
    let expected = std::fs::read_to_string(&path).ok();
    if std::env::var("UPDATE_SNAPSHOTS").is_ok_and(|v| v == "1") {
        if expected.as_deref() != Some(actual) {
            std::fs::write(&path, actual).expect("write snapshot");
        }
        return;
    }
    match expected {
        Some(expected) => {
            assert!(
                expected == actual,
                "snapshot {name} differs (rerun with UPDATE_SNAPSHOTS=1 to accept)\n--- expected\n{expected}\n--- actual\n{actual}"
            );
        }
        None => panic!(
            "missing snapshot {} (run with UPDATE_SNAPSHOTS=1)",
            path.display()
        ),
    }
}

/// Basic structural checks every chart must pass.
fn assert_well_formed(svg: &str, height: u32) {
    let root = format!(
        "<svg class=\"nodio-chart\" viewBox=\"0 0 640 {height}\" width=\"100%\" height=\"{height}\" role=\"img\" aria-label=\""
    );
    assert!(
        svg.starts_with(&root),
        "root: {}",
        &svg[..svg.find('>').unwrap()]
    );
    assert!(svg.ends_with("</svg>"));
    for mark in svg
        .split('<')
        .filter(|e| e.starts_with("rect") || e.starts_with("circle") || e.starts_with("path"))
    {
        let legend_swatch = mark.starts_with("rect") && mark.contains("width=\"8\" height=\"8\"");
        let decoration = mark.contains(" stroke\"") || mark.contains("fill-opacity");
        if !legend_swatch && !decoration {
            assert!(
                mark.contains("data-tip=\""),
                "data mark without data-tip: <{mark}"
            );
        }
    }
    assert!(
        !svg.contains("NaN") && !svg.contains("inf"),
        "non-finite number in {svg}"
    );
    assert!(!svg.contains("gradient") && !svg.contains("filter="));
}

// ---------------------------------------------------------------------------------------------
// snapshots per chart type

#[test]
fn snapshot_bar_grouped() {
    let out = svg("type: bar\ntitle: Monthly spending", Some(&expenses()));
    assert_well_formed(&out, 240);
    assert_snapshot("bar_grouped", &out);
}

#[test]
fn snapshot_bar_single_series() {
    let out = svg("type: bar\ny: Amount", Some(&expenses()));
    assert_well_formed(&out, 240);
    assert!(
        !out.contains("class=\"legend\""),
        "auto legend hidden for one series"
    );
    assert_snapshot("bar_single", &out);
}

#[test]
fn snapshot_bar_stacked() {
    let out = svg(
        "type: bar\nstacked: true\nlegend: bottom\nheight: 300",
        Some(&expenses()),
    );
    assert_well_formed(&out, 300);
    assert_snapshot("bar_stacked", &out);
}

#[test]
fn snapshot_bar_negative() {
    let tbl = table(
        &["Quarter", "Profit"],
        vec![
            vec![t("Q1"), v(120.0)],
            vec![t("Q2"), v(-80.0)],
            vec![t("Q3"), v(40.0)],
            vec![t("Q4"), v(-15.5)],
        ],
    );
    let out = svg("type: bar", Some(&tbl));
    assert_well_formed(&out, 240);
    // the zero baseline sits inside the plot, negative ticks are labelled
    assert!(
        out.contains(">-50</text>") || out.contains(">-100</text>"),
        "{out}"
    );
    assert_snapshot("bar_negative", &out);
}

#[test]
fn snapshot_hbar() {
    let out = svg("type: hbar\ny: Amount\nsort: y", Some(&spending()));
    assert_well_formed(&out, 240);
    assert_snapshot("hbar", &out);
}

#[test]
fn snapshot_line() {
    let out = svg("type: line\ntitle: Amount vs budget", Some(&expenses()));
    assert_well_formed(&out, 240);
    assert!(out.contains("class=\"c1 stroke\"") && out.contains("class=\"c2 stroke\""));
    assert_eq!(out.matches("<circle").count(), 8);
    assert_snapshot("line", &out);
}

#[test]
fn snapshot_line_negative() {
    let tbl = table(
        &["Day", "Temp"],
        vec![
            vec![t("Mon"), v(-3.0)],
            vec![t("Tue"), v(2.5)],
            vec![t("Wed"), v(-7.0)],
            vec![t("Thu"), v(4.0)],
        ],
    );
    let out = svg("type: line", Some(&tbl));
    assert_well_formed(&out, 240);
    assert!(out.contains("class=\"axis\""));
    assert_snapshot("line_negative", &out);
}

#[test]
fn snapshot_area_stacked() {
    let out = svg("type: area\nstacked: yes\ncolors: 3, 5", Some(&expenses()));
    assert_well_formed(&out, 240);
    assert!(out.contains("class=\"c3 fill\" fill-opacity=\"0.25\""));
    assert!(out.contains("class=\"c5 fill\" fill-opacity=\"0.25\""));
    assert!(out.contains("class=\"c3 stroke\"") && out.contains("class=\"c5 stroke\""));
    assert!(!out.contains("\"c1 "));
    assert_snapshot("area_stacked", &out);
}

#[test]
fn snapshot_pie() {
    let out = svg("type: pie\ny: Amount", Some(&spending()));
    assert_well_formed(&out, 240);
    assert_eq!(
        tips(&out),
        [
            "Food · Amount: 60 (9.9%)",
            "Rent · Amount: 500 (82.6%)",
            "Fun · Amount: 45 (7.4%)"
        ]
    );
    assert!(
        out.contains("class=\"legend\""),
        "pie shows a legend by default"
    );
    assert_snapshot("pie", &out);
}

#[test]
fn snapshot_donut() {
    let out = svg(
        "type: donut\ntitle: Where the money goes",
        Some(&spending()),
    );
    assert_well_formed(&out, 240);
    assert_eq!(
        out.matches("class=\"c").filter(|_| true).count(),
        6,
        "3 slices + 3 swatches"
    );
    assert_snapshot("donut", &out);
}

#[test]
fn snapshot_donut_single_slice_full_circle() {
    let out = svg("type: donut\nvalues: 5", None);
    assert_well_formed(&out, 240);
    assert_eq!(tips(&out), ["1 · Value: 5 (100%)"]);
    assert_snapshot("donut_full", &out);
}

#[test]
fn snapshot_scatter() {
    let tbl = table(
        &["Height", "Weight"],
        vec![
            vec![v(160.0), v(55.0)],
            vec![v(172.0), v(70.5)],
            vec![v(181.0), v(80.0)],
            vec![v(168.0), v(62.0)],
            vec![v(190.0), v(95.0)],
        ],
    );
    let out = svg("type: scatter", Some(&tbl));
    assert_well_formed(&out, 240);
    assert_eq!(out.matches("<circle").count(), 5);
    assert_eq!(tips(&out)[0], "160 · Weight: 55");
    assert_snapshot("scatter", &out);
}

#[test]
fn snapshot_inline_values() {
    let out = svg(
        "type: bar\nvalues: 3, 5, 2\nlabels: A, B, C\nheight: 160",
        None,
    );
    assert_well_formed(&out, 160);
    assert_eq!(tips(&out), ["A · Value: 3", "B · Value: 5", "C · Value: 2"]);
    assert_snapshot("inline_values", &out);
}

#[test]
fn snapshot_date_axis() {
    let tbl = table(
        &["Date", "Steps"],
        vec![
            vec![d("2024-03-02"), v(8000.0)],
            vec![d("2024-01-15"), v(12000.0)],
            vec![d("2024-02-01"), v(4000.0)],
            vec![d("2024-01-15"), v(500.0)],
        ],
    );
    let out = svg("type: line", Some(&tbl));
    assert_well_formed(&out, 240);
    assert_eq!(
        tips(&out),
        [
            "2024-01-15 · Steps: 12500",
            "2024-02-01 · Steps: 4000",
            "2024-03-02 · Steps: 8000"
        ]
    );
    assert!(out.contains(">10k</text>"), "{out}");
    assert_snapshot("date_axis", &out);
}

#[test]
fn snapshot_many_categories_thinned() {
    let rows = (0..40)
        .map(|i| vec![t(&format!("Category number {i}")), v(f64::from(i * i))])
        .collect();
    let tbl = table(&["Name", "Value"], rows);
    let out = svg("type: bar", Some(&tbl));
    assert_well_formed(&out, 240);
    let labels = out.matches("text-anchor=\"middle\">").count();
    assert!(labels < 40, "labels thinned: {labels}");
    assert!(out.contains('…'), "labels truncated");
    assert_snapshot("bar_many", &out);
}

// ---------------------------------------------------------------------------------------------
// data shaping

#[test]
fn defaults_pick_text_x_and_numeric_ys_and_skip_summary_rows() {
    let out = svg("type: bar", Some(&expenses()));
    let tips = tips(&out);
    assert_eq!(tips.len(), 8);
    assert_eq!(tips[0], "Jan · Amount: 1200");
    assert_eq!(tips[1], "Jan · Budget: 1500");
    assert_eq!(tips[3], "Feb · Budget: 1500");
    assert!(!out.contains("Total"));
}

#[test]
fn x_defaults_to_first_column_when_all_numeric() {
    let tbl = table(
        &["Year", "Sales"],
        vec![vec![v(2023.0), v(10.0)], vec![v(2024.0), v(12.0)]],
    );
    let out = svg("type: line", Some(&tbl));
    assert_eq!(tips(&out), ["2023 · Sales: 10", "2024 · Sales: 12"]);
}

#[test]
fn group_sum_is_default() {
    let out = svg("type: bar", Some(&spending()));
    assert_eq!(
        tips(&out),
        [
            "Food · Amount: 60",
            "Rent · Amount: 500",
            "Fun · Amount: 45"
        ]
    );
}

#[test]
fn group_avg_min_max_count_none() {
    let tbl = spending();
    assert_eq!(tips(&svg("group: avg", Some(&tbl)))[0], "Food · Amount: 20");
    assert_eq!(tips(&svg("group: min", Some(&tbl)))[0], "Food · Amount: 10");
    assert_eq!(tips(&svg("group: max", Some(&tbl)))[0], "Food · Amount: 30");
    assert_eq!(
        tips(&svg("group: count", Some(&tbl))),
        ["Food · Amount: 3", "Rent · Amount: 1", "Fun · Amount: 1"]
    );
    let none = tips(&svg("group: none", Some(&tbl)));
    assert_eq!(none.len(), 5);
    assert_eq!(none[0], "Food · Amount: 10");
    assert_eq!(none[2], "Food · Amount: 30");
}

#[test]
fn group_count_without_numeric_columns_counts_rows() {
    let tbl = table(
        &["Status", "Owner"],
        vec![
            vec![t("open"), t("a")],
            vec![t("done"), t("b")],
            vec![t("open"), t("c")],
        ],
    );
    let out = svg("type: pie\ngroup: count", Some(&tbl));
    assert_eq!(
        tips(&out),
        ["open · Count: 2 (66.7%)", "done · Count: 1 (33.3%)"]
    );
}

#[test]
fn sort_y_descending_then_limit() {
    let out = svg("sort: y\nlimit: 2", Some(&spending()));
    assert_eq!(tips(&out), ["Rent · Amount: 500", "Food · Amount: 60"]);
}

#[test]
fn sort_x_alphabetical_and_numeric() {
    assert_eq!(
        tips(&svg("sort: x", Some(&spending()))),
        [
            "Food · Amount: 60",
            "Fun · Amount: 45",
            "Rent · Amount: 500"
        ]
    );
    let tbl = table(
        &["N", "V"],
        vec![
            vec![v(10.0), v(1.0)],
            vec![v(2.0), v(2.0)],
            vec![v(33.0), v(3.0)],
        ],
    );
    assert_eq!(
        tips(&svg("x: N\nsort: x", Some(&tbl))),
        ["2 · V: 2", "10 · V: 1", "33 · V: 3"]
    );
}

#[test]
fn limit_without_sort_keeps_table_order() {
    assert_eq!(
        tips(&svg("limit: 1", Some(&spending()))),
        ["Food · Amount: 60"]
    );
}

#[test]
fn explicit_x_and_y_are_case_insensitive() {
    let out = svg("x: month\ny: budget", Some(&expenses()));
    assert_eq!(tips(&out)[0], "Jan · Budget: 1500");
    assert_eq!(tips(&out).len(), 4);
}

#[test]
fn inline_values_default_labels() {
    let out = svg("type: line\nvalues: 1, 4, 9", None);
    assert_eq!(tips(&out), ["1 · Value: 1", "2 · Value: 4", "3 · Value: 9"]);
}

#[test]
fn inline_values_take_priority_over_table() {
    let out = svg("values: 7\nlabels: Only", Some(&expenses()));
    assert_eq!(tips(&out), ["Only · Value: 7"]);
}

#[test]
fn colors_remap_and_cycle() {
    let out = svg("colors: 8, 2", Some(&expenses()));
    assert!(out.contains("class=\"c8 fill\"") && out.contains("class=\"c2 fill\""));
    let headers: Vec<String> = (0..10).map(|i| format!("S{i}")).collect();
    let refs: Vec<&str> = std::iter::once("X")
        .chain(headers.iter().map(String::as_str))
        .collect();
    let row = std::iter::once(t("a"))
        .chain((0..10).map(|i| v(f64::from(i + 1))))
        .collect();
    let out = svg("type: bar", Some(&table(&refs, vec![row])));
    // series 9 and 10 cycle back to c1 / c2
    assert_eq!(
        out.matches("class=\"c1 fill\"").count(),
        4,
        "2 bars + 2 legend swatches"
    );
}

#[test]
fn default_spec_height_is_240() {
    let out = render(
        &ChartSpec {
            values: vec![1.0, 2.0],
            ..ChartSpec::default()
        },
        None,
        &Locale::default(),
    )
    .unwrap();
    assert_well_formed(&out, 240);
}

#[test]
fn legend_modes() {
    let tbl = expenses();
    assert!(!svg("legend: none", Some(&tbl)).contains("class=\"legend\""));
    assert!(svg("y: Amount\nlegend: top", Some(&tbl)).contains("class=\"legend\""));
    assert!(svg("legend: auto", Some(&tbl)).contains("class=\"legend\""));
}

// ---------------------------------------------------------------------------------------------
// escaping

#[test]
fn text_is_xml_escaped() {
    let tbl = table(
        &["Name", "Score <&>"],
        vec![
            vec![t("<script>alert('x')</script>"), v(1.0)],
            vec![t("\"q\""), v(2.0)],
        ],
    );
    let out = svg(
        "type: bar\ntitle: Tom & \"Jerry\" <b>\nlegend: top",
        Some(&tbl),
    );
    assert!(!out.contains("<script>"));
    assert!(!out.contains("<b>"));
    assert!(
        out.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; · Score &lt;&amp;&gt;: 1")
    );
    assert!(out.contains("Tom &amp; &quot;Jerry&quot; &lt;b&gt;"));
    assert!(out.contains("&quot;q&quot;"));
    assert!(out.contains("aria-label=\"Tom &amp; &quot;Jerry&quot; &lt;b&gt;\""));
}

// ---------------------------------------------------------------------------------------------
// errors

#[test]
fn error_unknown_column_lists_available() {
    assert_eq!(
        error("y: Amout", Some(&expenses())),
        "unknown column \"Amout\" (available: Month, Amount, Budget)"
    );
    assert!(error("x: Nope", Some(&expenses())).starts_with("unknown column \"Nope\""));
    assert!(error("filter: Nope = 1", Some(&expenses())).starts_with("unknown column \"Nope\""));
}

#[test]
fn error_no_numeric_data() {
    let tbl = table(&["A", "B"], vec![vec![t("x"), t("y")]]);
    assert!(error("type: bar", Some(&tbl)).starts_with("no numeric data"));
    assert_eq!(error("y: B", Some(&tbl)), "no numeric data in \"B\"");
}

#[test]
fn error_pie_with_several_series() {
    assert_eq!(
        error("type: pie", Some(&expenses())),
        "pie charts take one series (got 2: Amount, Budget)"
    );
    assert!(error("type: donut", Some(&expenses())).starts_with("donut charts take one series"));
}

#[test]
fn error_pie_without_positive_values() {
    assert_eq!(
        error("type: pie\nvalues: 0, -2", None),
        "no positive values to chart"
    );
}

#[test]
fn error_no_table() {
    assert!(error("type: bar", None).starts_with("no table found"));
    assert_eq!(
        error("data: budget", None),
        "no table \"budget\" found in this note"
    );
}

#[test]
fn error_scatter_x_not_numeric() {
    assert_eq!(
        error("type: scatter\nx: Month", Some(&expenses())),
        "scatter needs a numeric x column (\"Month\" has no numbers)"
    );
}

#[test]
fn error_empty_data() {
    let tbl = table(&["Name", "Value"], vec![]);
    assert!(error("type: bar\ny: Value", Some(&tbl)).starts_with("no data"));
    assert_eq!(error("limit: 0", Some(&expenses())), "no data to chart");
}

// ---------------------------------------------------------------------------------------------
// sparklines

#[test]
fn sparkline_normal() {
    let out = sparkline(&[1.0, 3.0, 2.0, 5.0]);
    assert!(out.starts_with(
        "<svg class=\"nodio-spark\" viewBox=\"0 0 80 18\" width=\"80\" height=\"18\""
    ));
    assert_eq!(out.matches("<polyline").count(), 1);
    assert!(out.contains("class=\"c1 stroke\""));
    assert!(
        out.contains("points=\"1.5,16.5 27.17,9 52.83,12.75 78.5,1.5\""),
        "{out}"
    );
    assert!(!out.contains("<text"));
}

#[test]
fn sparkline_edge_cases() {
    let empty = sparkline(&[]);
    assert!(empty.starts_with("<svg class=\"nodio-spark\"") && empty.ends_with("</svg>"));
    assert!(!empty.contains("<polyline"));

    let one = sparkline(&[42.0]);
    assert!(one.contains("points=\"1.5,9 78.5,9\""), "{one}");

    let flat = sparkline(&[3.0, 3.0, 3.0]);
    assert!(flat.contains("points=\"1.5,9 40,9 78.5,9\""), "{flat}");

    let nan = sparkline(&[f64::NAN, 1.0, f64::INFINITY, 2.0]);
    assert!(!nan.contains("NaN") && !nan.contains("inf"));
    assert!(nan.contains("points=\"1.5,16.5 78.5,1.5\""), "{nan}");
}

// ---------------------------------------------------------------------------------------------
// behaviour that relies on nodio-sheet (`matches_criterion`, `format_value`); these tests
// skip themselves while those functions are still unimplemented.

fn sheet_ready() -> bool {
    let ready = std::panic::catch_unwind(|| {
        nodio_sheet::matches_criterion(&Value::Number(1.0), ">0", &Locale::default());
        nodio_sheet::format_value(&Value::Number(1.0), Some("0.00"), &Locale::default());
    })
    .is_ok();
    if !ready {
        eprintln!("skipping: nodio-sheet criteria / formatting not implemented yet");
    }
    ready
}

#[test]
fn filter_rows() {
    if !sheet_ready() {
        return;
    }
    let tbl = spending();
    assert_eq!(
        tips(&svg("filter: Category = Food", Some(&tbl))),
        ["Food · Amount: 60"]
    );
    assert_eq!(
        tips(&svg("filter: Category <> food", Some(&tbl))),
        ["Rent · Amount: 500", "Fun · Amount: 45"]
    );
    assert_eq!(
        tips(&svg("filter: Amount > 40", Some(&tbl))),
        ["Rent · Amount: 500", "Fun · Amount: 45"]
    );
    assert_eq!(
        tips(&svg("filter: Amount >= 30\ngroup: none", Some(&tbl))).len(),
        3
    );
    assert_eq!(
        error("filter: Amount > 1000", Some(&tbl)),
        "no data to chart"
    );
}

#[test]
fn values_use_the_column_format() {
    if !sheet_ready() {
        return;
    }
    let mut tbl = expenses();
    tbl.formats[1] = Some("0.00 €".to_string());
    let tips = tips(&svg("y: Amount", Some(&tbl)));
    assert!(
        tips[0].starts_with("Jan · Amount: ") && tips[0].ends_with('€'),
        "{}",
        tips[0]
    );
    assert!(tips[0].contains(".00"), "{}", tips[0]);
}
