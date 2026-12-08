//! The open workspace: root folder, index, per-workspace state and the file watcher
//! (SPEC §4.1, §11.2, §11.4). Shared by the Tauri commands and the MCP server.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use notify::RecursiveMode;
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use nodio_core::index::{Index, NoteEntry, is_hidden_name, is_note_path};

use crate::config::{self, WorkspaceState};
use crate::fs_ops;

pub struct Workspace {
    pub root: PathBuf,
    pub name: String,
    pub index: RwLock<Index>,
    pub state: Mutex<WorkspaceState>,
    /// Hashes of the texts the UI saved last, per note: watcher events for those writes are
    /// not reported back as external changes.
    own_writes: Mutex<HashMap<String, u64>>,
    watcher: Mutex<Option<Debouncer<notify::RecommendedWatcher, RecommendedCache>>>,
    git_pending: Mutex<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FsChanged {
    pub paths: Vec<String>,
    pub structure: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceInfo {
    pub path: String,
    pub name: String,
}

fn text_hash(text: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

impl Workspace {
    /// Opens a workspace: loads the cached index (validated against mtimes) and its state.
    pub fn open(root: &Path) -> Result<Arc<Workspace>, String> {
        if !root.is_dir() {
            return Err(format!("{} is not a folder", root.display()));
        }
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let is_default = default_dir().canonicalize().is_ok_and(|d| d == root);
        let name = if is_default {
            "nodio".to_string()
        } else {
            root.file_name().map_or_else(
                || root.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        };
        let cache = config::cache_dir(&root).join("index.json");
        let index = Index::build(&root, Index::load(&cache));
        let _ = index.save(&cache);
        let state = config::load_state(&root);
        Ok(Arc::new(Workspace {
            root,
            name,
            index: RwLock::new(index),
            state: Mutex::new(state),
            own_writes: Mutex::new(HashMap::new()),
            watcher: Mutex::new(None),
            git_pending: Mutex::new(false),
        }))
    }

    pub fn info(&self) -> WorkspaceInfo {
        WorkspaceInfo {
            path: self.root.display().to_string(),
            name: self.name.clone(),
        }
    }

    pub fn save_index(&self) {
        let cache = config::cache_dir(&self.root).join("index.json");
        if let Ok(idx) = self.index.read() {
            let _ = idx.save(&cache);
        }
    }

    pub fn save_state(&self) {
        if let Ok(s) = self.state.lock() {
            let _ = config::save_state(&self.root, &s);
        }
    }

    pub fn read_note(&self, rel: &str) -> Result<String, String> {
        fs_ops::read_note(&self.root, rel)
    }

    /// Saves a note. `from_ui`: the UI's own save, not reported back as an external change.
    pub fn write_note(&self, rel: &str, text: &str, from_ui: bool) -> Result<(), String> {
        if from_ui {
            self.own_writes
                .lock()
                .map_err(|e| e.to_string())?
                .insert(rel.to_string(), text_hash(text));
        }
        fs_ops::write_note(&self.root, rel, text)?;
        self.update_note(rel);
        Ok(())
    }

    pub fn update_note(&self, rel: &str) {
        if let Ok(mut idx) = self.index.write() {
            idx.update_note(&self.root, rel);
        }
    }

    pub fn rescan(&self) {
        if let Ok(mut idx) = self.index.write() {
            idx.rescan(&self.root);
        }
    }

    pub fn note(&self, rel: &str) -> Option<NoteEntry> {
        self.index.read().ok()?.notes.get(rel).cloned()
    }

    /// After `old` (a note or a folder) was renamed or moved to `new` — and the index rescanned —
    /// rewrites the links to it in other notes, and the links of the notes that moved to the
    /// notes that didn't (SPEC §4.2). Only the destinations change. Returns the notes written.
    pub fn relink(&self, old: &str, new: &str) -> Vec<String> {
        use nodio_core::links;
        if old == new {
            return Vec::new();
        }
        let moved = |p: &str| links::moved_path(p, old, new);
        let candidates: Vec<(String, String)> = match self.index.read() {
            Ok(idx) => idx
                .notes
                .values()
                .filter_map(|n| {
                    let before = links::path_before(&n.path, old, new);
                    (before != n.path || n.links.iter().any(|l| moved(l).is_some()))
                        .then(|| (before, n.path.clone()))
                })
                .collect(),
            Err(_) => return Vec::new(),
        };
        let mut written = Vec::new();
        for (before, path) in candidates {
            let Ok(text) = self.read_note(&path) else {
                continue;
            };
            let new_text = links::rewrite(&text, &before, &path, &moved);
            if new_text != text && self.write_note(&path, &new_text, false).is_ok() {
                written.push(path);
            }
        }
        written
    }

    /// Whether any note other than `except` references the image.
    pub fn image_referenced_by_others(&self, image: &str, except: &str) -> bool {
        self.index.read().is_ok_and(|idx| {
            idx.notes
                .values()
                .any(|n| n.path != except && n.images.iter().any(|i| i == image))
        })
    }

    /// Starts watching the workspace; emits `fs://changed`, `index://updated`, `git://changed`.
    pub fn watch(self: &Arc<Self>, app: &AppHandle) {
        let ws = Arc::downgrade(self);
        let app2 = app.clone();
        let debouncer = new_debouncer(
            Duration::from_millis(150),
            None,
            move |res: DebounceEventResult| {
                let Some(ws) = ws.upgrade() else { return };
                let Ok(events) = res else { return };
                ws.handle_events(
                    &app2,
                    events.into_iter().flat_map(|e| e.event.paths).collect(),
                );
            },
        );
        if let Ok(mut d) = debouncer
            && d.watch(&self.root, RecursiveMode::Recursive).is_ok()
            && let Ok(mut w) = self.watcher.lock()
        {
            *w = Some(d);
        }
    }

    pub fn unwatch(&self) {
        if let Ok(mut w) = self.watcher.lock() {
            *w = None;
        }
    }

    fn handle_events(self: &Arc<Self>, app: &AppHandle, paths: Vec<PathBuf>) {
        let mut changed = Vec::new();
        // Every note that changed, including the UI's own saves (for MCP resource updates).
        let mut touched = Vec::new();
        let mut structure = false;
        let mut git = false;
        let mut seen = std::collections::HashSet::new();
        for p in paths {
            if !seen.insert(p.clone()) {
                continue;
            }
            let Ok(rel) = p.strip_prefix(&self.root) else {
                continue;
            };
            let parts: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            if parts.first().is_some_and(|f| f == ".git") {
                git = true;
                continue;
            }
            // Temp files of atomic writes.
            if parts.last().is_some_and(|l| {
                l.starts_with('.')
                    && Path::new(l)
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("tmp"))
            }) {
                continue;
            }
            let in_img = parts.iter().any(|c| c == ".img");
            if parts.iter().any(|c| is_hidden_name(c) && c != ".img") {
                continue;
            }
            git = true;
            if in_img {
                structure = true;
                continue;
            }
            let rel_s = parts.join("/");
            if is_note_path(&p) {
                let existed = self
                    .index
                    .read()
                    .is_ok_and(|i| i.notes.contains_key(&rel_s));
                if p.is_file() != existed {
                    structure = true;
                }
                self.update_note(&rel_s);
                touched.push(rel_s.clone());
                // Skip the echo of our own save.
                let own = self
                    .own_writes
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&rel_s).copied());
                if let Some(h) = own
                    && fs_ops::read_note(&self.root, &rel_s).is_ok_and(|t| text_hash(&t) == h)
                {
                    continue;
                }
                changed.push(rel_s);
            } else if p.is_dir() || !p.exists() || rel.extension().is_none() {
                structure = true;
            } else {
                // Other files only matter for the tree when shown.
                structure = true;
            }
        }
        if structure {
            self.rescan();
        }
        if structure || !touched.is_empty() {
            app.state::<crate::state::AppState>()
                .mcp
                .notes_changed(&touched, structure);
        }
        if structure || !changed.is_empty() {
            let _ = app.emit(
                "fs://changed",
                FsChanged {
                    paths: changed,
                    structure,
                },
            );
            let _ = app.emit("index://updated", ());
            self.save_index_later();
        }
        if git {
            self.refresh_git_later(app);
        }
    }

    fn save_index_later(self: &Arc<Self>) {
        let ws = Arc::downgrade(self);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            if let Some(ws) = ws.upgrade() {
                ws.save_index();
            }
        });
    }

    /// Git status refresh, debounced 2s (SPEC §4.5).
    pub fn refresh_git_later(self: &Arc<Self>, app: &AppHandle) {
        {
            let Ok(mut pending) = self.git_pending.lock() else {
                return;
            };
            if *pending {
                return;
            }
            *pending = true;
        }
        let ws = Arc::downgrade(self);
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            let Some(ws) = ws.upgrade() else { return };
            if let Ok(mut p) = ws.git_pending.lock() {
                *p = false;
            }
            let _ = app.emit("git://changed", crate::git::status(&ws.root));
        });
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeNode {
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub title: String,
    pub modified: i64,
    pub children: Vec<TreeNode>,
}

fn mtime(p: &Path) -> i64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

/// The sidebar tree (SPEC §5.3): folders first (by name or last modified), then notes by title,
/// natural order, case-insensitive.
pub fn tree(ws: &Workspace, sort_modified: bool, show_other: bool) -> TreeNode {
    fn build(
        dir: &Path,
        root: &Path,
        sort_modified: bool,
        show_other: bool,
        title_of: &dyn Fn(&str, &str) -> String,
    ) -> Vec<TreeNode> {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut folders = Vec::new();
        let mut files = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if is_hidden_name(&name) {
                continue;
            }
            let p = e.path();
            let rel = fs_ops::rel(root, &p);
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() || (ft.is_symlink() && p.is_dir()) {
                let children = build(&p, root, sort_modified, show_other, title_of);
                folders.push(TreeNode {
                    title: name.clone(),
                    name,
                    path: rel,
                    kind: "folder",
                    modified: mtime(&p),
                    children,
                });
            } else if is_note_path(&p) {
                let stem = p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                files.push(TreeNode {
                    title: title_of(&rel, &stem),
                    name,
                    path: rel,
                    kind: "note",
                    modified: mtime(&p),
                    children: Vec::new(),
                });
            } else if show_other {
                files.push(TreeNode {
                    title: name.clone(),
                    name,
                    path: rel,
                    kind: "other",
                    modified: mtime(&p),
                    children: Vec::new(),
                });
            }
        }
        let nat = |a: &str, b: &str| {
            nodio_core::tables::natural_cmp(&a.to_lowercase(), &b.to_lowercase())
        };
        if sort_modified {
            folders.sort_by_key(|a| std::cmp::Reverse(a.modified));
        } else {
            folders.sort_by(|a, b| nat(&a.name, &b.name));
        }
        files.sort_by(|a, b| nat(&a.title, &b.title).then_with(|| nat(&a.name, &b.name)));
        folders.extend(files);
        folders
    }
    let idx = ws.index.read().ok();
    let title_of = |rel: &str, fallback: &str| {
        idx.as_ref()
            .and_then(|i| i.notes.get(rel).map(|n| n.title.clone()))
            .unwrap_or_else(|| fallback.to_string())
    };
    let children = build(&ws.root, &ws.root, sort_modified, show_other, &title_of);
    TreeNode {
        name: ws.name.clone(),
        path: String::new(),
        kind: "folder",
        title: ws.name.clone(),
        modified: mtime(&ws.root),
        children,
    }
}

/// `~/.nodio/workspace`, the default workspace (SPEC §4.1).
pub fn default_dir() -> PathBuf {
    config::nodio_dir().join("workspace")
}

/// Creates `~/.nodio/workspace` with a welcome note (SPEC §4.1).
pub fn create_default() -> Result<PathBuf, String> {
    let dir = default_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let welcome = dir.join("Welcome.md");
    if !welcome.exists() {
        fs_ops::write_atomic(&welcome, WELCOME.as_bytes()).map_err(|e| e.to_string())?;
        // The welcome note shows a grouped table: grouping is view state, not Markdown.
        if let Ok(root) = dir.canonicalize() {
            let mut state = config::load_state(&root);
            state
                .table_groups
                .entry("Welcome.md".into())
                .or_default()
                .insert(WELCOME_GROUPED.0.into(), WELCOME_GROUPED.1.into());
            let _ = config::save_state(&root, &state);
        }
    }
    Ok(dir)
}

/// The welcome note's table shown grouped, and the column (see [`create_default`]).
pub const WELCOME_GROUPED: (&str, &str) = ("sales", "Year");

pub const WELCOME: &str = r#"# Welcome to nodio

Your knowledge. Your files. Your rules. Every note is a plain Markdown file in this folder —
open it in any editor, keep it in git, read it on GitHub.

## Tasks

- [x] Open nodio
- [ ] Click a checkbox in the preview — the file on disk changes
- [ ] Press `⌘K` to see every command
- [ ] Press `⌘⇧P` to hide or show the preview

## Tables that compute

Cells starting with `=` are formulas. The preview shows their values; the file keeps the formula.

<!-- nodio:table id=budget format="Amount: 0.00 €; Share: 0%" -->
| Month | Category  | Amount         | Share                    |
|-------|-----------|---------------:|-------------------------:|
| Jan   | Rent      | 1200           | =[@Amount]/SUM([Amount]) |
| Jan   | Food      | 430.5          | =[@Amount]/SUM([Amount]) |
| Jan   | Transport | 96             | =[@Amount]/SUM([Amount]) |
| Feb   | Rent      | 1200           | =[@Amount]/SUM([Amount]) |
| Feb   | Food      | 388            | =[@Amount]/SUM([Amount]) |
| Feb   | Transport | 120            | =[@Amount]/SUM([Amount]) |
| Total |           | =SUM([Amount]) | =SUM([Share])            |

Formulas work in prose too: the average expense is `=AVG(budget![Amount])`.

```chart
type: bar
data: budget
x: Month
y: Amount
group: sum
title: Spending per month
```

```chart
type: donut
data: budget
x: Category
y: Amount
group: sum
title: Where the money goes
```

## Grouped tables

The preview can group a table by a column — click a column header and pick **Group by …**.
It's only a view: the Markdown below stays one plain table. This one shows grouped by Year,
each year with its own totals; click **Ungroup** (the × on the chip above it) to see it whole.
The budget table above is the same kind of table, ungrouped.

<!-- nodio:table id=sales format="Revenue: 0 €; Costs: 0 €; Profit: 0 €; Margin: 0%" -->
| Year  | Quarter | Revenue         | Costs         | Profit               | Margin                        |
|-------|---------|----------------:|--------------:|---------------------:|------------------------------:|
| 2025  | Q1      | 12400           | 9100          | =[@Revenue]-[@Costs] | =[@Profit]/[@Revenue]         |
| 2025  | Q2      | 13850           | 9600          | =[@Revenue]-[@Costs] | =[@Profit]/[@Revenue]         |
| 2025  | Q3      | 12900           | 9900          | =[@Revenue]-[@Costs] | =[@Profit]/[@Revenue]         |
| 2025  | Q4      | 15700           | 10400         | =[@Revenue]-[@Costs] | =[@Profit]/[@Revenue]         |
| 2026  | Q1      | 14900           | 10200         | =[@Revenue]-[@Costs] | =[@Profit]/[@Revenue]         |
| 2026  | Q2      | 16300           | 10800         | =[@Revenue]-[@Costs] | =[@Profit]/[@Revenue]         |
| 2026  | Q3      | 15800           | 11300         | =[@Revenue]-[@Costs] | =[@Profit]/[@Revenue]         |
| 2026  | Q4      | 18200           | 11900         | =[@Revenue]-[@Costs] | =[@Profit]/[@Revenue]         |
| Total |         | =SUM([Revenue]) | =SUM([Costs]) | =SUM([Profit])       | =SUM([Profit])/SUM([Revenue]) |

## Savings

Each row computes its own savings and rate; the rows at the bottom summarise whole columns
(they don't count themselves), and `SPARK` draws a tiny trend line.

<!-- nodio:table id=months format="Income: 0 €; Expenses: 0 €; Savings: 0 €; Rate: 0%" -->
| Month   | Income           | Expenses           | Savings                | Rate                          |
|---------|-----------------:|-------------------:|-----------------------:|------------------------------:|
| Jan     | 4200             | 3100               | =[@Income]-[@Expenses] | =[@Savings]/[@Income]         |
| Feb     | 4200             | 2950               | =[@Income]-[@Expenses] | =[@Savings]/[@Income]         |
| Mar     | 4350             | 3400               | =[@Income]-[@Expenses] | =[@Savings]/[@Income]         |
| Apr     | 4350             | 2800               | =[@Income]-[@Expenses] | =[@Savings]/[@Income]         |
| May     | 4600             | 3150               | =[@Income]-[@Expenses] | =[@Savings]/[@Income]         |
| Jun     | 4600             | 3050               | =[@Income]-[@Expenses] | =[@Savings]/[@Income]         |
| Total   | =SUM([Income])   | =SUM([Expenses])   | =SUM([Savings])        | =SUM([Savings])/SUM([Income]) |
| Average | =AVG([Income])   | =AVG([Expenses])   | =AVG([Savings])        | =AVG([Rate])                  |
| Best    | =MAX([Income])   | =MIN([Expenses])   | =MAX([Savings])        | =MAX([Rate])                  |
| Trend   | =SPARK([Income]) | =SPARK([Expenses]) | =SPARK([Savings])      |                               |

```chart
type: line
data: months
x: Month
y: Income, Expenses
title: Income and expenses
```

```chart
type: area
data: months
x: Month
y: Expenses, Savings
stacked: true
title: Where the income goes
```

## Projects

Checkboxes are values too: `PROGRESS` and `CHECKED` count them, `IF` reads them. Dates subtract
to days.

<!-- nodio:table id=projects format="Rate: 0 €; Fee: 0 €; Start: date:D MMM YYYY; Due: date:D MMM YYYY" -->
| Project    | Done              | Hours          | Rate                 | Fee               | Start      | Due        | Days                     | Status                                 |
|------------|-------------------|---------------:|---------------------:|------------------:|------------|------------|-------------------------:|----------------------------------------|
| Website    | [x]               | 32             | 90                   | =[@Hours]*[@Rate] | 2026-01-05 | 2026-01-30 | =DAYS([@Due], [@Start])  | =IF([@Done], "shipped", "in progress") |
| Mobile app | [ ]               | 54             | 110                  | =[@Hours]*[@Rate] | 2026-02-02 | 2026-04-15 | =DAYS([@Due], [@Start])  | =IF([@Done], "shipped", "in progress") |
| Logo       | [x]               | 8              | 75                   | =[@Hours]*[@Rate] | 2026-01-12 | 2026-01-16 | =DAYS([@Due], [@Start])  | =IF([@Done], "shipped", "in progress") |
| Docs       | [ ]               | 14             | 80                   | =[@Hours]*[@Rate] | 2026-03-01 | 2026-03-20 | =DAYS([@Due], [@Start])  | =IF([@Done], "shipped", "in progress") |
| Total      | =PROGRESS([Done]) | =SUM([Hours])  | =ROUND(AVG([Rate]))  | =SUM([Fee])       |            |            | =MAX([Days])             | =CHECKED([Done]) & " of " & COUNTA([Project]) & " done" |

```chart
type: hbar
data: projects
x: Project
y: Hours
sort: y
title: Hours per project
```

```chart
type: scatter
data: projects
x: Hours
y: Fee
title: Hours vs. fee
```

## Formulas in text

- Food so far: `=SUMIF(budget![Category], "Food", budget![Amount])`
- Months saving over 1,000 €: `=COUNTIF(months![Savings], ">1000")`
- Saved in March: `=LOOKUP("Mar", months![Month], months![Savings])`
- Billed for finished projects: `=SUMIF(projects![Done], TRUE, projects![Fee])`
- Average hourly rate: `=ROUND(AVG(projects![Rate]), 1)`
- Longest project: `=MAX(projects![Days])` days
- Status: `=IF(PROGRESS(projects![Done]) = 1, "all done", "keep going")`

## Quick charts

A chart doesn't need a table: give it the values inline.

```chart
type: pie
values: 5, 3, 2
labels: Reading, Writing, Planning
title: A week of notes (hours)
```

Hover a table in the preview for the **Σ** and **Chart** buttons, or click a column header to
pick a calculation (sum, average, min, max…) and a format. Chart types: `bar`, `hbar`, `line`,
`area`, `pie`, `donut` and `scatter`.
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample note must show off every chart type and its formulas without a single error.
    #[test]
    fn welcome_note_renders_every_chart_and_formula_cleanly() {
        let r = nodio_core::markdown::render(WELCOME, &nodio_core::RenderOptions::default());
        assert!(
            !r.html.contains("sheet-error"),
            "formula error in Welcome.md: {}",
            {
                let i = r.html.find("sheet-error").unwrap();
                &r.html[i.saturating_sub(200)..(i + 300).min(r.html.len())]
            }
        );
        assert!(
            !r.html.contains("nodio-chart-error"),
            "chart error in Welcome.md: {}",
            {
                let i = r.html.find("nodio-chart-error").unwrap();
                &r.html[i..(i + 300).min(r.html.len())]
            }
        );
        // An inline formula left as code: `=` followed by a function name.
        let unevaluated = r.html.match_indices("<code>=").find(|(i, _)| {
            r.html[i + 7..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
        });
        assert!(
            unevaluated.is_none(),
            "an inline formula wasn't evaluated: {}",
            {
                let i = unevaluated.map_or(0, |(i, _)| i);
                &r.html[i..(i + 160).min(r.html.len())]
            }
        );
        for kind in ["bar", "hbar", "line", "area", "pie", "donut", "scatter"] {
            assert!(
                WELCOME.contains(&format!("type: {kind}\n")),
                "no {kind} chart"
            );
        }
        // 7 charts (bar, donut, line, area, hbar, scatter, pie) and 3 sparklines.
        assert!(
            r.html.matches("<svg").count() >= 7 + 3,
            "charts and sparklines"
        );
    }

    #[test]
    fn renames_and_moves_keep_links_working() {
        crate::mcp::tests::set_home();
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir_all(r.join("work")).unwrap();
        std::fs::create_dir_all(r.join("archive")).unwrap();
        std::fs::write(
            r.join("Home.md"),
            "# Home\n- [Budget](work/Budget.md#q1)\n- [Ideas](work/Ideas.md)\n",
        )
        .unwrap();
        std::fs::write(
            r.join("work/Budget.md"),
            "# Budget\nBack [home](../Home.md), see [ideas](Ideas.md).\n",
        )
        .unwrap();
        std::fs::write(r.join("work/Ideas.md"), "# Ideas\n").unwrap();
        let ws = Workspace::open(r).unwrap();
        let read = |p: &str| std::fs::read_to_string(ws.root.join(p)).unwrap();

        // Rename a note: links to it follow.
        let new = fs_ops::rename(&ws.root, "work/Budget.md", "Money").unwrap();
        ws.rescan();
        assert_eq!(
            ws.relink("work/Budget.md", &new),
            vec!["Home.md".to_string()]
        );
        assert_eq!(
            read("Home.md"),
            "# Home\n- [Budget](work/Money.md#q1)\n- [Ideas](work/Ideas.md)\n"
        );

        // Move a folder: links into it and out of it follow; links within it stay.
        let new = fs_ops::move_entry(&ws.root, "work", "archive", &|_| false).unwrap();
        ws.rescan();
        let mut written = ws.relink("work", &new);
        written.sort();
        assert_eq!(
            written,
            vec!["Home.md".to_string(), "archive/work/Money.md".to_string()]
        );
        assert_eq!(
            read("Home.md"),
            "# Home\n- [Budget](archive/work/Money.md#q1)\n- [Ideas](archive/work/Ideas.md)\n"
        );
        assert_eq!(
            read("archive/work/Money.md"),
            "# Budget\nBack [home](../../Home.md), see [ideas](Ideas.md).\n"
        );
        // The index knows the new links: backlinks follow.
        let back = ws.index.read().unwrap().backlinks("archive/work/Ideas.md");
        let from: Vec<&str> = back.iter().map(|b| b.path.as_str()).collect();
        assert_eq!(from, vec!["archive/work/Money.md", "Home.md"]);
    }

    #[test]
    fn default_workspace_lives_in_nodio_home_and_is_named_nodio() {
        crate::mcp::tests::set_home();
        let dir = create_default().unwrap();
        assert_eq!(dir, config::nodio_dir().join("workspace"));
        assert!(dir.join("Welcome.md").is_file());
        // Its grouped example table is grouped from the start (view state, not Markdown).
        let state = config::load_state(&dir.canonicalize().unwrap());
        assert_eq!(state.table_groups["Welcome.md"]["sales"], "Year");
        // A second call keeps the existing (possibly edited) welcome note.
        std::fs::write(dir.join("Welcome.md"), "# Mine\n").unwrap();
        create_default().unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("Welcome.md")).unwrap(),
            "# Mine\n"
        );
        assert_eq!(Workspace::open(&dir).unwrap().name, "nodio");
    }

    #[test]
    fn tree_sorts_folders_first_and_hides_dot_entries() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir_all(r.join("b")).unwrap();
        std::fs::create_dir_all(r.join("a/.img")).unwrap();
        std::fs::create_dir_all(r.join(".git")).unwrap();
        std::fs::write(r.join("note 10.md"), "# Zeta").unwrap();
        std::fs::write(r.join("note 2.md"), "").unwrap();
        std::fs::write(r.join("x.pdf"), "").unwrap();
        let ws = Workspace::open(r).unwrap();
        let t = tree(&ws, false, false);
        let names: Vec<&str> = t.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "note 2.md", "note 10.md"]);
        assert_eq!(t.children[3].title, "Zeta");
        assert!(t.children[0].children.is_empty());
        let with_other = tree(&ws, false, true);
        assert!(with_other.children.iter().any(|c| c.kind == "other"));
    }

    #[test]
    fn welcome_note_groups_its_sales_table_by_year_with_totals_per_year() {
        let groups = [(WELCOME_GROUPED.0.to_string(), WELCOME_GROUPED.1.to_string())];
        let opts = nodio_core::RenderOptions {
            groups: &groups,
            ..Default::default()
        };
        let html = nodio_core::render(WELCOME, &opts).html;
        let i = html.find("nodio-table-groups").expect("grouped");
        let grouped = &html[i..i + html[i..].find("<h2").unwrap()];
        assert_eq!(
            grouped.matches("class=\"nodio-table nodio-group\"").count(),
            2
        );
        assert!(grouped.contains("nodio-group-name\">2025<"), "{grouped}");
        // 2025: revenue 54,850 €, profit 15,850 €; 2026: revenue 65,200 €.
        assert!(
            grouped.contains(">54,850 €<") && grouped.contains(">15,850 €<"),
            "{grouped}"
        );
        assert!(grouped.contains(">65,200 €<"), "{grouped}");
        assert!(!grouped.contains("sheet-error"));
        // The budget table is not grouped.
        assert!(html.contains("<div class=\"nodio-table\" data-table=\"0\""));
    }

    #[test]
    fn welcome_note_has_a_working_table() {
        let tables = nodio_core::tables::find_tables(WELCOME);
        let ids: Vec<_> = tables.iter().map(|t| t.id()).collect();
        assert_eq!(
            ids,
            vec![
                Some("budget"),
                Some("sales"),
                Some("months"),
                Some("projects")
            ]
        );
    }
}
