use super::*;

const BUDGET: &str = "# Budget\n\n<!-- nodio:table id=expenses -->\n| Month | Amount |\n|-------|-------:|\n| Jan   | 1200   |\n| Feb   | 430.5  |\n| Total | =SUM([Amount]) |\n\nSpent `=SUM(expenses![Amount])`.\n\n- [ ] pay rent\n- [x] buy food\n";

fn workspace_dir() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("work")).unwrap();
    std::fs::write(d.path().join("Budget.md"), BUDGET).unwrap();
    std::fs::write(
        d.path().join("work/Ideas.md"),
        "# Ideas\n\nA #project about tables.\n",
    )
    .unwrap();
    d
}

/// Runs `nodio <args> -w <dir>`: (exit code, stdout, stderr).
fn nodio(dir: &Path, args: &[&str], stdin: Option<&str>) -> (i32, String, String) {
    let mut all: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    all.push("-w".into());
    all.push(dir.display().to_string());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&all, stdin.map(str::to_string), &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn parses_options_and_positionals() {
    let a = Args::parse(&[
        "list".into(),
        "--folder".into(),
        "work".into(),
        "--json".into(),
        "--tag=project".into(),
        "-w".into(),
        "/x".into(),
        "--".into(),
        "--literal".into(),
    ])
    .unwrap();
    assert_eq!(a.pos, ["list", "--literal"]);
    assert_eq!(a.value("--folder"), Some("work"));
    assert_eq!(a.value("--tag"), Some("project"));
    assert_eq!(a.value("--workspace"), Some("/x"));
    assert!(a.has("--json"));
    assert!(Args::parse(&["--bogus".into()]).is_err());
    assert!(Args::parse(&["--folder".into()]).is_err());
}

#[test]
fn macos_launch_arguments_mean_the_app() {
    assert!(!wanted(&["-psn_0_12345".into()]));
    assert!(!wanted(&[
        "-NSDocumentRevisionsDebugMode".into(),
        "YES".into()
    ]));
    assert!(wanted(&["list".into()]));
    assert!(wanted(&["-w".into(), "/x".into(), "list".into()]));
}

#[test]
fn help_version_and_unknown_commands() {
    let d = workspace_dir();
    let (code, out, _) = nodio(d.path(), &["help"], None);
    assert_eq!(code, 0);
    assert!(out.contains("Usage: nodio"));
    let (code, out, _) = nodio(d.path(), &["--version"], None);
    assert_eq!(code, 0);
    assert!(out.starts_with("nodio "));
    let (code, _, err) = nodio(d.path(), &["frobnicate"], None);
    assert_eq!(code, 2);
    assert!(err.contains("unknown command: frobnicate"));
}

#[test]
fn lists_reads_and_searches_notes() {
    let d = workspace_dir();
    let (code, out, _) = nodio(d.path(), &["list"], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Budget.md"));
    assert!(out.contains("work/Ideas.md  Ideas  #project"), "{out}");

    let (_, out, _) = nodio(d.path(), &["list", "--folder", "work", "--json"], None);
    let v: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 1);

    // By path without .md, by title, and as a file path.
    for arg in [
        "work/Ideas",
        "ideas",
        &d.path().join("work/Ideas.md").display().to_string(),
    ] {
        let (code, out, err) = nodio(d.path(), &["read", arg], None);
        assert_eq!(code, 0, "{arg}: {err}");
        assert!(out.starts_with("# Ideas"));
    }
    let (_, out, _) = nodio(d.path(), &["read", "Budget", "--rendered"], None);
    assert!(out.contains("1630.5"), "{out}");

    let (code, out, _) = nodio(d.path(), &["search", "tables"], None);
    assert_eq!(code, 0);
    assert!(out.contains("work/Ideas.md  Ideas"));
    assert!(out.contains("  3: A #project about tables."), "{out}");

    let (code, _, err) = nodio(d.path(), &["read", "Nope"], None);
    assert_eq!(code, 1);
    assert!(err.contains("no such note: Nope"));
}

#[test]
fn tasks_and_toggle() {
    let d = workspace_dir();
    let (_, out, _) = nodio(d.path(), &["tasks"], None);
    assert_eq!(out.trim(), "[ ] Budget.md:12  pay rent");
    let (code, out, err) = nodio(d.path(), &["toggle", "Budget", "12"], None);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.trim(), "[x] Budget.md:12  pay rent");
    assert!(
        std::fs::read_to_string(d.path().join("Budget.md"))
            .unwrap()
            .contains("- [x] pay rent")
    );
    let (_, out, _) = nodio(d.path(), &["tasks", "--done"], None);
    assert_eq!(out.lines().count(), 2);
    let (code, _, err) = nodio(d.path(), &["toggle", "Budget", "1"], None);
    assert_eq!(code, 1);
    assert!(err.contains("Budget.md:1 is not a task"));
}

#[test]
fn creates_appends_writes_and_moves_notes() {
    let d = workspace_dir();
    let (code, out, err) = nodio(
        d.path(),
        &["new", "Shopping", "list", "--folder", "work"],
        Some("- [ ] milk\n"),
    );
    assert_eq!(code, 0, "{err}");
    let rel = out.lines().next().unwrap().to_string();
    assert!(rel.starts_with("work/"), "{rel}");
    assert!(
        std::fs::read_to_string(d.path().join(&rel))
            .unwrap()
            .contains("- [ ] milk")
    );

    let (code, _, _) = nodio(d.path(), &["append", &rel, "-", "[ ]", "eggs"], None);
    assert_eq!(code, 0);
    assert!(
        std::fs::read_to_string(d.path().join(&rel))
            .unwrap()
            .contains("- [ ] eggs")
    );

    let (code, _, err) = nodio(d.path(), &["write", &rel], None);
    assert_eq!(code, 2, "stdin required");
    assert!(err.contains("stdin"));
    let (code, _, _) = nodio(
        d.path(),
        &["write", &rel],
        Some("# Shopping list\n\nbread\n"),
    );
    assert_eq!(code, 0);
    assert_eq!(
        std::fs::read_to_string(d.path().join(&rel)).unwrap(),
        "# Shopping list\n\nbread\n"
    );

    std::fs::create_dir(d.path().join("archive")).unwrap();
    let (code, out, err) = nodio(d.path(), &["move", &rel, "archive"], None);
    assert_eq!(code, 0, "{err}");
    assert!(out.trim().starts_with("archive/"));
    assert!(d.path().join(out.trim()).is_file());
}

#[test]
fn tables_formulas_and_checks() {
    let d = workspace_dir();
    let (code, out, _) = nodio(d.path(), &["table", "Budget"], None);
    assert_eq!(code, 0);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "Month  Amount");
    assert!(lines.contains(&"Total  1630.5"), "{out}");
    let (_, out, _) = nodio(d.path(), &["table", "Budget", "expenses", "--csv"], None);
    assert_eq!(out, "Month,Amount\nJan,1200\nFeb,430.5\nTotal,1630.5\n");

    let (code, out, _) = nodio(
        d.path(),
        &["eval", "Budget", "SUM(expenses![Amount])", "*", "2"],
        None,
    );
    assert_eq!(code, 0);
    assert_eq!(out.trim(), "3261");
    let (code, _, err) = nodio(d.path(), &["eval", "Budget", "=SUM(nope![Amount])"], None);
    assert_eq!(code, 1);
    assert!(err.contains("#REF!"), "{err}");

    let (code, out, _) = nodio(d.path(), &["check", "Budget"], None);
    assert_eq!(code, 0, "{out}");
    let (code, out, _) = nodio(
        d.path(),
        &["check", "-"],
        Some("| A |\n|---|\n| =SUM(B) |\n"),
    );
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("#REF!"), "{out}");
}

#[test]
fn info_and_guide() {
    let d = workspace_dir();
    let (code, out, _) = nodio(d.path(), &["info"], None);
    assert_eq!(code, 0);
    assert!(out.contains("2 notes"), "{out}");
    let (code, out, _) = nodio(d.path(), &["guide"], None);
    assert_eq!(code, 0);
    assert!(out.contains("SUMIF"));
}
