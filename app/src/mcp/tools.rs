//! The MCP tools (SPEC §4.6): definitions (names, descriptions, JSON schemas) and their
//! implementation on top of the same workspace code the UI uses. Independent of rmcp and Tauri.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value as Json, json};

use nodio_core::check;
use nodio_core::index::TaskFilter;
use nodio_core::tables::{self, Sheets};
use nodio_sheet::{Locale, Value};

use crate::fs_ops;
use crate::workspace::Workspace;

/// `[mcp] access`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    ReadWrite,
}

impl Access {
    pub fn from_config(s: &str) -> Self {
        if s == "read_write" {
            Access::ReadWrite
        } else {
            Access::Read
        }
    }
}

pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub write: bool,
    pub schema: Json,
}

fn obj(props: Json, required: &[&str]) -> Json {
    let mut schema =
        json!({ "type": "object", "required": required, "additionalProperties": false });
    schema["properties"] = props;
    schema
}

/// Every tool; write tools are only listed with read & write access.
pub fn definitions() -> Vec<ToolDef> {
    let path = json!({ "type": "string", "description": "Workspace-relative path of the note, e.g. \"Projects/Budget.md\"" });
    vec![
        ToolDef {
            name: "syntax_guide",
            description: "The nodio Markdown syntax for computed tables (Excel-like formulas: cell and column references, summary rows, every function), display formats, inline formulas and charts, with examples. Read it before writing or changing tables, formulas or charts.",
            write: false,
            schema: obj(json!({}), &[]),
        },
        ToolDef {
            name: "check_note",
            description: "Check a note's tables, formulas and charts exactly as nodio evaluates them, without changing anything: returns its tables (id, columns, rows), charts, and every problem to fix — formula errors with their cell and line (#REF!, #NAME?, #VALUE!, #DIV/0!, #CYCLE!, #PARSE!), inline formula errors, unknown columns in a table format, duplicate table ids, charts that don't render. Give the path of a saved note, or content to check a draft before writing it. Lines are 1-based.",
            write: false,
            schema: obj(
                json!({
                    "path": { "type": "string", "description": "Workspace-relative path of a saved note" },
                    "content": { "type": "string", "description": "Markdown to check instead of a saved note" }
                }),
                &[],
            ),
        },
        ToolDef {
            name: "list_notes",
            description: "List the notes of the open nodio workspace with path, title, tags, modified date and word count. Optionally only notes in a folder (and its subfolders) or with a tag.",
            write: false,
            schema: obj(
                json!({
                    "folder": { "type": "string", "description": "Workspace-relative folder, e.g. \"Projects\"; empty for the whole workspace" },
                    "tag": { "type": "string", "description": "Only notes with this tag (without #)" }
                }),
                &[],
            ),
        },
        ToolDef {
            name: "read_note",
            description: "Read the raw Markdown of a note. Table cells starting with = and inline code like `=SUM(t![Amount])` are formulas; use read_note_rendered for their values.",
            write: false,
            schema: obj(json!({ "path": path }), &["path"]),
        },
        ToolDef {
            name: "read_note_rendered",
            description: "Read a note as Markdown with every formula replaced by its computed value: table formula cells and inline `=…` formulas show what the nodio preview shows.",
            write: false,
            schema: obj(json!({ "path": path }), &["path"]),
        },
        ToolDef {
            name: "search",
            description: "Full-text search across the workspace (same engine as nodio's search). Case-insensitive unless the query has capitals; #tag or tag:name filter by tag. Returns notes with matching lines (0-based line numbers).",
            write: false,
            schema: obj(
                json!({
                    "query": { "type": "string", "description": "Text to find, optionally with #tag filters" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Maximum number of notes (default 20)" }
                }),
                &["query"],
            ),
        },
        ToolDef {
            name: "list_tasks",
            description: "List Markdown task checkboxes (- [ ] / - [x]) across the workspace with their note, 0-based line and text.",
            write: false,
            schema: obj(
                json!({
                    "status": { "type": "string", "enum": ["open", "done", "all"], "description": "Which tasks (default open)" },
                    "folder": { "type": "string", "description": "Only tasks in notes inside this folder" }
                }),
                &[],
            ),
        },
        ToolDef {
            name: "get_table",
            description: "Get a table of a note with computed values as JSON: id, headers, rows (display strings as the preview shows them), values (typed: numbers, text, booleans, dates as ISO strings, errors), summary_rows (rows after the data, e.g. totals).",
            write: false,
            schema: obj(
                json!({
                    "path": path,
                    "table": {
                        "type": ["string", "integer"],
                        "description": "The table: its id (from <!-- nodio:table id=… -->), \"tableN\" (1-based) or a 0-based index; default the first table"
                    }
                }),
                &["path"],
            ),
        },
        ToolDef {
            name: "eval_formula",
            description: "Evaluate a nodio formula (e.g. \"=SUM(budget![Amount])\" or \"AVG(table1![Price])\") in the scope of a note's tables. Optionally give a table so unqualified column references ([Amount]) resolve against it.",
            write: false,
            schema: obj(
                json!({
                    "path": path,
                    "formula": { "type": "string", "description": "The formula, with or without the leading =" },
                    "table": { "type": ["string", "integer"], "description": "Table id, \"tableN\" or 0-based index for unqualified references" }
                }),
                &["path", "formula"],
            ),
        },
        ToolDef {
            name: "workspace_info",
            description: "Information about the open nodio workspace: name, root folder, note / folder counts, git branch, and whether this server allows writes.",
            write: false,
            schema: obj(json!({}), &[]),
        },
        ToolDef {
            name: "create_note",
            description: "Create a new Markdown note in a folder. The file name is derived from the title (as nodio names notes); if taken, a number is appended. Content defaults to \"# <title>\". Tables with formulas and charts use nodio's syntax (see syntax_guide). Returns the new path and a check of its tables, formulas and charts (problems to fix, if any).",
            write: true,
            schema: obj(
                json!({
                    "folder": { "type": "string", "description": "Workspace-relative folder (created if missing); empty for the workspace root" },
                    "title": { "type": "string", "description": "Note title, used for the file name" },
                    "content": { "type": "string", "description": "Full Markdown content; should start with \"# <title>\"" }
                }),
                &["folder", "title"],
            ),
        },
        ToolDef {
            name: "update_note",
            description: "Change a note: either replace the whole content, or apply a patch replacing old_text with new_text. old_text must occur exactly once in the note (include surrounding text to make it unique). The user can undo the change in nodio. Tables with formulas and charts use nodio's syntax (see syntax_guide); the result reports problems in them, if any.",
            write: true,
            schema: obj(
                json!({
                    "path": path,
                    "content": { "type": "string", "description": "New full Markdown content (instead of patch)" },
                    "patch": {
                        "type": "object",
                        "properties": {
                            "old_text": { "type": "string", "description": "Exact text to replace; must occur exactly once" },
                            "new_text": { "type": "string", "description": "Replacement text" }
                        },
                        "required": ["old_text", "new_text"],
                        "additionalProperties": false
                    }
                }),
                &["path"],
            ),
        },
        ToolDef {
            name: "append_to_note",
            description: "Append Markdown at the end of a note (on a new line). The result reports problems in the note's tables, formulas and charts, if any.",
            write: true,
            schema: obj(
                json!({ "path": path, "content": { "type": "string", "description": "Markdown to append" } }),
                &["path", "content"],
            ),
        },
        ToolDef {
            name: "toggle_task",
            description: "Check or uncheck a task checkbox. Give the 0-based line and the task text as returned by list_tasks; if the line moved, the single task with that text is toggled, otherwise nothing changes.",
            write: true,
            schema: obj(
                json!({
                    "path": path,
                    "line": { "type": "integer", "minimum": 0, "description": "0-based line of the task" },
                    "expected_text": { "type": "string", "description": "The task text (without the checkbox)" }
                }),
                &["path", "line", "expected_text"],
            ),
        },
        ToolDef {
            name: "move_note",
            description: "Move a note into another folder, taking its images along and keeping image links and links between notes working (links to it in other notes and its own relative links are rewritten). Returns the new path and the notes whose links were updated.",
            write: true,
            schema: obj(
                json!({
                    "path": path,
                    "dest_folder": { "type": "string", "description": "Workspace-relative destination folder (must exist); empty for the workspace root" }
                }),
                &["path", "dest_folder"],
            ),
        },
    ]
}

/// A note changed by a write tool (for the UI's "Claude updated Budget — Undo").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteInfo {
    pub path: String,
    pub title: String,
    /// The text before the write (None for new / moved notes).
    pub previous: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Text(String),
    Json(Json),
}

pub struct Ctx<'a> {
    pub ws: &'a Arc<Workspace>,
    pub locale: &'a Locale,
    pub access: Access,
}

fn args<T: for<'de> Deserialize<'de>>(a: Json) -> Result<T, String> {
    serde_json::from_value(if a.is_null() { json!({}) } else { a })
        .map_err(|e| format!("invalid arguments: {e}"))
}

/// Runs a tool. Errors are user-readable messages (returned to the agent as tool errors).
pub fn call(ctx: &Ctx, name: &str, a: Json) -> Result<(Output, Option<WriteInfo>), String> {
    let def = definitions()
        .into_iter()
        .find(|d| d.name == name)
        .ok_or_else(|| format!("unknown tool: {name}"))?;
    if def.write && ctx.access != Access::ReadWrite {
        return Err("nodio's MCP server is read-only: allow \"Read & write\" in nodio Settings → MCP to change notes".into());
    }
    let ws = ctx.ws;
    let read = |o: Output| Ok((o, None));
    match name {
        "syntax_guide" => read(Output::Text(syntax_guide())),
        "check_note" => {
            #[derive(Deserialize)]
            struct A {
                path: Option<String>,
                content: Option<String>,
            }
            let a: A = args(a)?;
            let text = match (a.path, a.content) {
                (Some(p), None) => ws.read_note(&existing_note(ws, &p)?)?,
                (None, Some(c)) => c,
                _ => return Err("give either path or content".into()),
            };
            let r = check::check(&text, ctx.locale);
            let mut v = serde_json::to_value(&r).map_err(|e| e.to_string())?;
            v["summary"] = json!(r.summary());
            read(Output::Json(v))
        }
        "list_notes" => {
            #[derive(Deserialize)]
            struct A {
                folder: Option<String>,
                tag: Option<String>,
            }
            let a: A = args(a)?;
            read(Output::Json(list_notes(
                ws,
                a.folder.as_deref(),
                a.tag.as_deref(),
            )?))
        }
        "read_note" | "read_note_rendered" => {
            #[derive(Deserialize)]
            struct A {
                path: String,
            }
            let a: A = args(a)?;
            let rel = existing_note(ws, &a.path)?;
            let text = ws.read_note(&rel)?;
            read(Output::Text(if name == "read_note" {
                text
            } else {
                render_formulas(&text, ctx.locale)
            }))
        }
        "search" => {
            #[derive(Deserialize)]
            struct A {
                query: String,
                limit: Option<usize>,
            }
            let a: A = args(a)?;
            let idx = ws.index.read().map_err(|e| e.to_string())?;
            let results = idx.search(&a.query, None, a.limit.unwrap_or(20).clamp(1, 200));
            let v: Vec<Json> = results
                .into_iter()
                .map(|r| json!({ "path": r.path, "title": r.title, "folder": r.folder, "matches": r.hits.into_iter().map(|h| json!({ "line": h.line, "text": h.text })).collect::<Vec<_>>() }))
                .collect();
            read(Output::Json(Json::Array(v)))
        }
        "list_tasks" => {
            #[derive(Deserialize)]
            struct A {
                status: Option<String>,
                folder: Option<String>,
            }
            let a: A = args(a)?;
            let status = match a.status.as_deref().unwrap_or("open") {
                "open" => TaskFilter::Open,
                "done" => TaskFilter::Done,
                "all" => TaskFilter::All,
                s => return Err(format!("invalid status \"{s}\": use open, done or all")),
            };
            let folder = a.folder.as_deref().map(|f| folder_rel(ws, f)).transpose()?;
            let idx = ws.index.read().map_err(|e| e.to_string())?;
            let v: Vec<Json> = idx
                .tasks(status, folder.as_deref())
                .into_iter()
                .map(|t| json!({ "path": t.path, "note_title": t.title, "line": t.line, "text": t.text, "done": t.checked }))
                .collect();
            read(Output::Json(Json::Array(v)))
        }
        "get_table" => {
            #[derive(Deserialize)]
            struct A {
                path: String,
                table: Option<Json>,
            }
            let a: A = args(a)?;
            let rel = existing_note(ws, &a.path)?;
            let text = ws.read_note(&rel)?;
            read(Output::Json(get_table(
                &text,
                a.table.as_ref(),
                ctx.locale,
            )?))
        }
        "eval_formula" => {
            #[derive(Deserialize)]
            struct A {
                path: String,
                formula: String,
                table: Option<Json>,
            }
            let a: A = args(a)?;
            let rel = existing_note(ws, &a.path)?;
            let text = ws.read_note(&rel)?;
            read(Output::Json(eval_formula(
                &text,
                &a.formula,
                a.table.as_ref(),
                ctx.locale,
            )?))
        }
        "workspace_info" => {
            let idx = ws.index.read().map_err(|e| e.to_string())?;
            let git = crate::git::status(&ws.root);
            read(Output::Json(json!({
                "name": ws.name,
                "root": ws.root.display().to_string(),
                "notes": idx.notes.len(),
                "folders": idx.folders.len(),
                "tables": idx.notes.values().map(|n| n.tables).sum::<usize>(),
                "git_branch": git.as_ref().and_then(|g| g.branch.clone()),
                "git_remote": git.as_ref().and_then(|g| g.github_url.clone().or_else(|| g.remote_url.clone())),
                "access": if ctx.access == Access::ReadWrite { "read_write" } else { "read" },
            })))
        }
        "create_note" => {
            #[derive(Deserialize)]
            struct A {
                folder: String,
                title: String,
                content: Option<String>,
            }
            let a: A = args(a)?;
            if a.title.trim().is_empty() {
                return Err("the title is empty".into());
            }
            let folder = folder_rel(ws, &a.folder)?;
            let rel =
                fs_ops::create_note_titled(&ws.root, &folder, &a.title, a.content.as_deref())?;
            ws.rescan();
            let info = written(ws, &rel, None);
            let mut out = json!({ "path": rel, "title": info.title });
            let r = check::check(&ws.read_note(&rel)?, ctx.locale);
            if has_computed(&r) {
                out["check"] = json!({ "summary": r.summary(), "problems": r.problems });
            }
            Ok((Output::Json(out), Some(info)))
        }
        "update_note" => {
            #[derive(Deserialize)]
            struct P {
                old_text: String,
                new_text: String,
            }
            #[derive(Deserialize)]
            struct A {
                path: String,
                content: Option<String>,
                patch: Option<P>,
            }
            let a: A = args(a)?;
            let rel = existing_note(ws, &a.path)?;
            let old = ws.read_note(&rel)?;
            let new = match (a.content, a.patch) {
                (Some(c), None) => c,
                (None, Some(p)) => apply_text_patch(&old, &p.old_text, &p.new_text)?,
                _ => return Err("give either content or patch".into()),
            };
            write(ws, &rel, old, &new, ctx.locale)
        }
        "append_to_note" => {
            #[derive(Deserialize)]
            struct A {
                path: String,
                content: String,
            }
            let a: A = args(a)?;
            let rel = existing_note(ws, &a.path)?;
            let old = ws.read_note(&rel)?;
            let new = append_text(&old, &a.content);
            write(ws, &rel, old, &new, ctx.locale)
        }
        "toggle_task" => {
            #[derive(Deserialize)]
            struct A {
                path: String,
                line: usize,
                expected_text: String,
            }
            let a: A = args(a)?;
            let rel = existing_note(ws, &a.path)?;
            let old = ws.read_note(&rel)?;
            let patch = nodio_core::tasks::toggle_checked(&old, a.line, &a.expected_text)
                .ok_or("the task was not found (the note changed?) — nothing toggled")?;
            let new = nodio_core::patch::apply(&old, &patch);
            write(ws, &rel, old, &new, ctx.locale)
        }
        "move_note" => {
            #[derive(Deserialize)]
            struct A {
                path: String,
                dest_folder: String,
            }
            let a: A = args(a)?;
            let rel = existing_note(ws, &a.path)?;
            let dest = folder_rel(ws, &a.dest_folder)?;
            let ws2 = ws.clone();
            let rel2 = rel.clone();
            let new = fs_ops::move_entry(&ws.root, &rel, &dest, &move |img| {
                ws2.image_referenced_by_others(img, &rel2)
            })?;
            // Keep pinned / history / expanded paths in sync, as the UI's move does.
            if let Ok(mut s) = ws.state.lock() {
                s.rename_path(&rel, &new);
            }
            ws.save_state();
            ws.rescan();
            // Links to the note follow it, as in the UI (`[notes] update_links`).
            let (cfg, _) = crate::config::load_from(&crate::config::config_path());
            let relinked = if cfg.notes.update_links {
                ws.relink(&rel, &new)
            } else {
                Vec::new()
            };
            let info = written(ws, &new, None);
            Ok((
                Output::Json(
                    json!({ "path": new, "previous_path": rel, "links_updated_in": relinked }),
                ),
                Some(info),
            ))
        }
        _ => Err(format!("unknown tool: {name}")),
    }
}

fn written(ws: &Workspace, rel: &str, previous: Option<String>) -> WriteInfo {
    let title = ws.note(rel).map_or_else(
        || {
            rel.rsplit('/')
                .next()
                .unwrap_or(rel)
                .trim_end_matches(".md")
                .to_string()
        },
        |n| n.title,
    );
    WriteInfo {
        path: rel.to_string(),
        title,
        previous,
    }
}

/// Saves a note like the UI does (atomic write, index update); not marked as the UI's own save,
/// so an editor with unsaved changes gets the "Changed on disk" banner.
fn write(
    ws: &Workspace,
    rel: &str,
    old: String,
    new: &str,
    locale: &Locale,
) -> Result<(Output, Option<WriteInfo>), String> {
    if old == new {
        return Ok((Output::Text(format!("{rel}: no change")), None));
    }
    ws.write_note(rel, new, false)?;
    let info = written(ws, rel, Some(old));
    Ok((
        Output::Text(format!("Saved {rel}{}", check_suffix(new, locale))),
        Some(info),
    ))
}

/// The syntax guide: `syntax.md` with the function list from the formula engine itself.
pub fn syntax_guide() -> String {
    let functions: Vec<String> = nodio_sheet::functions()
        .iter()
        .map(|f| format!("- `{}` — {}", f.signature, f.help))
        .collect();
    SYNTAX.replace("{{FUNCTIONS}}", &functions.join("\n"))
}

const SYNTAX: &str = include_str!("syntax.md");

/// Whether a note has anything computed (tables, charts, inline formulas) worth reporting on.
fn has_computed(r: &check::Report) -> bool {
    !r.tables.is_empty() || !r.charts.is_empty() || r.inline_formulas > 0
}

/// The check of a written note for a write tool's result: empty when there is nothing
/// computed, else a summary line and the problems to fix.
fn check_suffix(text: &str, locale: &Locale) -> String {
    let r = check::check(text, locale);
    if !has_computed(&r) {
        return String::new();
    }
    let mut out = format!("\nCheck: {}.", r.summary());
    if !r.ok {
        out.push_str(" Fix them:");
        for p in &r.problems {
            let _ = write!(out, "\n- line {}: {} — {}", p.line, p.location, p.error);
            if let Some(src) = &p.source
                && !src.contains('\n')
            {
                let _ = write!(out, " (in `{src}`)");
            }
        }
    }
    out
}

/// Replaces the single occurrence of `old_text`.
pub fn apply_text_patch(text: &str, old_text: &str, new_text: &str) -> Result<String, String> {
    if old_text.is_empty() {
        return Err("patch.old_text is empty".into());
    }
    match text.matches(old_text).count() {
        0 => Err("patch.old_text was not found in the note (it must match exactly, including whitespace)".into()),
        1 => Ok(text.replacen(old_text, new_text, 1)),
        n => Err(format!("patch.old_text occurs {n} times in the note — include more surrounding text so it matches exactly once")),
    }
}

pub fn append_text(text: &str, content: &str) -> String {
    let mut s = text.to_string();
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    s.push_str(content);
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

// ───────────────────────────── paths ─────────────────────────────

/// Normalizes a workspace-relative path from an agent and rejects hidden components
/// (`.git`, `.img`, …) on top of [`fs_ops::resolve`]'s checks.
fn normalize(path: &str) -> Result<String, String> {
    let p = path.trim().trim_start_matches("./").trim_matches('/');
    if p.split('/').any(|c| c.starts_with('.') || c.is_empty()) && !p.is_empty() {
        return Err(format!("invalid path: {path}"));
    }
    Ok(p.to_string())
}

/// The closest existing ancestor of `full` must be inside the workspace (catches symlinked
/// folders for paths that don't exist yet).
fn check_inside(root: &Path, full: &Path) -> Result<(), String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let mut p = full;
    loop {
        if let Ok(c) = p.canonicalize() {
            return if c.starts_with(&root) {
                Ok(())
            } else {
                Err("path outside the workspace".into())
            };
        }
        p = p.parent().ok_or("path outside the workspace")?;
    }
}

/// A validated path to an existing `.md` note.
pub fn existing_note(ws: &Workspace, path: &str) -> Result<String, String> {
    let rel = normalize(path)?;
    let full = fs_ops::resolve(&ws.root, &rel)?;
    check_inside(&ws.root, &full)?;
    if !fs_ops::is_note(&full) {
        return Err(format!("not a Markdown note: {path}"));
    }
    if !full.is_file() {
        return Err(format!("no such note: {path}"));
    }
    Ok(rel)
}

/// A validated folder path (may not exist yet; must not be a file).
pub fn folder_rel(ws: &Workspace, folder: &str) -> Result<String, String> {
    let rel = normalize(folder)?;
    let full = fs_ops::resolve(&ws.root, &rel)?;
    check_inside(&ws.root, &full)?;
    if full.exists() && !full.is_dir() {
        return Err(format!("not a folder: {folder}"));
    }
    Ok(rel)
}

// ───────────────────────────── read tools ─────────────────────────────

fn iso(ms: i64) -> String {
    use chrono::TimeZone as _;
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, false))
        .unwrap_or_default()
}

fn list_notes(ws: &Workspace, folder: Option<&str>, tag: Option<&str>) -> Result<Json, String> {
    let folder = folder
        .map(|f| folder_rel(ws, f))
        .transpose()?
        .filter(|f| !f.is_empty());
    let prefix = folder.map(|f| format!("{f}/"));
    let tag = tag
        .map(|t| t.trim().trim_start_matches('#').to_string())
        .filter(|t| !t.is_empty());
    let idx = ws.index.read().map_err(|e| e.to_string())?;
    let v: Vec<Json> = idx
        .notes
        .values()
        .filter(|n| prefix.as_ref().is_none_or(|p| n.path.starts_with(p)))
        .filter(|n| tag.as_ref().is_none_or(|t| n.tags.iter().any(|x| x.eq_ignore_ascii_case(t))))
        .map(|n| json!({ "path": n.path, "title": n.title, "tags": n.tags, "modified": iso(n.modified), "words": n.words }))
        .collect();
    Ok(Json::Array(v))
}

/// A cell value as JSON: numbers, text, booleans, dates (ISO), null for blank, errors as objects.
pub fn value_json(v: &Value) -> Json {
    match v {
        Value::Blank => Json::Null,
        Value::Number(n) => serde_json::Number::from_f64(*n).map_or(Json::Null, Json::Number),
        Value::Text(s) => Json::String(s.clone()),
        Value::Bool(b) => Json::Bool(*b),
        Value::Date(d) => {
            let midnight = d.time() == chrono::NaiveTime::MIN;
            Json::String(if midnight {
                d.format("%Y-%m-%d").to_string()
            } else {
                d.format("%Y-%m-%dT%H:%M:%S").to_string()
            })
        }
        Value::Error(e) => json!({ "error": e.kind.code(), "message": e.message }),
    }
}

/// Table by id / `tableN` (string) or 0-based index (number); the first table when `None`.
fn pick_table(sheets: &Sheets, table: Option<&Json>) -> Result<usize, String> {
    let n = sheets.tables.len();
    if n == 0 {
        return Err("the note has no tables".into());
    }
    let found = match table {
        None | Some(Json::Null) => Some(0),
        Some(Json::Number(i)) => i
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .filter(|i| *i < n),
        Some(Json::String(s)) => sheets
            .table_by_name(s)
            .or_else(|| s.trim().parse::<usize>().ok().filter(|i| *i < n)),
        Some(_) => None,
    };
    found.ok_or_else(|| {
        let ids: Vec<&str> = sheets.tables.iter().map(|t| t.id.as_str()).collect();
        format!("no such table; the note's tables are: {}", ids.join(", "))
    })
}

pub fn get_table(text: &str, table: Option<&Json>, locale: &Locale) -> Result<Json, String> {
    let sheets = Sheets::analyze(text, locale);
    let t = &sheets.tables[pick_table(&sheets, table)?];
    let display = |rows: &[Vec<nodio_sheet::Cell>]| -> Vec<Vec<String>> {
        rows.iter()
            .map(|r| r.iter().map(|c| c.display.clone()).collect())
            .collect()
    };
    let data = t.data_rows();
    let summary = &t.rows[t.summary_start..];
    Ok(json!({
        "id": t.id,
        "headers": t.headers,
        "rows": display(data),
        "values": data.iter().map(|r| r.iter().map(|c| value_json(&c.value)).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "summary_rows": display(summary),
    }))
}

pub fn eval_formula(
    text: &str,
    formula: &str,
    table: Option<&Json>,
    locale: &Locale,
) -> Result<Json, String> {
    let sheets = Sheets::analyze(text, locale);
    let t = match table {
        None | Some(Json::Null) => None,
        some => Some(pick_table(&sheets, some)?),
    };
    match sheets.workbook.eval_formula(formula, t, None) {
        Value::Error(e) => Ok(json!({ "error": e.kind.code(), "message": e.message })),
        v => Ok(
            json!({ "value": value_json(&v), "display": sheets.workbook.eval_formula_display(formula, t, None) }),
        ),
    }
}

/// The note with formulas replaced by their values: tables are rewritten with computed cells
/// (`tables::table_markdown`), inline `` `=…` `` code spans outside code blocks become values.
pub fn render_formulas(text: &str, locale: &Locale) -> String {
    let sheets = Sheets::analyze(text, locale);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut fence: Option<(char, usize)> = None;
    let mut i = 0;
    while i < lines.len() {
        if fence.is_none()
            && let Some(b) = sheets.blocks.iter().find(|b| b.start_line == i)
        {
            let md = tables::table_markdown(b, &sheets.tables[b.index]);
            out.extend(
                md.trim_end_matches('\n')
                    .split('\n')
                    .map(|l| format!("{}{l}", b.prefix)),
            );
            i = b.end_line.max(i + 1);
            continue;
        }
        let line = lines[i];
        let body = line.trim_start_matches(['>', ' ', '\t']);
        let marker = body
            .chars()
            .next()
            .filter(|c| *c == '`' || *c == '~')
            .map(|c| (c, body.chars().take_while(|x| *x == c).count()));
        match (fence, marker) {
            (None, Some((c, n))) if n >= 3 => {
                fence = Some((c, n));
                out.push(line.to_string());
            }
            (Some((c, n)), Some((c2, n2)))
                if c == c2 && n2 >= n && body.trim_end().chars().all(|x| x == c) =>
            {
                fence = None;
                out.push(line.to_string());
            }
            (Some(_), _) => out.push(line.to_string()),
            (None, _) => out.push(bake_inline(line, &|f| {
                sheets.workbook.eval_formula_display(f, None, None)
            })),
        }
        i += 1;
    }
    out.join("\n")
}

/// Replaces `` `=formula` `` code spans of one line with `eval(formula)`.
fn bake_inline(line: &str, eval: &dyn Fn(&str) -> String) -> String {
    let b = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && b.get(i + 1) == Some(&b'`') {
            out.push_str("\\`");
            i += 2;
            continue;
        }
        if b[i] != b'`' {
            let next = line[i..]
                .find(['`', '\\'])
                .map_or(b.len(), |n| i + n.max(1));
            out.push_str(&line[i..next]);
            i = next;
            continue;
        }
        let run = b[i..].iter().take_while(|c| **c == b'`').count();
        let start = i + run;
        // The closing run of exactly `run` backticks.
        let mut j = start;
        let mut close = None;
        while j < b.len() {
            if b[j] == b'`' {
                let r = b[j..].iter().take_while(|c| **c == b'`').count();
                if r == run {
                    close = Some(j);
                    break;
                }
                j += r;
            } else {
                j += 1;
            }
        }
        let Some(end) = close else {
            out.push_str(&line[i..start]);
            i = start;
            continue;
        };
        let content = &line[start..end];
        let inner = if content.len() >= 2
            && content.starts_with(' ')
            && content.ends_with(' ')
            && !content.trim().is_empty()
        {
            &content[1..content.len() - 1]
        } else {
            content
        };
        if inner.starts_with('=') && inner.len() > 1 {
            out.push_str(&eval(inner));
        } else {
            out.push_str(&line[i..end + run]);
        }
        i = end + run;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every example in the syntax guide is valid: checked by the same engine as notes.
    #[test]
    fn syntax_guide_examples_check_clean() {
        let guide = syntax_guide();
        assert!(!guide.contains("{{"), "unreplaced placeholder");
        for f in nodio_sheet::functions() {
            assert!(
                guide.contains(&format!("`{}`", f.signature)),
                "{} missing",
                f.name
            );
        }
        // Example blocks: lines ```markdown / ````markdown up to the same fence alone on a line.
        let mut examples = Vec::new();
        let mut open: Option<(&str, Vec<&str>)> = None;
        for line in guide.lines() {
            match &mut open {
                None => {
                    if let Some(ticks) = line.strip_suffix("markdown")
                        && ticks.len() >= 3
                        && ticks.chars().all(|c| c == '`')
                    {
                        open = Some((ticks, Vec::new()));
                    }
                }
                Some((ticks, body)) => {
                    if line == *ticks {
                        examples.push(body.join("\n"));
                        open = None;
                    } else {
                        body.push(line);
                    }
                }
            }
        }
        assert!(open.is_none(), "unclosed example");
        assert!(examples.len() >= 5, "{}", examples.len());
        // Inline formulas refer to the tables of the other examples in the guide.
        for ex in &examples {
            let others: Vec<&str> = examples
                .iter()
                .filter(|o| *o != ex)
                .map(String::as_str)
                .collect();
            let r = check::check(
                &format!("{}\n\n{ex}", others.join("\n\n")),
                &Locale::default(),
            );
            assert!(r.ok, "example:\n{ex}\nproblems: {:#?}", r.problems);
        }
        let complete = examples
            .iter()
            .find(|e| e.starts_with("# Q1 budget"))
            .expect("complete example");
        let r = check::check(complete, &Locale::default());
        assert!(r.ok, "{:#?}", r.problems);
        assert_eq!(
            (r.tables.len(), r.charts.len(), r.inline_formulas),
            (1, 2, 3)
        );
    }

    const NOTE: &str = "# Budget\n\n<!-- nodio:table id=budget -->\n| Item | Amount |\n|------|-------:|\n| Rent | 1200 |\n| Food | 300 |\n| Total | =SUM([Amount]) |\n\nAverage: `=AVG(budget![Amount])`, code: `x = 1`.\n\n```\n`=SUM(budget![Amount])`\n```\n";

    #[test]
    fn rendered_note_bakes_table_and_inline_formulas() {
        let r = render_formulas(NOTE, &Locale::default());
        assert!(r.contains("| Total |   1500 |"), "{r}");
        assert!(!r.contains("=SUM([Amount])"), "{r}");
        assert!(r.contains("<!-- nodio:table id=budget -->"));
        assert!(r.contains("Average: 750, code: `x = 1`."), "{r}");
        // Code blocks stay as written.
        assert!(r.contains("```\n`=SUM(budget![Amount])`\n```"), "{r}");
        assert!(r.starts_with("# Budget\n\n"));
    }

    #[test]
    fn inline_baking_handles_backtick_runs() {
        let e = |f: &str| format!("<{f}>");
        assert_eq!(bake_inline("a `=1` b ``=2`` c", &e), "a <=1> b <=2> c");
        assert_eq!(bake_inline("`` `=x` ``", &e), "`` `=x` ``");
        assert_eq!(bake_inline("unclosed `=1", &e), "unclosed `=1");
        assert_eq!(bake_inline("\\`=1\\` ok", &e), "\\`=1\\` ok");
        assert_eq!(bake_inline("`=` and ` = `", &e), "`=` and ` = `");
        assert_eq!(bake_inline("zażółć `=1`", &e), "zażółć <=1>");
    }

    #[test]
    fn table_json() {
        let v = get_table(NOTE, Some(&json!("budget")), &Locale::default()).unwrap();
        assert_eq!(v["id"], "budget");
        assert_eq!(v["headers"], json!(["Item", "Amount"]));
        assert_eq!(v["rows"], json!([["Rent", "1200"], ["Food", "300"]]));
        assert_eq!(v["values"], json!([["Rent", 1200.0], ["Food", 300.0]]));
        assert_eq!(v["summary_rows"], json!([["Total", "1500"]]));
        assert_eq!(
            get_table(NOTE, Some(&json!(0)), &Locale::default()).unwrap()["id"],
            "budget"
        );
        assert_eq!(
            get_table(NOTE, Some(&json!("table1")), &Locale::default()).unwrap()["id"],
            "budget"
        );
        assert_eq!(
            get_table(NOTE, None, &Locale::default()).unwrap()["id"],
            "budget"
        );
        assert!(
            get_table(NOTE, Some(&json!("nope")), &Locale::default())
                .unwrap_err()
                .contains("budget")
        );
        assert!(get_table("no tables", None, &Locale::default()).is_err());
    }

    #[test]
    fn formulas_evaluate_in_note_scope() {
        let v = eval_formula(NOTE, "=MAX(budget![Amount])", None, &Locale::default()).unwrap();
        assert_eq!(v["value"], json!(1200.0));
        let v = eval_formula(
            NOTE,
            "SUM([Amount])",
            Some(&json!("budget")),
            &Locale::default(),
        )
        .unwrap();
        assert_eq!(v["display"], "1500");
        let v = eval_formula(NOTE, "=SUM(nope![Amount])", None, &Locale::default()).unwrap();
        assert!(v["error"].is_string());
    }

    #[test]
    fn patch_requires_a_unique_match() {
        assert_eq!(apply_text_patch("a b c", "b", "B").unwrap(), "a B c");
        assert!(
            apply_text_patch("a b b", "b", "B")
                .unwrap_err()
                .contains("2 times")
        );
        assert!(
            apply_text_patch("a b c", "x", "B")
                .unwrap_err()
                .contains("not found")
        );
        assert!(apply_text_patch("a b c", "", "B").is_err());
        assert_eq!(apply_text_patch("x\ny\n", "y\n", "z\n").unwrap(), "x\nz\n");
    }

    #[test]
    fn append_keeps_lines_apart() {
        assert_eq!(append_text("a", "b"), "a\nb\n");
        assert_eq!(append_text("a\n", "b\n"), "a\nb\n");
        assert_eq!(append_text("", "b"), "b\n");
    }

    #[test]
    fn paths_are_validated() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("sub")).unwrap();
        std::fs::write(d.path().join("sub/n.md"), "# N").unwrap();
        std::fs::write(d.path().join("x.pdf"), "").unwrap();
        super::super::tests::set_home();
        let ws = Workspace::open(d.path()).unwrap();
        assert_eq!(existing_note(&ws, "/sub/n.md").unwrap(), "sub/n.md");
        assert!(existing_note(&ws, "../n.md").is_err());
        assert!(existing_note(&ws, "sub/../../n.md").is_err());
        assert!(existing_note(&ws, "x.pdf").is_err());
        assert!(existing_note(&ws, "missing.md").is_err());
        assert!(existing_note(&ws, ".git/n.md").is_err());
        assert!(folder_rel(&ws, "sub/.img").is_err());
        assert!(folder_rel(&ws, "sub/n.md").is_err());
        assert_eq!(folder_rel(&ws, "").unwrap(), "");
        assert_eq!(folder_rel(&ws, "new/deeper/").unwrap(), "new/deeper");
    }

    #[test]
    fn write_tools_respect_access_and_report_writes() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Budget.md"), NOTE).unwrap();
        std::fs::create_dir_all(d.path().join("Archive")).unwrap();
        super::super::tests::set_home();
        let ws = Workspace::open(d.path()).unwrap();
        let locale = Locale::default();
        let ro = Ctx {
            ws: &ws,
            locale: &locale,
            access: Access::Read,
        };
        assert!(
            call(
                &ro,
                "append_to_note",
                json!({ "path": "Budget.md", "content": "x" })
            )
            .unwrap_err()
            .contains("read-only")
        );
        assert!(call(&ro, "read_note", json!({ "path": "Budget.md" })).is_ok());
        let rw = Ctx {
            ws: &ws,
            locale: &locale,
            access: Access::ReadWrite,
        };
        let (_, w) = call(&rw, "update_note", json!({ "path": "Budget.md", "patch": { "old_text": "| Food | 300 |", "new_text": "| Food | 400 |" } })).unwrap();
        let w = w.unwrap();
        assert_eq!(w.title, "Budget");
        assert_eq!(w.previous.as_deref(), Some(NOTE));
        assert!(
            std::fs::read_to_string(d.path().join("Budget.md"))
                .unwrap()
                .contains("| Food | 400 |")
        );
        let (out, w) = call(
            &rw,
            "create_note",
            json!({ "folder": "Ideas", "title": "New idea" }),
        )
        .unwrap();
        assert_eq!(
            out,
            Output::Json(json!({ "path": "Ideas/New_idea.md", "title": "New idea" }))
        );
        assert!(w.unwrap().previous.is_none());
        let (out, _) = call(
            &rw,
            "move_note",
            json!({ "path": "Ideas/New_idea.md", "dest_folder": "Archive" }),
        )
        .unwrap();
        assert_eq!(
            out,
            Output::Json(
                json!({ "path": "Archive/New_idea.md", "previous_path": "Ideas/New_idea.md", "links_updated_in": [] })
            )
        );
        assert!(ws.note("Archive/New_idea.md").is_some());
        let (out, _) = call(&rw, "list_notes", json!({ "folder": "Archive" })).unwrap();
        let Output::Json(Json::Array(notes)) = out else {
            panic!()
        };
        assert_eq!(notes.len(), 1);
        assert!(call(&rw, "delete_note", json!({})).is_err());
    }
}
