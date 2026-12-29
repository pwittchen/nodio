//! Tauri commands (SPEC §11.3). The contract with the UI is `ui/lib/api.ts`.

#![allow(
    clippy::needless_pass_by_value,
    reason = "Tauri commands take their arguments and `State` by value"
)]

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use nodio_core::index::{NoteEntry, TaskFilter};
use nodio_core::markdown::{self, ImageMode, RenderOptions};
use nodio_core::notes;
use nodio_core::patch::Patch;
use nodio_core::tables::{self, Sheets, TableAction};

use crate::config::{self, Config, WorkspaceState};
use crate::fs_ops;
use crate::state::AppState;
use crate::workspace::{self, WorkspaceInfo};

type Res<T> = Result<T, String>;

#[derive(Serialize, Clone)]
pub struct Notice {
    pub message: String,
    pub kind: &'static str,
    pub action: Option<NoticeAction>,
}

#[derive(Serialize, Clone)]
pub struct NoticeAction {
    pub label: String,
    pub command: String,
}

pub fn notice(
    app: &AppHandle,
    message: impl Into<String>,
    kind: &'static str,
    action: Option<(&str, &str)>,
) {
    let _ = app.emit(
        "notice",
        Notice {
            message: message.into(),
            kind,
            action: action.map(|(l, c)| NoticeAction {
                label: l.into(),
                command: c.into(),
            }),
        },
    );
}

// ───────────────────────────── startup, config, workspace ─────────────────────────────

#[derive(Serialize)]
pub struct Startup {
    config: Config,
    workspace: Option<WorkspaceInfo>,
    missing_workspace: Option<String>,
    state: WorkspaceState,
    config_path: String,
    version: String,
    default_workspace: String,
}

#[tauri::command]
pub fn startup(app: AppHandle, state: State<AppState>) -> Startup {
    if let Some(err) = state.config_error.lock().ok().and_then(|mut e| e.take()) {
        notice(&app, err, "error", None);
    }
    let ws = state.workspace.read().ok().and_then(|w| w.clone());
    Startup {
        config: state.config(),
        workspace: ws.as_ref().map(|w| w.info()),
        missing_workspace: state.missing_workspace.lock().ok().and_then(|m| m.clone()),
        state: ws
            .as_ref()
            .and_then(|w| w.state.lock().ok().map(|s| s.clone()))
            .unwrap_or_default(),
        config_path: config::config_path().display().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        default_workspace: {
            let d = workspace::default_dir();
            d.canonicalize().unwrap_or(d).display().to_string()
        },
    }
}

#[tauri::command]
pub fn get_config(state: State<AppState>) -> Config {
    state.config()
}

#[tauri::command]
pub fn set_config(app: AppHandle, state: State<AppState>, config: Config) -> Config {
    apply_config(&app, &state, config)
}

fn apply_config(app: &AppHandle, state: &AppState, mut new: Config) -> Config {
    let old = state.config();
    // The workspace and window geometry are owned by the backend.
    new.workspace = old.workspace.clone();
    new.window = old.window.clone();
    crate::transcribe::sanitize(&mut new.transcription, state.transcribe.model_ready());
    state.update_config(|c| *c = new.clone());
    if old.mcp.enabled != new.mcp.enabled {
        state.mcp.set_enabled(app, new.mcp.enabled);
    } else if old.mcp != new.mcp {
        state.mcp.config_changed(app);
    }
    state.config()
}

#[tauri::command]
pub fn set_state(app_state: State<AppState>, state: WorkspaceState) -> Res<()> {
    let ws = app_state.ws()?;
    *ws.state.lock().map_err(|e| e.to_string())? = state;
    ws.save_state();
    Ok(())
}

#[derive(Serialize)]
pub struct Opened {
    info: WorkspaceInfo,
    state: WorkspaceState,
}

#[tauri::command]
pub fn open_workspace(app: AppHandle, state: State<AppState>, path: String) -> Res<Opened> {
    let ws = state.open_workspace(&app, &config::expand_tilde(&path))?;
    let s = ws.state.lock().map(|s| s.clone()).unwrap_or_default();
    let _ = app.emit("git://changed", crate::git::status(&ws.root));
    Ok(Opened {
        info: ws.info(),
        state: s,
    })
}

/// Removes a workspace from nodio (SPEC §4.1): out of the recent list, its state and cache
/// deleted. The folder and its notes stay on disk. The open workspace can't be removed.
#[tauri::command]
pub fn remove_workspace(state: State<AppState>, path: String) -> Res<Config> {
    let raw = config::expand_tilde(&path);
    let target = raw.canonicalize().unwrap_or_else(|_| raw.clone());
    if let Ok(ws) = state.ws()
        && ws.root == target
    {
        return Err("The open workspace can't be removed.".into());
    }
    state.update_config(|c| {
        c.forget_recent(&raw);
        c.forget_recent(&target);
    });
    config::forget_workspace_files(&target);
    Ok(state.config())
}

#[tauri::command]
pub fn create_default_workspace(app: AppHandle, state: State<AppState>) -> Res<Opened> {
    let dir = workspace::create_default()?;
    open_workspace(app, state, dir.display().to_string())
}

// ───────────────────────────── tree & notes ─────────────────────────────

#[tauri::command]
pub fn list_tree(state: State<AppState>) -> Res<workspace::TreeNode> {
    let ws = state.ws()?;
    let cfg = state.config();
    Ok(workspace::tree(
        &ws,
        cfg.sidebar.sort == "modified",
        cfg.sidebar.show_other_files,
    ))
}

#[derive(Serialize, Clone, Debug)]
pub struct NoteMeta {
    pub path: String,
    pub title: String,
    pub folder: String,
    pub tags: Vec<String>,
    pub modified: i64,
    pub created: i64,
    pub words: usize,
    pub excerpt: String,
    pub first_image: Option<String>,
    pub tasks_open: usize,
    pub tasks_done: usize,
}

pub fn note_meta(n: &NoteEntry) -> NoteMeta {
    NoteMeta {
        path: n.path.clone(),
        title: n.title.clone(),
        folder: n.folder().to_string(),
        tags: n.tags.clone(),
        modified: n.modified,
        created: n.created,
        words: n.words,
        excerpt: n.excerpt.clone(),
        first_image: n.images.first().map(|i| markdown::image_url(i)),
        tasks_open: n.tasks.iter().filter(|t| !t.checked).count(),
        tasks_done: n.tasks.iter().filter(|t| t.checked).count(),
    }
}

#[tauri::command]
pub fn list_notes(state: State<AppState>) -> Res<Vec<NoteMeta>> {
    let ws = state.ws()?;
    let idx = ws.index.read().map_err(|e| e.to_string())?;
    Ok(idx.notes.values().map(note_meta).collect())
}

#[tauri::command]
pub fn list_folders(state: State<AppState>) -> Res<Vec<String>> {
    let ws = state.ws()?;
    let idx = ws.index.read().map_err(|e| e.to_string())?;
    let mut v = vec![String::new()];
    v.extend(idx.folders.iter().cloned());
    Ok(v)
}

#[tauri::command]
pub fn read_note(state: State<AppState>, path: String) -> Res<String> {
    state.ws()?.read_note(&path)
}

#[tauri::command]
pub fn write_note(state: State<AppState>, path: String, text: String) -> Res<()> {
    state.ws()?.write_note(&path, &text, true)
}

#[tauri::command]
pub fn create_note(state: State<AppState>, dir: String) -> Res<String> {
    let ws = state.ws()?;
    let p = fs_ops::create_note(&ws.root, &dir, "# ")?;
    ws.rescan();
    Ok(p)
}

#[tauri::command]
pub fn create_spreadsheet(state: State<AppState>, dir: String) -> Res<String> {
    let ws = state.ws()?;
    let p = fs_ops::create_spreadsheet(&ws.root, &dir)?;
    ws.rescan();
    Ok(p)
}

#[tauri::command]
pub fn create_presentation(state: State<AppState>, dir: String) -> Res<String> {
    let ws = state.ws()?;
    let p = fs_ops::create_presentation(&ws.root, &dir)?;
    ws.rescan();
    Ok(p)
}

#[tauri::command]
pub fn create_note_titled(state: State<AppState>, dir: String, title: String) -> Res<String> {
    let ws = state.ws()?;
    let p = fs_ops::create_note_titled(&ws.root, &dir, &title, None)?;
    ws.rescan();
    Ok(p)
}

/// A note created from a template or opened as the daily note.
#[derive(Serialize)]
pub struct CreatedNote {
    pub path: String,
    /// False: the daily note already existed and was only opened.
    pub created: bool,
}

/// The workspace path of `name` in the templates folder, matched case-insensitively.
fn template_path(ws: &workspace::Workspace, folder: &str, name: &str) -> Option<String> {
    let want = if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    };
    let idx = ws.index.read().ok()?;
    idx.notes
        .keys()
        .find(|p| nodio_core::links::same_path(p, &want))
        .cloned()
}

/// Today's daily note (SPEC §4.8): `<daily folder>/<date>.md`, created from the `Daily`
/// template (else a `# date` heading) when it doesn't exist yet. `date` / `time` come from the
/// UI's clock (`YYYY-MM-DD`, `HH:MM`).
#[tauri::command]
pub fn daily_note(state: State<AppState>, date: String, time: String) -> Res<CreatedNote> {
    use nodio_core::templates;
    if !templates::is_date(&date) {
        return Err(format!("invalid date: {date}"));
    }
    let ws = state.ws()?;
    let cfg = state.config().notes;
    let folder = config::NotesCfg::folder(&cfg.daily_folder);
    let path = if folder.is_empty() {
        format!("{date}.md")
    } else {
        format!("{folder}/{date}.md")
    };
    let abs = fs_ops::resolve(&ws.root, &path)?;
    if abs.exists() {
        return Ok(CreatedNote {
            path,
            created: false,
        });
    }
    let templates_folder = config::NotesCfg::folder(&cfg.templates_folder);
    let template =
        template_path(&ws, &templates_folder, "Daily.md").and_then(|p| ws.read_note(&p).ok());
    let text = templates::daily_text(template.as_deref(), &date, &time);
    if let Some(dir) = abs.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs_ops::write_note(&ws.root, &path, &text)?;
    ws.rescan();
    Ok(CreatedNote {
        path,
        created: true,
    })
}

/// A new note in `dir` from the template note `template` (SPEC §4.8), its placeholders filled
/// in. Named after its title when the template gives one, else `Untitled.md`.
#[tauri::command]
pub fn create_from_template(
    state: State<AppState>,
    dir: String,
    template: String,
    date: String,
    time: String,
) -> Res<CreatedNote> {
    use nodio_core::templates::{Vars, expand};
    let ws = state.ws()?;
    let source = ws.read_note(&template)?;
    let text = expand(
        &source,
        &Vars {
            date: &date,
            time: &time,
            title: "",
        },
    );
    let path = match notes::explicit_title(&text) {
        Some(title) if notes::slug(&title).is_some() => {
            fs_ops::create_note_titled(&ws.root, &dir, &title, Some(&text))?
        }
        _ => fs_ops::create_note(&ws.root, &dir, &text)?,
    };
    ws.rescan();
    Ok(CreatedNote {
        path,
        created: true,
    })
}

#[tauri::command]
pub fn create_folder(state: State<AppState>, dir: String, name: String) -> Res<String> {
    let ws = state.ws()?;
    let p = fs_ops::create_folder(&ws.root, &dir, &name)?;
    ws.rescan();
    Ok(p)
}

/// Keeps the workspace state and index in step with a rename / move, then rewrites the links to
/// what moved (`[notes] update_links`). Returns the number of notes whose links were updated.
fn after_rename(
    ws: &workspace::Workspace,
    old: &str,
    new: &str,
    user_named: bool,
    update_links: bool,
) -> usize {
    if let Ok(mut s) = ws.state.lock() {
        s.rename_path(old, new);
        if user_named && !s.user_named.iter().any(|p| p == new) {
            s.user_named.push(new.to_string());
        }
    }
    ws.save_state();
    ws.rescan();
    if update_links {
        ws.relink(old, new).len()
    } else {
        0
    }
}

/// "Updated links in 3 notes" after a rename or move the user made.
fn links_notice(app: &AppHandle, count: usize) {
    if count > 0 {
        let notes = if count == 1 { "note" } else { "notes" };
        notice(
            app,
            format!("Updated links in {count} {notes}"),
            "info",
            None,
        );
    }
}

#[tauri::command]
pub fn rename(app: AppHandle, state: State<AppState>, path: String, name: String) -> Res<String> {
    let ws = state.ws()?;
    let new = fs_ops::rename(&ws.root, &path, &name)?;
    let count = after_rename(
        &ws,
        &path,
        &new,
        fs_ops::is_note(std::path::Path::new(&new)),
        state.config().notes.update_links,
    );
    links_notice(&app, count);
    Ok(new)
}

#[tauri::command]
pub fn rename_from_title(
    state: State<AppState>,
    path: String,
    text: String,
    previous: Option<String>,
) -> Res<Option<String>> {
    let ws = state.ws()?;
    let cfg = state.config();
    if !cfg.notes.rename_from_title {
        return Ok(None);
    }
    if ws.state.lock().is_ok_and(|s| s.user_named.contains(&path)) {
        return Ok(None);
    }
    ws.write_note(&path, &text, true)?;
    let new = fs_ops::rename_from_title(&ws.root, &path, &text, previous.as_deref())?;
    if let Some(n) = &new {
        after_rename(&ws, &path, n, false, cfg.notes.update_links);
    }
    Ok(new)
}

#[tauri::command]
pub fn move_entry(
    app: AppHandle,
    state: State<AppState>,
    path: String,
    dest_dir: String,
) -> Res<String> {
    let ws = state.ws()?;
    let ws2 = ws.clone();
    let p2 = path.clone();
    let new = fs_ops::move_entry(&ws.root, &path, &dest_dir, &move |img| {
        ws2.image_referenced_by_others(img, &p2)
    })?;
    let count = after_rename(&ws, &path, &new, false, state.config().notes.update_links);
    links_notice(&app, count);
    Ok(new)
}

#[tauri::command]
pub fn duplicate(state: State<AppState>, path: String) -> Res<String> {
    let ws = state.ws()?;
    let p = fs_ops::duplicate(&ws.root, &path)?;
    ws.rescan();
    Ok(p)
}

#[tauri::command]
pub fn count_notes(state: State<AppState>, path: String) -> Res<usize> {
    let ws = state.ws()?;
    let idx = ws.index.read().map_err(|e| e.to_string())?;
    let prefix = format!("{path}/");
    Ok(idx
        .notes
        .keys()
        .filter(|k| path.is_empty() || k.starts_with(&prefix))
        .count())
}

fn exclusive_image_paths(ws: &workspace::Workspace, path: &str) -> Vec<String> {
    ws.note(path)
        .map(|n| {
            n.images
                .into_iter()
                .filter(|i| !ws.image_referenced_by_others(i, path))
                .collect()
        })
        .unwrap_or_default()
}

#[tauri::command]
pub fn exclusive_images(state: State<AppState>, path: String) -> Res<usize> {
    let ws = state.ws()?;
    Ok(exclusive_image_paths(&ws, &path).len())
}

#[tauri::command]
pub fn trash(app: AppHandle, state: State<AppState>, path: String, with_images: bool) -> Res<()> {
    let ws = state.ws()?;
    if path.is_empty() {
        return Err("cannot trash the workspace".into());
    }
    let mut paths = vec![fs_ops::resolve(&ws.root, &path)?];
    if with_images {
        for img in exclusive_image_paths(&ws, &path) {
            if let Ok(p) = fs_ops::resolve(&ws.root, &img) {
                paths.push(p);
            }
        }
    }
    fs_ops::trash_paths(&paths)?;
    if let Ok(mut s) = ws.state.lock() {
        s.remove_path(&path);
    }
    ws.save_state();
    ws.rescan();
    if let Ok(mut t) = state.last_trash.lock() {
        *t = paths;
    }
    notice(&app, "Moved to Trash", "info", Some(("Undo", "undo_trash")));
    Ok(())
}

#[tauri::command]
pub fn undo_trash(state: State<AppState>) -> Res<()> {
    let ws = state.ws()?;
    let paths = std::mem::take(&mut *state.last_trash.lock().map_err(|e| e.to_string())?);
    fs_ops::restore_from_trash(&paths)?;
    ws.rescan();
    Ok(())
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum ImageSource {
    Path { path: String },
    Bytes { bytes: Vec<u8>, ext: String },
}

#[tauri::command]
pub fn import_image(state: State<AppState>, note: String, source: ImageSource) -> Res<String> {
    let ws = state.ws()?;
    let r = match source {
        ImageSource::Path { path } => {
            fs_ops::import_image_path(&ws.root, &note, std::path::Path::new(&path))?
        }
        ImageSource::Bytes { bytes, ext } => {
            fs_ops::import_image_bytes(&ws.root, &note, &bytes, &ext)?
        }
    };
    ws.rescan();
    Ok(r)
}

#[tauri::command]
pub fn import_files(state: State<AppState>, dir: String, paths: Vec<String>) -> Res<Vec<String>> {
    let ws = state.ws()?;
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let r = fs_ops::import_files(&ws.root, &dir, &paths, true)?;
    ws.rescan();
    Ok(r)
}

#[derive(Serialize)]
pub struct UnusedImage {
    path: String,
    url: String,
    size: u64,
}

#[tauri::command]
pub fn unused_images(state: State<AppState>) -> Res<Vec<UnusedImage>> {
    let ws = state.ws()?;
    ws.rescan();
    let idx = ws.index.read().map_err(|e| e.to_string())?;
    Ok(idx
        .unused_images()
        .into_iter()
        .map(|p| UnusedImage {
            size: std::fs::metadata(ws.root.join(&p)).map_or(0, |m| m.len()),
            url: markdown::image_url(&p),
            path: p,
        })
        .collect())
}

#[tauri::command]
pub fn trash_images(state: State<AppState>, paths: Vec<String>) -> Res<()> {
    let ws = state.ws()?;
    let abs: Vec<PathBuf> = paths
        .iter()
        .filter(|p| nodio_core::images::is_image_path(p))
        .map(|p| fs_ops::resolve(&ws.root, p))
        .collect::<Res<_>>()?;
    fs_ops::trash_paths(&abs)?;
    ws.rescan();
    Ok(())
}

/// A patch covering the changed lines between two texts (common prefix / suffix kept).
pub fn diff_patch(old: &str, new: &str) -> Option<Patch> {
    if old == new {
        return None;
    }
    let a: Vec<&str> = old.split('\n').collect();
    let b: Vec<&str> = new.split('\n').collect();
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let max_suf = a.len().min(b.len()) - pre;
    let suf = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(max_suf)
        .take_while(|(x, y)| x == y)
        .count();
    Some(Patch {
        from_line: pre,
        to_line: a.len() - suf,
        lines: b[pre..b.len() - suf]
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
    })
}

#[tauri::command]
pub async fn download_remote_images(
    state: State<'_, AppState>,
    path: String,
    text: String,
) -> Res<Option<Patch>> {
    let ws = state.ws()?;
    let refs = nodio_core::images::image_refs(&text);
    let mut new = text.clone();
    let mut count = 0;
    for r in refs.iter().rev() {
        if !(r.dest.starts_with("http://") || r.dest.starts_with("https://")) {
            continue;
        }
        let url = r.dest.clone();
        let fetched = tauri::async_runtime::spawn_blocking(move || crate::update::download(&url))
            .await
            .map_err(|e| e.to_string())?;
        let Ok((bytes, ext)) = fetched else { continue };
        if let Ok(rel) = fs_ops::import_image_bytes(&ws.root, &path, &bytes, &ext) {
            new.replace_range(r.range.clone(), &rel);
            count += 1;
        }
    }
    if count > 0 {
        ws.rescan();
    }
    Ok(diff_patch(&text, &new))
}

// ───────────────────────────── rendering & sheets ─────────────────────────────

fn render_opts<'a>(cfg: &Config, path: &'a str) -> RenderOptions<'a> {
    RenderOptions {
        locale: cfg.sheets.locale(),
        inline_formulas: cfg.sheets.inline_formulas,
        note_path: path,
        images: ImageMode::Protocol,
        groups: &[],
    }
}

#[tauri::command]
pub async fn render_note(
    state: State<'_, AppState>,
    text: String,
    path: String,
    groups: Option<Vec<(String, String)>>,
) -> Res<nodio_core::Rendered> {
    let cfg = state.config();
    let ws = state.ws()?;
    tauri::async_runtime::spawn_blocking(move || {
        let groups = groups.unwrap_or_default();
        let opts = RenderOptions {
            groups: &groups,
            ..render_opts(&cfg, &path)
        };
        let mut r = nodio_core::render(&text, &opts);
        if let Ok(idx) = ws.index.read() {
            r.backlinks = idx.backlinks(&path);
            if !r.large {
                r.links = idx.linked_notes(&path, &text);
            }
        }
        r
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn toggle_task(text: String, line: usize) -> Option<Patch> {
    nodio_core::tasks::toggle(&text, line)
}

#[tauri::command]
pub fn toggle_task_on_disk(
    state: State<AppState>,
    path: String,
    line: usize,
    expected: String,
) -> Res<()> {
    let ws = state.ws()?;
    let text = ws.read_note(&path)?;
    let patch = nodio_core::tasks::toggle_checked(&text, line, &expected)
        .ok_or("The task changed in the meantime — not toggled")?;
    ws.write_note(&path, &nodio_core::patch::apply(&text, &patch), false)
}

#[tauri::command]
pub fn table_action(
    state: State<AppState>,
    text: String,
    table: usize,
    action: TableAction,
) -> Option<Patch> {
    tables::table_action(&text, table, &action, &state.config().sheets.locale())
}

#[tauri::command]
pub fn format_tables(text: String, skip_line: Option<usize>) -> Vec<Patch> {
    tables::format_tables(&text, skip_line)
}

#[derive(Serialize)]
pub struct FormulaResult {
    display: String,
    error: Option<String>,
}

#[tauri::command]
pub fn eval_formula(
    state: State<AppState>,
    text: String,
    table: Option<usize>,
    row: Option<usize>,
    formula: String,
) -> FormulaResult {
    let sheets = Sheets::analyze(&text, &state.config().sheets.locale());
    match sheets.workbook.eval_formula(&formula, table, row) {
        nodio_sheet::Value::Error(e) => FormulaResult {
            display: e.kind.code().to_string(),
            error: Some(e.message),
        },
        _ => FormulaResult {
            display: sheets.workbook.eval_formula_display(&formula, table, row),
            error: None,
        },
    }
}

#[tauri::command]
pub fn functions() -> Vec<nodio_sheet::FunctionInfo> {
    nodio_sheet::functions().to_vec()
}

#[tauri::command]
pub fn table_csv(state: State<AppState>, text: String, table: usize) -> Res<String> {
    let sheets = Sheets::analyze(&text, &state.config().sheets.locale());
    sheets
        .tables
        .get(table)
        .map(tables::table_csv)
        .ok_or_else(|| "no such table".into())
}

#[tauri::command]
pub fn table_markdown(state: State<AppState>, text: String, table: usize) -> Res<String> {
    let sheets = Sheets::analyze(&text, &state.config().sheets.locale());
    match (sheets.blocks.get(table), sheets.tables.get(table)) {
        (Some(b), Some(t)) => Ok(tables::table_markdown(b, t)),
        _ => Err("no such table".into()),
    }
}

// ───────────────────────────── search, home, tasks, git ─────────────────────────────

#[tauri::command]
pub fn search(
    state: State<AppState>,
    query: String,
    open_path: Option<String>,
    open_text: Option<String>,
) -> Res<Vec<nodio_core::index::SearchResult>> {
    let ws = state.ws()?;
    let idx = ws.index.read().map_err(|e| e.to_string())?;
    let open = match (&open_path, &open_text) {
        (Some(p), Some(t)) => Some((p.as_str(), t.as_str())),
        _ => None,
    };
    Ok(idx.search(&query, open, 200))
}

#[tauri::command]
pub fn list_tasks(
    state: State<AppState>,
    status: TaskFilter,
) -> Res<Vec<nodio_core::index::TaskItem>> {
    let ws = state.ws()?;
    let templates = templates_prefix(&state.config());
    let idx = ws.index.read().map_err(|e| e.to_string())?;
    let mut tasks = idx.tasks(status, None);
    tasks.retain(|t| !in_templates(templates.as_deref(), &t.path));
    Ok(tasks)
}

/// `Templates/`: the templates folder as a path prefix (`None`: templates at the root).
fn templates_prefix(cfg: &Config) -> Option<String> {
    let f = config::NotesCfg::folder(&cfg.notes.templates_folder);
    (!f.is_empty()).then(|| format!("{f}/"))
}

/// Whether a note is a template: its checkboxes are not tasks (SPEC §4.8).
fn in_templates(prefix: Option<&str>, path: &str) -> bool {
    prefix.is_some_and(|p| {
        path.get(..p.len())
            .is_some_and(|h| nodio_core::links::same_path(h, p))
    })
}

#[tauri::command]
pub async fn git_status(state: State<'_, AppState>) -> Res<Option<crate::git::GitInfo>> {
    let ws = state.ws()?;
    tauri::async_runtime::spawn_blocking(move || crate::git::status(&ws.root))
        .await
        .map_err(|e| e.to_string())
}

/// Per-file git status for the sidebar tree colors (`None`: not in a repository).
#[tauri::command]
pub async fn git_files(state: State<'_, AppState>) -> Res<Option<crate::git_files::GitFiles>> {
    let ws = state.ws()?;
    tauri::async_runtime::spawn_blocking(move || crate::git_files::status(&ws.root))
        .await
        .map_err(|e| e.to_string())
}

/// The commits that changed a note, newest first (SPEC §5.14).
#[tauri::command]
pub async fn note_history(
    state: State<'_, AppState>,
    path: String,
) -> Res<Vec<crate::git_history::NoteCommit>> {
    let ws = state.ws()?;
    tauri::async_runtime::spawn_blocking(move || crate::git_history::log(&ws.root, &path))
        .await
        .map_err(|e| e.to_string())?
}

/// A note's text as of a commit from `note_history`.
#[tauri::command]
pub async fn note_version(state: State<'_, AppState>, path: String, hash: String) -> Res<String> {
    let ws = state.ws()?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::git_history::version(&ws.root, &path, &hash)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// What Git Sync would commit and where it would push (SPEC §4.5).
#[tauri::command]
pub async fn git_sync_plan(state: State<'_, AppState>) -> Res<crate::git_sync::SyncPlan> {
    let ws = state.ws()?;
    tauri::async_runtime::spawn_blocking(move || crate::git_sync::plan(&ws.root))
        .await
        .map_err(|e| e.to_string())?
}

/// Commits the workspace's changes with `message` and pushes (SPEC §4.5).
#[tauri::command]
pub async fn git_sync(
    app: AppHandle,
    state: State<'_, AppState>,
    message: String,
) -> Res<crate::git_sync::SyncResult> {
    let ws = state.ws()?;
    let root = ws.root.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || crate::git_sync::run(&root, &message))
            .await
            .map_err(|e| e.to_string())?;
    let _ = app.emit("git://changed", crate::git::status(&ws.root));
    result
}

/// Discards every uncommitted change of the repository: `git reset --hard` (SPEC §4.5), after
/// the user confirmed it.
#[tauri::command]
pub async fn git_discard(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    let ws = state.ws()?;
    let root = ws.root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || crate::git_sync::discard(&root))
        .await
        .map_err(|e| e.to_string())?;
    let _ = app.emit("git://changed", crate::git::status(&ws.root));
    result
}

#[derive(Serialize)]
pub struct ActivityDay {
    date: String,
    count: usize,
    notes: Vec<String>,
}

#[derive(Serialize)]
pub struct FolderCount {
    name: String,
    count: usize,
}

#[derive(Serialize)]
pub struct HomeData {
    name: String,
    notes: usize,
    folders: usize,
    words: usize,
    images: usize,
    tables: usize,
    charts: usize,
    reading_minutes: usize,
    recent: Vec<NoteMeta>,
    pinned: Vec<NoteMeta>,
    tasks_open: usize,
    tasks_done: usize,
    tasks: Vec<nodio_core::index::TaskItem>,
    activity: Vec<ActivityDay>,
    folders_chart: Vec<FolderCount>,
    git: Option<crate::git::GitInfo>,
    daily: DailyInfo,
}

/// The Daily Note widget (SPEC §7.1): today's daily note, when it exists, and the one before it.
#[derive(Serialize)]
pub struct DailyInfo {
    /// Today, `YYYY-MM-DD`.
    date: String,
    /// Today's note, when it exists.
    note: Option<NoteMeta>,
    /// Its tasks: open first, then done.
    tasks: Vec<nodio_core::index::TaskItem>,
    /// The latest daily note before today.
    previous: Option<NoteMeta>,
}

#[tauri::command]
pub async fn home_data(state: State<'_, AppState>) -> Res<HomeData> {
    let ws = state.ws()?;
    let cfg = state.config();
    let templates = templates_prefix(&cfg);
    let daily = config::NotesCfg::folder(&cfg.notes.daily_folder);
    tauri::async_runtime::spawn_blocking(move || compute_home(&ws, templates.as_deref(), &daily))
        .await
        .map_err(|e| e.to_string())
}

/// Today's daily note and the latest one before it among `paths` (SPEC §4.8: `<folder>/<date>.md`,
/// matched case-insensitively), as workspace paths.
fn daily_notes<'a>(
    paths: impl Iterator<Item = &'a str>,
    folder: &str,
    today: &str,
) -> (Option<&'a str>, Option<&'a str>) {
    let (mut current, mut previous) = (None, None::<(&str, &str)>);
    for p in paths {
        let (dir, name) = p.rsplit_once('/').unwrap_or(("", p));
        let Some(date) = name
            .get(..name.len().saturating_sub(3))
            .filter(|_| name.to_ascii_lowercase().ends_with(".md"))
        else {
            continue;
        };
        if !nodio_core::links::same_path(dir, folder) || !nodio_core::templates::is_date(date) {
            continue;
        }
        if date == today {
            current = Some(p);
        } else if date < today && previous.is_none_or(|(d, _)| date > d) {
            previous = Some((date, p));
        }
    }
    (current, previous.map(|(_, p)| p))
}

fn compute_home(
    ws: &workspace::Workspace,
    templates: Option<&str>,
    daily_folder: &str,
) -> HomeData {
    use chrono::{Duration, Local, NaiveDate, TimeZone};
    let git = crate::git::status(&ws.root);
    let today = Local::now().date_naive();
    let today_iso = today.format("%Y-%m-%d").to_string();
    let first = today - Duration::days(111);
    let since_ms = Local
        .from_local_datetime(&first.and_hms_opt(0, 0, 0).unwrap_or_default())
        .single()
        .map_or(0, |d| d.timestamp_millis());
    let commits = if git.is_some() {
        crate::git::md_commit_dates(&ws.root, since_ms)
    } else {
        Vec::new()
    };
    let pinned_paths = ws
        .state
        .lock()
        .map(|s| s.pinned.clone())
        .unwrap_or_default();
    let Ok(idx) = ws.index.read() else {
        return HomeData {
            name: ws.name.clone(),
            notes: 0,
            folders: 0,
            words: 0,
            images: 0,
            tables: 0,
            charts: 0,
            reading_minutes: 0,
            recent: Vec::new(),
            pinned: Vec::new(),
            tasks_open: 0,
            tasks_done: 0,
            tasks: Vec::new(),
            activity: Vec::new(),
            folders_chart: Vec::new(),
            git,
            daily: DailyInfo {
                date: today_iso,
                note: None,
                tasks: Vec::new(),
                previous: None,
            },
        };
    };
    let notes: Vec<&NoteEntry> = idx.notes.values().collect();
    let words: usize = notes.iter().map(|n| n.words).sum();
    let mut recent: Vec<&NoteEntry> = notes.clone();
    recent.sort_by_key(|a| std::cmp::Reverse(a.modified));
    let mut all_tasks = idx.tasks(TaskFilter::All, None);
    all_tasks.retain(|t| !in_templates(templates, &t.path));
    let tasks_open = all_tasks.iter().filter(|t| !t.checked).count();
    let (daily_path, previous_daily) = daily_notes(
        idx.notes.keys().map(String::as_str),
        daily_folder,
        &today_iso,
    );
    let mut daily_tasks: Vec<nodio_core::index::TaskItem> = all_tasks
        .iter()
        .filter(|t| Some(t.path.as_str()) == daily_path)
        .cloned()
        .collect();
    daily_tasks.sort_by_key(|t| (t.checked, t.line));
    let daily = DailyInfo {
        date: today_iso,
        note: daily_path.and_then(|p| idx.notes.get(p)).map(note_meta),
        tasks: daily_tasks,
        previous: previous_daily.and_then(|p| idx.notes.get(p)).map(note_meta),
    };
    let day_of = |ms: i64| {
        Local
            .timestamp_millis_opt(ms)
            .single()
            .map(|d| d.date_naive())
    };
    let mut days: BTreeMap<NaiveDate, Vec<String>> = BTreeMap::new();
    for n in &notes {
        if let Some(d) = day_of(n.modified).filter(|d| *d >= first) {
            days.entry(d).or_default().push(n.path.clone());
        }
    }
    for (ms, paths) in commits {
        if let Some(d) = day_of(ms).filter(|d| *d >= first) {
            let e = days.entry(d).or_default();
            for p in paths {
                if !e.contains(&p) {
                    e.push(p);
                }
            }
        }
    }
    let activity = (0..112)
        .map(|i| {
            let d = first + Duration::days(i);
            let notes = days.remove(&d).unwrap_or_default();
            ActivityDay {
                date: d.format("%Y-%m-%d").to_string(),
                count: notes.len(),
                notes,
            }
        })
        .collect();
    let mut by_folder: HashMap<String, usize> = HashMap::new();
    for n in &notes {
        let top = n.path.split_once('/').map_or("", |(f, _)| f).to_string();
        *by_folder.entry(top).or_default() += 1;
    }
    let mut folders_chart: Vec<FolderCount> = by_folder
        .into_iter()
        .map(|(name, count)| FolderCount {
            name: if name.is_empty() { "/".into() } else { name },
            count,
        })
        .collect();
    folders_chart.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    HomeData {
        name: ws.name.clone(),
        notes: notes.len(),
        folders: idx.folders.len(),
        words,
        images: idx.image_files.len(),
        tables: notes.iter().map(|n| n.tables).sum(),
        charts: notes.iter().map(|n| n.charts).sum(),
        reading_minutes: words.div_ceil(200),
        recent: recent.iter().take(8).map(|n| note_meta(n)).collect(),
        pinned: pinned_paths
            .iter()
            .filter_map(|p| idx.notes.get(p))
            .map(note_meta)
            .collect(),
        tasks_open,
        tasks_done: all_tasks.len() - tasks_open,
        tasks: all_tasks
            .into_iter()
            .filter(|t| !t.checked)
            .take(10)
            .collect(),
        activity,
        folders_chart,
        git,
        daily,
    }
}

// ───────────────────────────── themes ─────────────────────────────

#[derive(Serialize)]
pub struct Theme {
    name: String,
    light: Option<HashMap<String, String>>,
    dark: Option<HashMap<String, String>>,
}

#[tauri::command]
pub fn list_themes() -> Res<Vec<String>> {
    let mut v = vec!["nodio".to_string()];
    v.extend(crate::themes::list()?);
    Ok(v)
}

/// The built-in `nodio` palette (SPEC §10).
pub fn builtin_theme() -> (HashMap<String, String>, HashMap<String, String>) {
    let light = [
        ("bg", "#FFFFFF"),
        ("bg-sidebar", "#F7F7F8"),
        ("bg-elevated", "#FFFFFF"),
        ("text", "#1D1D1F"),
        ("text-muted", "#8A8A8E"),
        ("border", "#E6E6E8"),
        ("accent", "#0891B2"),
        ("selection", "#0891B233"),
        ("caret", "#0891B2"),
        ("hl-keyword", "#7C3AED"),
        ("hl-string", "#15803D"),
        ("hl-number", "#B45309"),
        ("hl-title", "#1D1D1F"),
        ("hl-comment", "#8A8A8E"),
        ("positive", "#15803D"),
        ("negative", "#DC2626"),
        ("warning", "#B45309"),
        ("chart-1", "#0E7490"),
        ("chart-2", "#4F46E5"),
        ("chart-3", "#B45309"),
        ("chart-4", "#BE185D"),
        ("chart-5", "#047857"),
        ("chart-6", "#7C3AED"),
        ("chart-7", "#C2410C"),
        ("chart-8", "#475569"),
        ("git-added", "#1A8A3A"),
        ("git-modified", "#1F6FD1"),
        ("git-conflict", "#D1242F"),
    ];
    let dark = [
        ("bg", "#161618"),
        ("bg-sidebar", "#1C1C1F"),
        ("bg-elevated", "#232326"),
        ("text", "#EDEDEF"),
        ("text-muted", "#8A8A8F"),
        ("border", "#2A2A2E"),
        ("accent", "#22D3EE"),
        ("selection", "#22D3EE33"),
        ("caret", "#22D3EE"),
        ("hl-keyword", "#C4B5FD"),
        ("hl-string", "#86EFAC"),
        ("hl-number", "#FCD34D"),
        ("hl-title", "#EDEDEF"),
        ("hl-comment", "#8A8A8F"),
        ("positive", "#4ADE80"),
        ("negative", "#F87171"),
        ("warning", "#FBBF24"),
        ("chart-1", "#22D3EE"),
        ("chart-2", "#818CF8"),
        ("chart-3", "#FBBF24"),
        ("chart-4", "#FB7185"),
        ("chart-5", "#34D399"),
        ("chart-6", "#A78BFA"),
        ("chart-7", "#FB923C"),
        ("chart-8", "#94A3B8"),
        ("git-added", "#5FD97A"),
        ("git-modified", "#5EA8FF"),
        ("git-conflict", "#FF5A5F"),
    ];
    let m = |a: &[(&str, &str)]| {
        a.iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    };
    (m(&light), m(&dark))
}

#[tauri::command]
pub fn get_theme(name: String) -> Res<Theme> {
    if name == "nodio" {
        let (light, dark) = builtin_theme();
        return Ok(Theme {
            name,
            light: Some(light),
            dark: Some(dark),
        });
    }
    let t = crate::themes::load(&name)?;
    let opt = |m: HashMap<String, String>| (!m.is_empty()).then_some(m);
    Ok(Theme {
        name,
        light: opt(t.light),
        dark: opt(t.dark),
    })
}

// ───────────────────────────── export ─────────────────────────────

#[tauri::command]
pub fn export_html_string(state: State<AppState>, text: String, path: String) -> Res<String> {
    let ws = state.ws()?;
    Ok(crate::export::html_document(
        &ws.root,
        &state.config(),
        &text,
        &path,
    ))
}

#[tauri::command]
pub fn export_html(state: State<AppState>, text: String, path: String, dest: String) -> Res<()> {
    let html = export_html_string(state, text, path)?;
    fs_ops::write_atomic(std::path::Path::new(&dest), html.as_bytes()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn print_html(app: AppHandle, html: String) -> Res<()> {
    let _ = html;
    let window = app.get_webview_window("main").ok_or("no window")?;
    crate::export::print(&window)
}

#[tauri::command]
pub fn export_csv(state: State<AppState>, text: String, table: usize, dest: String) -> Res<()> {
    let csv = table_csv(state, text, table)?;
    fs_ops::write_atomic(std::path::Path::new(&dest), csv.as_bytes()).map_err(|e| e.to_string())
}

// ───────────────────────────── system ─────────────────────────────

/// Shows or hides the traffic lights, along with the title bar in zen mode.
#[tauri::command]
pub fn set_traffic_lights(window: tauri::WebviewWindow, visible: bool) {
    crate::chrome::set_traffic_lights_visible(&window, visible);
}

#[tauri::command]
pub fn reveal_in_finder(state: State<AppState>, path: String) -> Res<()> {
    let ws = state.ws()?;
    let p = fs_ops::resolve(&ws.root, &path)?;
    std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(p)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn open_with_default_app(state: State<AppState>, path: String) -> Res<()> {
    let ws = state.ws()?;
    let p = fs_ops::resolve(&ws.root, &path)?;
    std::process::Command::new("/usr/bin/open")
        .arg(p)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The sibling text editor, found by its bundle id wherever it is installed.
const KAYET_BUNDLE_ID: &str = "com.github.pwittchen.kayet";

#[tauri::command]
pub fn kayet_installed() -> bool {
    app_installed(KAYET_BUNDLE_ID)
}

/// Whether macOS (Launch Services) knows an app with this bundle id.
#[cfg(target_os = "macos")]
fn app_installed(bundle_id: &str) -> bool {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;
    NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))
        .is_some()
}

#[cfg(not(target_os = "macos"))]
fn app_installed(_bundle_id: &str) -> bool {
    false
}

#[tauri::command]
pub async fn open_in_kayet(state: State<'_, AppState>, path: String) -> Res<()> {
    let ws = state.ws()?;
    let p = fs_ops::resolve(&ws.root, &path)?;
    // Waits for `open`, which fails when the app or the note is gone.
    let status = tauri::async_runtime::spawn_blocking(move || {
        std::process::Command::new("/usr/bin/open")
            .args(["-b", KAYET_BUNDLE_ID])
            .arg(p)
            .status()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("Couldn't open the note in kayet".into())
    }
}

#[tauri::command]
pub fn open_url(url: String) -> Res<()> {
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")) {
        return Err("only web links can be opened".into());
    }
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn absolute_path(state: State<AppState>, path: String) -> Res<String> {
    let ws = state.ws()?;
    Ok(fs_ops::resolve(&ws.root, &path)?.display().to_string())
}

#[tauri::command]
pub fn read_config_text() -> Res<String> {
    std::fs::read_to_string(config::config_path()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn write_config_text(app: AppHandle, state: State<AppState>, text: String) -> Res<Config> {
    let parsed = config::parse(&text).map_err(|e| format!("config.toml: {}", e.message()))?;
    fs_ops::write_atomic(&config::config_path(), text.as_bytes()).map_err(|e| e.to_string())?;
    // Workspace changes made in the file take effect.
    let old = state.config();
    let new_ws = parsed.workspace.path.clone();
    state.update_config(|c| c.workspace = parsed.workspace.clone());
    let cfg = apply_config(&app, &state, parsed);
    if new_ws != old.workspace.path && !new_ws.is_empty() {
        let _ = state.open_workspace(&app, &config::expand_tilde(&new_ws));
    }
    Ok(cfg)
}

// ───────────────────────────── transcription (SPEC §4.9) ─────────────────────────────

#[tauri::command]
pub fn transcription_status(state: State<AppState>) -> crate::transcribe::Status {
    state.transcribe.status()
}

#[tauri::command]
pub fn transcription_start(
    app: AppHandle,
    state: State<AppState>,
) -> Res<crate::transcribe::Status> {
    state.transcribe.start(&app)
}

#[tauri::command]
pub fn transcription_stop(app: AppHandle, state: State<AppState>) -> crate::transcribe::Status {
    state.transcribe.stop(&app)
}

#[tauri::command]
pub fn transcription_model(state: State<AppState>) -> crate::transcribe::model::ModelStatus {
    state.transcribe.model_status()
}

#[tauri::command]
pub fn transcription_download_model(
    app: AppHandle,
    state: State<AppState>,
) -> crate::transcribe::model::ModelStatus {
    state.transcribe.download_model(&app)
}

#[tauri::command]
pub fn transcription_cancel_download(state: State<AppState>) {
    state.transcribe.cancel_download();
}

#[tauri::command]
pub fn transcription_remove_model(
    app: AppHandle,
    state: State<AppState>,
) -> Res<crate::transcribe::model::ModelStatus> {
    state.transcribe.remove_model(&app)
}

/// Brings nodio's window to the front (the floating recorder's time).
#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    crate::control::bring_to_front(&app);
}

/// Microphone access as macOS reports it (system audio has no status to read).
#[tauri::command]
pub fn transcription_permissions() -> crate::transcribe::permissions::Permissions {
    crate::transcribe::permissions::status()
}

/// Asks macOS for access to `source` (`microphone` / `system_audio`), showing its prompt the
/// first time, so nodio appears in Privacy & Security; resolves once the user has answered.
#[tauri::command]
pub async fn transcription_request_permission(
    state: State<'_, AppState>,
    source: String,
) -> Res<crate::transcribe::permissions::Permissions> {
    if state.transcribe.is_active() {
        return Err("stop the recording first".into());
    }
    tauri::async_runtime::spawn_blocking(move || crate::transcribe::permissions::request(&source))
        .await
        .map_err(|e| e.to_string())?
}

/// Opens the System Settings pane where recording is allowed (`microphone` / `system_audio`).
#[tauri::command]
pub fn open_privacy_settings(pane: String) -> Res<()> {
    let url = crate::transcribe::privacy_settings_url(&pane).ok_or("unknown settings pane")?;
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn mcp_set_enabled(
    app: AppHandle,
    state: State<AppState>,
    enabled: bool,
) -> crate::mcp::McpStatus {
    state.mcp.set_enabled(&app, enabled)
}

#[tauri::command]
pub fn mcp_status(app: AppHandle, state: State<AppState>) -> crate::mcp::McpStatus {
    state.mcp.status(&app)
}

#[tauri::command]
pub fn mcp_regenerate_token(app: AppHandle, state: State<AppState>) -> crate::mcp::McpStatus {
    state.mcp.regenerate_token(&app)
}

#[tauri::command]
pub fn mcp_client_config(app: AppHandle, state: State<AppState>, kind: String) -> Res<String> {
    state.mcp.client_config(&app, &kind)
}

/// Manual check (Check for Updates…); background checks emit `update://checked` instead.
#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Res<crate::update::Checked> {
    tauri::async_runtime::spawn_blocking(move || crate::update::check(&app))
        .await
        .map_err(|e| e.to_string())?
}

/// Current weather where the Mac appears to be, for the Weather widget.
#[tauri::command]
pub async fn weather() -> Res<crate::weather::Weather> {
    tauri::async_runtime::spawn_blocking(crate::weather::current)
        .await
        .map_err(|e| e.to_string())?
}

/// Installs the release the last check found in place of the running app.
#[tauri::command]
pub async fn install_update() -> Res<crate::update::InstallOutcome> {
    tauri::async_runtime::spawn_blocking(crate::update::install)
        .await
        .map_err(|e| e.to_string())?
}

/// Restarts into the update just installed (the UI has saved the open note).
#[tauri::command]
pub fn restart_app(app: AppHandle, state: State<AppState>) {
    state.save_config();
    crate::update::relaunch(&app);
}

/// The window's close button hides the window instead of quitting (SPEC §5.13); the Dock icon,
/// a menu command or `nodio open` bring it back, `⌘Q` quits. A full-screen window leaves full
/// screen first, so no empty Space is left behind.
#[tauri::command]
pub fn hide_window(window: tauri::WebviewWindow, state: State<AppState>) {
    state.save_config();
    if !window.is_fullscreen().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    let _ = window.set_fullscreen(false);
    std::thread::spawn(move || {
        // The exit animation takes about half a second; hide once it has finished.
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if !window.is_fullscreen().unwrap_or(false) {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
        let _ = window.hide();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_notes_finds_today_and_the_one_before() {
        let paths = [
            "Daily/2026-12-10.md",
            "daily/2026-12-12.MD",
            "Daily/2026-12-14.md",
            "Daily/2026-12-15.md",
            "Daily/Notes.md",
            "Other/2026-12-13.md",
            "Daily/sub/2026-12-13.md",
        ];
        let found = daily_notes(paths.into_iter(), "Daily", "2026-12-14");
        assert_eq!(
            found,
            (Some("Daily/2026-12-14.md"), Some("daily/2026-12-12.MD"))
        );
        assert_eq!(
            daily_notes(paths.into_iter(), "Daily", "2026-12-11"),
            (None, Some("Daily/2026-12-10.md"))
        );
        assert_eq!(
            daily_notes(
                ["2026-12-14.md", "Daily/2026-12-13.md"].into_iter(),
                "",
                "2026-12-14"
            ),
            (Some("2026-12-14.md"), None)
        );
    }

    #[test]
    fn diff_patches() {
        assert_eq!(
            diff_patch("a\nb\nc", "a\nB\nc"),
            Some(Patch {
                from_line: 1,
                to_line: 2,
                lines: vec!["B".into()]
            })
        );
        assert_eq!(
            diff_patch("a\nc", "a\nb\nc"),
            Some(Patch {
                from_line: 1,
                to_line: 1,
                lines: vec!["b".into()]
            })
        );
        assert_eq!(diff_patch("a", "a"), None);
        let (old, new) = ("x\ny\ny\nz", "x\ny\nz");
        assert_eq!(
            nodio_core::patch::apply(old, &diff_patch(old, new).unwrap()),
            new
        );
    }
}
