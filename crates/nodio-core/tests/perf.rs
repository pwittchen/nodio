//! Loose performance guard for SPEC §14 (preview render of a typical note < 16ms in release).
//! Run with `cargo test --release -p nodio-core --test perf -- --nocapture`.

use std::fmt::Write as _;
use std::time::Instant;

use nodio_core::markdown::{RenderOptions, render};

fn typical_note() -> String {
    let mut s = String::from("# Project notes\n\n");
    for i in 0..60 {
        let _ = write!(
            s,
            "## Section {i}\n\nSome **prose** with a [link](other.md) and `code`, plus more words to read through.\n\n- [ ] task {i}\n- [x] done {i}\n\n"
        );
    }
    s.push_str("<!-- nodio:table id=t format=\"Amount: 0.00\" -->\n| Item | Price | Qty | Amount |\n|---|---|---|---|\n");
    for i in 0..100 {
        let _ = writeln!(s, "| item {i} | {} | {} | =[@Price]*[@Qty] |", i + 1, i % 7);
    }
    s.push_str("| Total | | | =SUM([Amount]) |\n\n```chart\ntype: line\ndata: t\nx: Item\ny: Amount\n```\n");
    s
}

#[test]
fn render_typical_note_fast() {
    let text = typical_note();
    assert!(text.len() < 50_000);
    let opts = RenderOptions::default();
    let _ = render(&text, &opts); // warm up
    let n = 20;
    let start = Instant::now();
    for _ in 0..n {
        let _ = render(&text, &opts);
    }
    let per = start.elapsed() / n;
    println!("render of {} bytes: {per:?}", text.len());
    // Generous bound so debug builds and slow CI machines don't flake.
    assert!(
        per.as_millis() < if cfg!(debug_assertions) { 400 } else { 16 },
        "{per:?}"
    );
}
