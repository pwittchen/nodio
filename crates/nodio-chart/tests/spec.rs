//! `parse_spec` tests: every key, comments, defaults and errors.

use nodio_chart::{ChartSpec, ChartType, Group, Legend, SortBy, parse_spec};

fn parse(src: &str) -> ChartSpec {
    parse_spec(src).expect("valid spec")
}

fn err(src: &str) -> String {
    parse_spec(src).expect_err("invalid spec").to_string()
}

#[test]
fn defaults() {
    let s = parse("");
    assert_eq!(s.kind, ChartType::Bar);
    assert_eq!(s.height, 240);
    assert_eq!(s.group, Group::Sum);
    assert_eq!(s.legend, Legend::Auto);
    assert_eq!(s.sort, SortBy::None);
    assert!(!s.stacked);
    assert_eq!(s.data, None);
    assert_eq!(s.x, None);
    assert!(s.y.is_empty() && s.colors.is_empty() && s.values.is_empty() && s.labels.is_empty());
    assert_eq!(s.filter, None);
    assert_eq!(s.limit, None);
    assert_eq!(s.title, None);
}

#[test]
fn full_spec_from_the_spec_document() {
    let s = parse(
        "type: bar            # bar | hbar | line | area | pie | donut | scatter
data: expenses       # table id / tableN in this note; default: the nearest table above
x: Month             # column for categories / x axis
y: Amount, Budget    # one or more numeric columns (series)
group: sum           # how rows with the same x are combined: sum | avg | min | max | count | none
title: Monthly spending
stacked: false
height: 240          # px, 120–600
legend: auto         # auto | top | bottom | none
",
    );
    assert_eq!(
        s,
        ChartSpec {
            kind: ChartType::Bar,
            data: Some("expenses".into()),
            x: Some("Month".into()),
            y: vec!["Amount".into(), "Budget".into()],
            group: Group::Sum,
            title: Some("Monthly spending".into()),
            stacked: false,
            height: 240,
            legend: Legend::Auto,
            ..parse("")
        }
    );
}

#[test]
fn every_type() {
    for (text, kind) in [
        ("bar", ChartType::Bar),
        ("hbar", ChartType::Hbar),
        ("line", ChartType::Line),
        ("area", ChartType::Area),
        ("pie", ChartType::Pie),
        ("donut", ChartType::Donut),
        ("scatter", ChartType::Scatter),
        ("LINE", ChartType::Line),
    ] {
        assert_eq!(parse(&format!("type: {text}")).kind, kind, "{text}");
    }
}

#[test]
fn every_group_legend_and_sort() {
    for (text, g) in [
        ("sum", Group::Sum),
        ("avg", Group::Avg),
        ("average", Group::Avg),
        ("min", Group::Min),
        ("max", Group::Max),
        ("count", Group::Count),
        ("none", Group::None),
    ] {
        assert_eq!(parse(&format!("group: {text}")).group, g);
    }
    for (text, l) in [
        ("auto", Legend::Auto),
        ("top", Legend::Top),
        ("bottom", Legend::Bottom),
        ("none", Legend::None),
    ] {
        assert_eq!(parse(&format!("legend: {text}")).legend, l);
    }
    for (text, o) in [("x", SortBy::X), ("Y", SortBy::Y), ("none", SortBy::None)] {
        assert_eq!(parse(&format!("sort: {text}")).sort, o);
    }
}

#[test]
fn keys_are_case_insensitive_and_unknown_keys_ignored() {
    let s = parse("TYPE: line\nTitle: Hello\nfoo: bar\nnot a key value line\n  Y : A ,B,,  C ");
    assert_eq!(s.kind, ChartType::Line);
    assert_eq!(s.title.as_deref(), Some("Hello"));
    assert_eq!(s.y, ["A", "B", "C"]);
}

#[test]
fn comments() {
    let s =
        parse("# a comment line\ntitle: Issue#42 fixed # trailing\n   # indented comment\nx: C#");
    assert_eq!(s.title.as_deref(), Some("Issue#42 fixed"));
    assert_eq!(s.x.as_deref(), Some("C#"));
    // a `#` after whitespace always starts a comment
    assert_eq!(parse("title: Issue #42").title.as_deref(), Some("Issue"));
    let s = parse("title: Q#1");
    assert_eq!(s.title.as_deref(), Some("Q#1"));
}

#[test]
fn values_may_contain_colons() {
    assert_eq!(
        parse("title: Ratio: 3:1").title.as_deref(),
        Some("Ratio: 3:1")
    );
}

#[test]
fn stacked_values() {
    for t in ["true", "yes", "on", "1", "TRUE"] {
        assert!(parse(&format!("stacked: {t}")).stacked);
    }
    for f in ["false", "no", "off", "0"] {
        assert!(!parse(&format!("stacked: {f}")).stacked);
    }
    assert_eq!(
        err("stacked: maybe"),
        "invalid stacked \"maybe\" (expected true or false)"
    );
}

#[test]
fn height_is_clamped() {
    assert_eq!(parse("height: 300").height, 300);
    assert_eq!(parse("height: 300px").height, 300);
    assert_eq!(parse("height: 10").height, 120);
    assert_eq!(parse("height: 9000").height, 600);
    assert_eq!(parse("height: 199.6").height, 200);
    assert!(err("height: tall").starts_with("invalid height \"tall\""));
}

#[test]
fn filter_operators() {
    let f = |src: &str| parse(&format!("filter: {src}")).filter.unwrap();
    assert_eq!(f("Category = Food"), ("Category".into(), "Food".into()));
    assert_eq!(
        f("Category == \"Eating out\""),
        ("Category".into(), "Eating out".into())
    );
    assert_eq!(f("Amount > 100"), ("Amount".into(), ">100".into()));
    assert_eq!(f("Amount>=3"), ("Amount".into(), ">=3".into()));
    assert_eq!(f("Amount < 5"), ("Amount".into(), "<5".into()));
    assert_eq!(f("Amount <= 5.5"), ("Amount".into(), "<=5.5".into()));
    assert_eq!(f("Kind <> x"), ("Kind".into(), "<>x".into()));
    assert_eq!(f("Kind != x"), ("Kind".into(), "<>x".into()));
    assert_eq!(f("Paid = TRUE"), ("Paid".into(), "TRUE".into()));
    assert_eq!(
        f("Long Column Name = a b"),
        ("Long Column Name".into(), "a b".into())
    );
    assert_eq!(parse("filter:").filter, None);
    assert!(err("filter: Category Food").starts_with("invalid filter \"Category Food\""));
    assert!(err("filter: = Food").starts_with("invalid filter"));
}

#[test]
fn limit() {
    assert_eq!(parse("limit: 5").limit, Some(5));
    assert_eq!(
        err("limit: five"),
        "invalid limit \"five\" (expected a whole number)"
    );
    assert!(err("limit: -1").starts_with("invalid limit"));
}

#[test]
fn colors() {
    assert_eq!(parse("colors: 1, 3,8").colors, [1, 3, 8]);
    assert_eq!(
        err("colors: 1, 9"),
        "invalid color \"9\" (expected palette indices 1–8)"
    );
    assert!(err("colors: red").starts_with("invalid color \"red\""));
}

#[test]
fn inline_values_and_labels() {
    let s = parse("values: 3, 5.5, -2, 1e3\nlabels: A, B, C, D");
    assert_eq!(s.values, [3.0, 5.5, -2.0, 1000.0]);
    assert_eq!(s.labels, ["A", "B", "C", "D"]);
    assert_eq!(err("values: 3, x"), "invalid number \"x\" in values");
}

#[test]
fn unknown_enum_values_are_named() {
    assert_eq!(
        err("type: radar"),
        "unknown chart type \"radar\" (expected bar, hbar, line, area, pie, donut or scatter)"
    );
    assert_eq!(
        err("group: median"),
        "unknown group \"median\" (expected sum, avg, min, max, count or none)"
    );
    assert_eq!(
        err("legend: left"),
        "unknown legend \"left\" (expected auto, top, bottom or none)"
    );
    assert_eq!(err("sort: z"), "unknown sort \"z\" (expected x, y or none)");
}
