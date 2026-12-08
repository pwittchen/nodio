//! End-to-end tests of the render pipeline and table actions with the real sheet engine
//! (SPEC §15: preview-originated patches change only the intended lines).

use nodio_core::markdown::{RenderOptions, render};
use nodio_core::patch::{Patch, apply};
use nodio_core::tables::{CalcFunc, TableAction, table_action};
use nodio_sheet::Locale;

const NOTE: &str = "---\ntitle: Budget\ntags: [money]\n---\n# Budget 2026\n\nIntro with a [link](trips/Lisbon.md) and `=SUM(expenses![Amount])` inline.\n\n- [ ] pay rent\n- [x] buy food\n\n<!-- nodio:table id=expenses format=\"Amount: 0.00 €; Share: 0%\" -->\n| Month | Category | Amount | Share |\n|-------|----------|-------:|------:|\n| Jan | Rent | 1200 | =[@Amount]/SUM([Amount]) |\n| Jan | Food | 430.5 | =[@Amount]/SUM([Amount]) |\n| Feb | Food | 300 | =[@Amount]/SUM([Amount]) |\n\nAfter the table.\n\n```chart\ntype: bar\ndata: expenses\nx: Month\ny: Amount\n```\n\n> [!TIP]\n> A callout.\n\n![pic](.img/a.png)\n";

fn opts(path: &str) -> RenderOptions<'_> {
    RenderOptions {
        note_path: path,
        ..RenderOptions::default()
    }
}

fn unchanged_outside(old: &str, p: &Patch) {
    let new = apply(old, p);
    let a: Vec<&str> = old.split('\n').collect();
    let b: Vec<&str> = new.split('\n').collect();
    assert_eq!(
        a[..p.from_line],
        b[..p.from_line],
        "lines before the patch changed"
    );
    let tail_a = &a[p.to_line..];
    let tail_b = &b[b.len() - tail_a.len()..];
    assert_eq!(tail_a, tail_b, "lines after the patch changed");
}

#[test]
fn renders_the_whole_pipeline() {
    let r = render(NOTE, &opts("notes/Budget.md"));
    assert_eq!(r.title, "Budget");
    assert!(!r.large);
    assert_eq!(r.headings.len(), 1);
    assert_eq!(r.headings[0].line, 4);
    let h = &r.html;
    // Front matter hidden, directive comment gone.
    assert!(!h.contains("tags:"));
    assert!(!h.contains("nodio:table"));
    // Tasks.
    assert!(h.contains("<li class=\"task\" data-line=\"8\" data-end=\"9\"><input type=\"checkbox\" class=\"task-box\" data-line=\"8\">"), "{h}");
    // Editable blocks carry their source line range (SPEC §8.9).
    assert!(h.contains("<h1 data-line=\"4\" data-end=\"5\">"), "{h}");
    assert!(h.contains("<p data-line=\"6\" data-end=\"7\">"), "{h}");
    assert!(
        h.contains("callout-tip\" data-line=\"27\" data-end=\"29\">"),
        "{h}"
    );
    assert!(h.contains("class=\"task done\" data-line=\"9\""));
    // Table with computed, formatted values and the summary-free rows.
    assert!(h.contains("<div class=\"nodio-table\" data-table=\"0\" data-line=\"12\">"));
    assert!(h.contains("1,200.00 €"), "{h}");
    assert!(
        h.contains(">62%<") || h.contains(">63%<"),
        "share formatted as percent: {h}"
    );
    assert!(h.contains("title=\"=[@Amount]/SUM([Amount])\""));
    // Inline formula.
    assert!(h.contains("class=\"inline-formula\""));
    assert!(h.contains("1,930.50 €"), "{h}");
    // Chart SVG substituted after sanitizing.
    assert!(
        h.contains("<div class=\"nodio-chart-block\" data-line=\"20\" data-end=\"26\" data-chart=\"0\"><svg"),
        "{h}"
    );
    assert!(!h.contains("nodio-slot"));
    // Callout, link to a note, image via the custom protocol.
    assert!(h.contains("callout callout-tip"));
    assert!(h.contains("data-note=\"notes/trips/Lisbon.md\""));
    assert!(h.contains("src=\"nodio-img://localhost/notes/.img/a.png\""));
    assert_eq!(r.tables.len(), 1);
    assert_eq!(r.tables[0].id, "expenses");
    assert_eq!(r.tables[0].directive_line, Some(11));
    assert_eq!(r.tables[0].kinds, vec!["text", "text", "number", "number"]);
}

#[test]
fn invalid_chart_shows_error_box() {
    let r = render(
        "| a | b |\n|---|---|\n| x | 1 |\n\n```chart\nx: nope\n```\n",
        &opts("a.md"),
    );
    assert!(r.html.contains("nodio-chart-error"), "{}", r.html);
}

#[test]
fn scripts_never_survive() {
    let r = render(
        "<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n| a |\n|---|\n| <b onclick=x>t</b> |\n",
        &opts("a.md"),
    );
    assert!(!r.html.contains("<script"));
    assert!(!r.html.contains("onerror"));
    assert!(!r.html.contains("onclick"));
}

#[test]
fn large_notes_render_plain() {
    let big = "x".repeat(nodio_core::markdown::LARGE_NOTE + 1);
    let r = render(&big, &opts("a.md"));
    assert!(r.large);
    assert!(r.html.starts_with("<pre"));
}

#[test]
fn summary_row_toggle_and_calculate() {
    let l = Locale::default();
    let p = table_action(NOTE, 0, &TableAction::ToggleSummary, &l).unwrap();
    unchanged_outside(NOTE, &p);
    let with_total = apply(NOTE, &p);
    assert!(with_total.contains("| Total | "), "{with_total}");
    assert!(with_total.contains("=SUM([Amount])"));
    // Share is a number column too.
    assert!(with_total.contains("=SUM([Share])"));
    let r = render(&with_total, &opts("a.md"));
    assert!(r.tables[0].has_summary);
    assert!(r.html.contains("<tr class=\"summary\""));
    assert!(r.html.contains("1,930.50 €"));

    // Calculate Average on Amount replaces that cell of the summary row.
    let p = table_action(
        &with_total,
        0,
        &TableAction::Calculate {
            column: 2,
            func: CalcFunc::Avg,
        },
        &l,
    )
    .unwrap();
    unchanged_outside(&with_total, &p);
    let avg = apply(&with_total, &p);
    assert!(avg.contains("=AVG([Amount])"));

    // Toggling again removes the summary row.
    let p = table_action(&avg, 0, &TableAction::ToggleSummary, &l).unwrap();
    let back = apply(&avg, &p);
    assert!(!back.contains("Total"));
}

#[test]
fn calculate_creates_summary_row() {
    let t = "| Item | Price | Qty | Sum |\n|---|---|---|---|\n| a | 2 | 3 | =[@Price]*[@Qty] |\n| b | 5 | 1 | =[@Price]*[@Qty] |\n";
    let l = Locale::default();
    let p = table_action(
        t,
        0,
        &TableAction::Calculate {
            column: 3,
            func: CalcFunc::Max,
        },
        &l,
    )
    .unwrap();
    let out = apply(t, &p);
    assert!(out.contains("| Total |"));
    assert!(out.contains("=MAX([Sum])"));
    let r = render(&out, &opts("a.md"));
    assert!(r.html.contains("<tr class=\"summary\""), "{}", r.html);
    // Row formulas computed: 6 and 5, max 6.
    assert!(r.html.contains(">6<"));
}

#[test]
fn format_writes_directive() {
    let t = "text\n\n| A | B |\n|---|---|\n| 1 | 0.5 |\n";
    let l = Locale::default();
    let p = table_action(
        t,
        0,
        &TableAction::Format {
            column: 1,
            pattern: Some("0%".into()),
        },
        &l,
    )
    .unwrap();
    unchanged_outside(t, &p);
    let out = apply(t, &p);
    assert!(
        out.contains("<!-- nodio:table format=\"B: 0%\" -->\n| A "),
        "{out}"
    );
    let r = render(&out, &opts("a.md"));
    assert!(r.html.contains(">50%<"), "{}", r.html);
    // Back to automatic removes the directive again.
    let p = table_action(
        &out,
        0,
        &TableAction::Format {
            column: 1,
            pattern: None,
        },
        &l,
    )
    .unwrap();
    let back = apply(&out, &p);
    assert!(!back.contains("nodio:table"));
}

#[test]
fn insert_chart_names_the_table() {
    let t = "| Month | Amount |\n|---|---|\n| Jan | 3 |\n| Feb | 4 |\n\nend\n";
    let p = table_action(t, 0, &TableAction::InsertChart, &Locale::default()).unwrap();
    let out = apply(t, &p);
    assert!(out.starts_with("<!-- nodio:table id=table1 -->\n"), "{out}");
    assert!(
        out.contains("```chart\ntype: bar\ndata: table1\nx: Month\ny: Amount\n```\n\nend"),
        "{out}"
    );
    let r = render(&out, &opts("a.md"));
    assert!(r.html.contains("<svg"));
}

#[test]
fn sort_rewrites_rows_but_keeps_summary() {
    let t = "| N | V |\n|---|---|\n| b | 10 |\n| a | 2 |\n| c | 5 |\n| Total | =SUM(V) |\n";
    let p = table_action(
        t,
        0,
        &TableAction::Sort {
            column: 1,
            desc: false,
        },
        &Locale::default(),
    )
    .unwrap();
    let out = apply(t, &p);
    let rows: Vec<&str> = out
        .lines()
        .skip(2)
        .map(|l| l.split('|').nth(1).unwrap().trim())
        .collect();
    assert_eq!(rows, vec!["a", "c", "b", "Total"]);
}

#[test]
fn checkbox_cells_and_progress() {
    let t =
        "| Task | Done |\n|---|---|\n| a | [x] |\n| b | [ ] |\n| Progress | =PROGRESS([Done]) |\n";
    let r = render(t, &opts("a.md"));
    assert!(
        r.html
            .contains("class=\"cell-box\" data-table=\"0\" data-row=\"0\" data-col=\"1\" checked"),
        "{}",
        r.html
    );
    assert!(r.html.contains(">50%<"), "{}", r.html);
    let p = table_action(
        t,
        0,
        &TableAction::ToggleCell { row: 1, column: 1 },
        &Locale::default(),
    )
    .unwrap();
    assert_eq!(p.from_line, 3);
    assert_eq!(apply(t, &p).lines().nth(3), Some("| b | [x] |"));
}

#[test]
fn sparkline_in_cell() {
    let t =
        "| Jan | Feb | Mar | Trend |\n|---|---|---|---|\n| 1 | 3 | 2 | =SPARK([@Jan]:[@Mar]) |\n";
    let r = render(t, &opts("a.md"));
    assert!(r.html.contains("<svg class=\"nodio-spark\""), "{}", r.html);
}

#[test]
fn formula_errors_render_as_badges() {
    let t = "| A |\n|---|\n| =NOPE(1) |\n| =[Missing] |\n";
    let r = render(t, &opts("a.md"));
    assert!(r.html.contains("<span class=\"sheet-error\""));
    assert!(r.html.contains("#NAME?"));
    assert!(r.html.contains("#REF!"));
}
