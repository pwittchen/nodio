//! `nodio` on the command line (SPEC §4.7): the app binary doubles as a CLI.
//!
//! Note commands work on the workspace files directly, through the same code as the MCP tools
//! (`mcp::tools`), so they work whether the app runs or not; the app's file watcher picks up
//! the changes. `nodio open` drives the app itself through its control socket
//! ([`crate::control`]), launching it first when it isn't running.

use std::collections::HashMap;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value as Json, json};

use crate::config;
use crate::control;
use crate::mcp::tools::{self, Access, Ctx, Output};
use crate::workspace::Workspace;

const USAGE: &str = "\
nodio — Markdown notes with computed tables and charts

Usage: nodio <command> [arguments] [options]

App
  open [note | folder]        Open nodio (at a note, or a folder as the workspace)

Notes
  list                        List notes            [--folder F] [--tag T]
  read <note>                 Print a note          [--rendered: formulas as values]
  search <query>              Full-text search      [--limit N]
  tasks                       Open tasks            [--done | --all] [--folder F]
  toggle <note> <line>        Check / uncheck the task on a line
  new <title>                 Create a note         [--folder F] [--open]; content from stdin
  append <note> [text]        Append text (or stdin) to a note
  write <note>                Replace a note with stdin
  move <note> <folder>        Move a note (with its images) to a folder

Tables & formulas
  check <note | ->            Report formula and chart problems (exit 1 when there are any)
  table <note> [table]        Print a table's computed values   [--csv]
  eval <note> <formula>       Evaluate a formula against the note's tables
  guide                       Syntax guide for tables, formulas and charts

Other
  info                        Workspace summary
  mcp                         stdio bridge to the app's MCP server (for MCP clients)
  help, version

Options
  -w, --workspace <folder>    Use this folder instead of the app's workspace
      --json                  Machine-readable output

A <note> is a path in the workspace (`work/Ideas.md`, `.md` optional), a file path, or a
note title. Lines are numbered from 1.
";

/// Options that take a value.
const VALUE_FLAGS: &[&str] = &["--workspace", "-w", "--folder", "--tag", "--limit"];
/// Options without a value.
const BOOL_FLAGS: &[&str] = &[
    "--json",
    "--rendered",
    "--csv",
    "--done",
    "--all",
    "--open",
    "--help",
    "-h",
];

pub const COMMANDS: &[&str] = &[
    "open", "list", "ls", "read", "cat", "search", "tasks", "toggle", "new", "append", "write",
    "move", "check", "table", "eval", "guide", "info", "mcp", "help", "version",
];

/// Whether this process is the CLI (else the app). Arguments that macOS passes to apps
/// (`-psn_…`, `-NS…`, `-Apple…`) mean the app; any other argument means the CLI. Without
/// arguments it is the CLI when started through a link or `$PATH` (`nodio` in a terminal),
/// the app when started by its own path (Finder, `open`, `tauri dev`).
pub fn wanted(args: &[String]) -> bool {
    match args.first() {
        Some(a) => !(a.starts_with("-psn") || a.starts_with("-NS") || a.starts_with("-Apple")),
        None => invoked_via_link(),
    }
}

fn invoked_via_link() -> bool {
    let Some(argv0) = std::env::args_os().next() else {
        return false;
    };
    let p = PathBuf::from(&argv0);
    !argv0.to_string_lossy().contains('/')
        || std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink())
}

/// Runs the CLI with the process's arguments, stdin and stdout; returns the exit code.
pub fn main(args: Vec<String>) -> i32 {
    if args.first().map(String::as_str) == Some("mcp") {
        return crate::mcp::run_stdio_bridge();
    }
    let stdin = if std::io::stdin().is_terminal() {
        None
    } else {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).ok().map(|_| s)
    };
    let mut out = std::io::stdout().lock();
    let mut err = std::io::stderr().lock();
    run(&args, stdin, &mut out, &mut err)
}

// ───────────────────────────── arguments ─────────────────────────────

#[derive(Debug, Default)]
pub struct Args {
    pub pos: Vec<String>,
    flags: HashMap<String, String>,
}

impl Args {
    pub fn parse(args: &[String]) -> Result<Args, String> {
        let mut a = Args::default();
        let mut it = args.iter();
        let mut only_pos = false;
        while let Some(arg) = it.next() {
            if only_pos || !arg.starts_with('-') || arg == "-" {
                a.pos.push(arg.clone());
                continue;
            }
            if arg == "--" {
                only_pos = true;
                continue;
            }
            let (name, inline) = match arg.split_once('=') {
                Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
                _ => (arg.as_str(), None),
            };
            let name = if name == "-w" { "--workspace" } else { name };
            let name = if name == "-h" { "--help" } else { name };
            if VALUE_FLAGS.contains(&name) {
                let v = match inline {
                    Some(v) => v,
                    None => it.next().ok_or(format!("{name} needs a value"))?.clone(),
                };
                a.flags.insert(name.to_string(), v);
            } else if BOOL_FLAGS.contains(&name) {
                a.flags.insert(name.to_string(), String::new());
            } else {
                return Err(format!("unknown option: {arg}"));
            }
        }
        Ok(a)
    }

    pub fn has(&self, flag: &str) -> bool {
        self.flags.contains_key(flag)
    }

    pub fn value(&self, flag: &str) -> Option<&str> {
        self.flags.get(flag).map(String::as_str)
    }

    fn arg(&self, i: usize, what: &str) -> Result<&str, String> {
        self.pos
            .get(i)
            .map(String::as_str)
            .ok_or_else(|| format!("missing {what}"))
    }
}

// ───────────────────────────── running ─────────────────────────────

/// A failure: the message and the exit code (2 for usage errors).
struct Fail(String, i32);

impl From<String> for Fail {
    fn from(s: String) -> Self {
        Fail(s, 1)
    }
}

fn usage(msg: impl Into<String>) -> Fail {
    Fail(format!("{}\nRun `nodio help` for usage.", msg.into()), 2)
}

/// The CLI with explicit input / output (tests drive it this way).
pub fn run(
    args: &[String],
    stdin: Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    match run_inner(args, stdin, out) {
        Ok(code) => code,
        Err(Fail(msg, code)) => {
            let _ = writeln!(err, "nodio: {msg}");
            code
        }
    }
}

fn run_inner(args: &[String], stdin: Option<String>, out: &mut dyn Write) -> Result<i32, Fail> {
    if matches!(args.first().map(String::as_str), Some("--version" | "-V")) {
        print(out, &format!("nodio {}", env!("CARGO_PKG_VERSION")));
        return Ok(0);
    }
    let a = Args::parse(args).map_err(usage)?;
    let Some(cmd) = a.pos.first().cloned() else {
        print(out, USAGE.trim_end());
        return Ok(0);
    };
    let rest = Args {
        pos: a.pos[1..].to_vec(),
        flags: a.flags,
    };
    if rest.has("--help") || cmd == "help" {
        print(out, USAGE.trim_end());
        return Ok(0);
    }
    match cmd.as_str() {
        "version" => {
            print(out, &format!("nodio {}", env!("CARGO_PKG_VERSION")));
            Ok(0)
        }
        "guide" => {
            print(out, tools::syntax_guide().trim_end());
            Ok(0)
        }
        "open" => open(&rest, out),
        c if COMMANDS.contains(&c) => {
            let ws = workspace(&rest)?;
            let (cfg, _) = config::load_from(&config::config_path());
            let locale = cfg.sheets.locale();
            let ctx = Ctx {
                ws: &ws,
                locale: &locale,
                access: Access::ReadWrite,
            };
            note_command(c, &rest, stdin, &ctx, out)
        }
        other => Err(usage(format!("unknown command: {other}"))),
    }
}

/// The workspace: `--workspace`, else the one the app has open (config.toml).
fn workspace(a: &Args) -> Result<Arc<Workspace>, Fail> {
    let path = match a.value("--workspace") {
        Some(p) => config::expand_tilde(p),
        None => {
            let (cfg, _) = config::load_from(&config::config_path());
            if cfg.workspace.path.is_empty() {
                return Err(Fail(
                    "no workspace: open one in nodio first, or pass --workspace <folder>".into(),
                    1,
                ));
            }
            config::expand_tilde(&cfg.workspace.path)
        }
    };
    Ok(Workspace::open(&path)?)
}

fn call(ctx: &Ctx, tool: &str, args: Json) -> Result<Output, Fail> {
    tools::call(ctx, tool, args)
        .map(|(o, _)| o)
        .map_err(Fail::from)
}

fn print(out: &mut dyn Write, s: &str) {
    let _ = writeln!(out, "{s}");
}

fn print_output(out: &mut dyn Write, o: &Output) {
    match o {
        Output::Text(t) => print(out, t.trim_end()),
        Output::Json(v) => print(out, &serde_json::to_string_pretty(v).unwrap_or_default()),
    }
}

fn json_of(o: Output) -> Json {
    match o {
        Output::Json(v) => v,
        Output::Text(t) => Json::String(t),
    }
}

fn text_input(stdin: Option<String>, what: &str) -> Result<String, Fail> {
    stdin.ok_or_else(|| usage(format!("{what}: pipe the text on stdin")))
}

fn note_command(
    cmd: &str,
    a: &Args,
    stdin: Option<String>,
    ctx: &Ctx,
    out: &mut dyn Write,
) -> Result<i32, Fail> {
    let ws = ctx.ws;
    let as_json = a.has("--json");
    match cmd {
        "info" => {
            let o = call(ctx, "workspace_info", Json::Null)?;
            if as_json {
                print_output(out, &o);
            } else {
                let v = json_of(o);
                let s = |k: &str| {
                    v[k].as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| v[k].to_string())
                };
                print(out, &format!("{}  {}", s("name"), s("root")));
                print(
                    out,
                    &format!(
                        "{} notes · {} folders · {} tables",
                        v["notes"], v["folders"], v["tables"]
                    ),
                );
                if let Some(b) = v["git_branch"].as_str() {
                    print(out, &format!("git: {b}"));
                }
            }
            Ok(0)
        }
        "list" | "ls" => {
            let o = call(
                ctx,
                "list_notes",
                json!({ "folder": a.value("--folder"), "tag": a.value("--tag") }),
            )?;
            if as_json {
                print_output(out, &o);
                return Ok(0);
            }
            let v = json_of(o);
            let mut notes: Vec<&Json> =
                v.as_array().map(|x| x.iter().collect()).unwrap_or_default();
            notes.sort_by(|x, y| x["path"].as_str().cmp(&y["path"].as_str()));
            let width = notes
                .iter()
                .filter_map(|n| n["path"].as_str())
                .map(str::len)
                .max()
                .unwrap_or(0);
            for n in notes {
                let tags: Vec<String> = n["tags"]
                    .as_array()
                    .map(|t| {
                        t.iter()
                            .filter_map(Json::as_str)
                            .map(|t| format!("#{t}"))
                            .collect()
                    })
                    .unwrap_or_default();
                let tags = if tags.is_empty() {
                    String::new()
                } else {
                    format!("  {}", tags.join(" "))
                };
                print(
                    out,
                    &format!(
                        "{:<width$}  {}{tags}",
                        n["path"].as_str().unwrap_or(""),
                        n["title"].as_str().unwrap_or("")
                    ),
                );
            }
            Ok(0)
        }
        "read" | "cat" => {
            let rel = resolve_note(ws, a.arg(0, "note")?)?;
            let tool = if a.has("--rendered") {
                "read_note_rendered"
            } else {
                "read_note"
            };
            let o = call(ctx, tool, json!({ "path": rel }))?;
            match o {
                Output::Text(t) if !as_json => {
                    let _ = write!(out, "{t}");
                    if !t.ends_with('\n') {
                        print(out, "");
                    }
                }
                o => print(
                    out,
                    &serde_json::to_string_pretty(&json!({ "path": rel, "content": json_of(o) }))
                        .unwrap_or_default(),
                ),
            }
            Ok(0)
        }
        "search" => {
            if a.pos.is_empty() {
                return Err(usage("missing search query"));
            }
            let limit = match a.value("--limit") {
                Some(l) => Some(
                    l.parse::<usize>()
                        .map_err(|_| usage(format!("invalid --limit: {l}")))?,
                ),
                None => None,
            };
            let o = call(
                ctx,
                "search",
                json!({ "query": a.pos.join(" "), "limit": limit }),
            )?;
            if as_json {
                print_output(out, &o);
                return Ok(0);
            }
            for r in json_of(o).as_array().into_iter().flatten() {
                print(
                    out,
                    &format!(
                        "{}  {}",
                        r["path"].as_str().unwrap_or(""),
                        r["title"].as_str().unwrap_or("")
                    ),
                );
                for h in r["matches"].as_array().into_iter().flatten() {
                    let line = h["line"].as_u64().unwrap_or(0) + 1;
                    print(
                        out,
                        &format!("  {line}: {}", h["text"].as_str().unwrap_or("").trim()),
                    );
                }
            }
            Ok(0)
        }
        "tasks" => {
            let status = if a.has("--all") {
                "all"
            } else if a.has("--done") {
                "done"
            } else {
                "open"
            };
            let o = call(
                ctx,
                "list_tasks",
                json!({ "status": status, "folder": a.value("--folder") }),
            )?;
            if as_json {
                print_output(out, &o);
                return Ok(0);
            }
            for t in json_of(o).as_array().into_iter().flatten() {
                let mark = if t["done"].as_bool() == Some(true) {
                    "[x]"
                } else {
                    "[ ]"
                };
                let line = t["line"].as_u64().unwrap_or(0) + 1;
                print(
                    out,
                    &format!(
                        "{mark} {}:{line}  {}",
                        t["path"].as_str().unwrap_or(""),
                        t["text"].as_str().unwrap_or("")
                    ),
                );
            }
            Ok(0)
        }
        "toggle" => {
            let rel = resolve_note(ws, a.arg(0, "note")?)?;
            let line_arg = a.arg(1, "line number")?;
            let line: usize = line_arg
                .parse()
                .ok()
                .filter(|l| *l >= 1)
                .ok_or_else(|| usage(format!("invalid line number: {line_arg}")))?;
            let text = ws.read_note(&rel)?;
            let task = nodio_core::tasks::extract(&text)
                .into_iter()
                .find(|t| t.line == line - 1)
                .ok_or_else(|| Fail(format!("{rel}:{line} is not a task"), 1))?;
            call(
                ctx,
                "toggle_task",
                json!({ "path": rel, "line": task.line, "expected_text": task.text }),
            )?;
            let mark = if task.checked { "[ ]" } else { "[x]" };
            if as_json {
                print(
                    out,
                    &json!({ "path": rel, "line": line, "done": !task.checked }).to_string(),
                );
            } else {
                print(out, &format!("{mark} {rel}:{line}  {}", task.text));
            }
            Ok(0)
        }
        "new" => {
            let title = a.pos.join(" ");
            if title.trim().is_empty() {
                return Err(usage("missing title"));
            }
            let o = call(
                ctx,
                "create_note",
                json!({ "folder": a.value("--folder").unwrap_or(""), "title": title, "content": stdin }),
            )?;
            let v = json_of(o);
            let rel = v["path"].as_str().unwrap_or("").to_string();
            if as_json {
                print(out, &serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print(out, &rel);
                report_check(out, &v);
            }
            if a.has("--open") {
                control::open_in_app(Some(&ws.root), Some(&rel)).map_err(Fail::from)?;
            }
            Ok(0)
        }
        "append" => {
            let rel = resolve_note(ws, a.arg(0, "note")?)?;
            let text = if a.pos.len() > 1 {
                a.pos[1..].join(" ")
            } else {
                text_input(stdin, "append")?
            };
            let o = call(
                ctx,
                "append_to_note",
                json!({ "path": rel, "content": text }),
            )?;
            print_output(out, &o);
            Ok(0)
        }
        "write" => {
            let rel = resolve_note(ws, a.arg(0, "note")?)?;
            let text = text_input(stdin, "write")?;
            let o = call(ctx, "update_note", json!({ "path": rel, "content": text }))?;
            print_output(out, &o);
            Ok(0)
        }
        "move" => {
            let rel = resolve_note(ws, a.arg(0, "note")?)?;
            let folder = a.arg(1, "folder")?;
            let o = call(
                ctx,
                "move_note",
                json!({ "path": rel, "dest_folder": folder }),
            )?;
            if as_json {
                print_output(out, &o);
            } else {
                print(out, json_of(o)["path"].as_str().unwrap_or(""));
            }
            Ok(0)
        }
        "check" => {
            let target = a.arg(0, "note (or - for stdin)")?;
            let args = if target == "-" {
                json!({ "content": text_input(stdin, "check -")? })
            } else {
                json!({ "path": resolve_note(ws, target)? })
            };
            let v = json_of(call(ctx, "check_note", args)?);
            let ok = v["ok"].as_bool().unwrap_or(true);
            if as_json {
                print(out, &serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print(out, v["summary"].as_str().unwrap_or(""));
                for p in v["problems"].as_array().into_iter().flatten() {
                    print(out, &problem_line(p));
                }
            }
            Ok(if ok { 0 } else { 1 })
        }
        "table" => {
            let rel = resolve_note(ws, a.arg(0, "note")?)?;
            let v = json_of(call(
                ctx,
                "get_table",
                json!({ "path": rel, "table": a.pos.get(1) }),
            )?);
            if as_json {
                print(out, &serde_json::to_string_pretty(&v).unwrap_or_default());
            } else if a.has("--csv") {
                print(out, table_csv(&v).trim_end());
            } else {
                print(out, table_text(&v).trim_end());
            }
            Ok(0)
        }
        "eval" => {
            let rel = resolve_note(ws, a.arg(0, "note")?)?;
            let formula = a.pos[1..].join(" ");
            if formula.trim().is_empty() {
                return Err(usage("missing formula"));
            }
            let formula = if formula.trim_start().starts_with('=') {
                formula
            } else {
                format!("={formula}")
            };
            let v = json_of(call(
                ctx,
                "eval_formula",
                json!({ "path": rel, "formula": formula }),
            )?);
            if as_json {
                print(out, &serde_json::to_string_pretty(&v).unwrap_or_default());
            } else if let Some(e) = v["error"].as_str() {
                return Err(Fail(
                    format!("{e} {}", v["message"].as_str().unwrap_or("")),
                    1,
                ));
            } else {
                print(out, v["display"].as_str().unwrap_or(""));
            }
            Ok(if v.get("error").is_some() { 1 } else { 0 })
        }
        other => Err(usage(format!("unknown command: {other}"))),
    }
}

/// `nodio open [note | folder]`.
fn open(a: &Args, out: &mut dyn Write) -> Result<i32, Fail> {
    let target = a.pos.first().map(String::as_str);
    let (root, note) = match target {
        None => (None, None),
        Some(t) => {
            let p = Path::new(t);
            if p.is_dir() {
                (Some(p.canonicalize().map_err(|e| e.to_string())?), None)
            } else {
                let ws = workspace(a)?;
                let rel = resolve_note(&ws, t)?;
                (Some(ws.root.clone()), Some(rel))
            }
        }
    };
    control::open_in_app(root.as_deref(), note.as_deref()).map_err(Fail::from)?;
    if a.has("--json") {
        print(
            out,
            &json!({ "opened": note.or_else(|| root.map(|r| r.display().to_string())) })
                .to_string(),
        );
    }
    Ok(0)
}

fn report_check(out: &mut dyn Write, v: &Json) {
    if let Some(c) = v.get("check") {
        print(out, c["summary"].as_str().unwrap_or(""));
        for p in c["problems"].as_array().into_iter().flatten() {
            print(out, &problem_line(p));
        }
    }
}

fn problem_line(p: &Json) -> String {
    let line = p["line"].as_u64().unwrap_or(0) + 1;
    let loc = p["location"].as_str().unwrap_or("");
    let loc = if loc.is_empty() {
        String::new()
    } else {
        format!(" {loc}")
    };
    format!("  line {line}{loc} — {}", p["error"].as_str().unwrap_or(""))
}

/// A note argument as a workspace-relative path: a file path (absolute or from the current
/// folder) inside the workspace, a workspace path (`.md` optional), or a note title.
pub fn resolve_note(ws: &Workspace, arg: &str) -> Result<String, String> {
    let fs_path = Path::new(arg);
    if fs_path.is_file()
        && let Ok(full) = fs_path.canonicalize()
    {
        return full
            .strip_prefix(&ws.root)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .map_err(|_| format!("{arg} is not in the workspace ({})", ws.root.display()));
    }
    let rel = arg.trim().trim_start_matches("./").trim_matches('/');
    for candidate in [rel.to_string(), format!("{rel}.md")] {
        if ws.note(&candidate).is_some() {
            return Ok(candidate);
        }
    }
    let idx = ws.index.read().map_err(|e| e.to_string())?;
    let mut by_title: Vec<&str> = idx
        .notes
        .values()
        .filter(|n| n.title.trim().eq_ignore_ascii_case(arg.trim()))
        .map(|n| n.path.as_str())
        .collect();
    by_title.sort_unstable();
    match by_title.as_slice() {
        [one] => Ok((*one).to_string()),
        [] => Err(format!("no such note: {arg}")),
        many => Err(format!(
            "\"{arg}\" matches several notes: {}",
            many.join(", ")
        )),
    }
}

fn table_rows(v: &Json) -> (Vec<String>, Vec<Vec<String>>) {
    let strs = |x: &Json| -> Vec<String> {
        x.as_array()
            .map(|r| {
                r.iter()
                    .map(|c| c.as_str().map_or_else(|| c.to_string(), str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let headers = strs(&v["headers"]);
    let rows = v["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(v["summary_rows"].as_array().into_iter().flatten())
        .map(strs)
        .collect();
    (headers, rows)
}

/// A table's displayed values, aligned in columns (summary rows under a rule).
fn table_text(v: &Json) -> String {
    let (headers, rows) = table_rows(v);
    let data = v["rows"].as_array().map_or(0, Vec::len);
    let cols = headers.len();
    let width = |s: &str| s.chars().count();
    let mut w: Vec<usize> = headers.iter().map(|h| width(h)).collect();
    for r in &rows {
        for (c, cell) in r.iter().enumerate().take(cols) {
            w[c] = w[c].max(width(cell));
        }
    }
    let line = |cells: &[String]| -> String {
        let mut s = String::new();
        for (c, wc) in w.iter().enumerate() {
            let cell = cells.get(c).map_or("", String::as_str);
            s.push_str(cell);
            if c + 1 < cols {
                s.push_str(&" ".repeat(wc - width(cell) + 2));
            }
        }
        s.trim_end().to_string()
    };
    let rule = w
        .iter()
        .map(|n| "─".repeat(*n))
        .collect::<Vec<_>>()
        .join("  ");
    let mut out = vec![line(&headers), rule.clone()];
    for (i, r) in rows.iter().enumerate() {
        if i == data && i > 0 {
            out.push(rule.clone());
        }
        out.push(line(r));
    }
    out.join("\n")
}

/// A table's displayed values as CSV (RFC 4180 quoting).
fn table_csv(v: &Json) -> String {
    let (headers, rows) = table_rows(v);
    let q = |s: &str| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    std::iter::once(headers)
        .chain(rows)
        .map(|r| r.iter().map(|c| q(c)).collect::<Vec<_>>().join(","))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests;
