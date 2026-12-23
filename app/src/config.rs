//! `~/.nodio/config.toml` and per-workspace state in `~/.nodio/workspaces/<hash>.toml`
//! (SPEC §12). Missing keys get defaults and are written back.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Config {
    pub workspace: WorkspaceCfg,
    pub home: HomeCfg,
    pub ui: UiCfg,
    pub sidebar: SidebarCfg,
    pub notes: NotesCfg,
    pub editor: EditorCfg,
    pub sheets: SheetsCfg,
    pub mcp: McpCfg,
    pub transcription: TranscriptionCfg,
    pub updates: UpdatesCfg,
    pub window: WindowCfg,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceCfg {
    /// `""` until the user picks a folder on first launch.
    pub path: String,
    pub recent: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeCfg {
    pub screen: String,
    pub note: String,
    pub widgets: Vec<String>,
    /// Widgets starting a column to the right of the widget before them in `widgets`, in the
    /// same row (arranged by drag on the home screen).
    pub beside: Vec<String>,
    /// Widgets stacked under the widget before them in `widgets`, in the same column. Widgets in
    /// neither list start a row of their own.
    pub below: Vec<String>,
    /// Weather widget temperatures: `"celsius"` | `"fahrenheit"`.
    pub temperature_unit: String,
}

impl Default for HomeCfg {
    fn default() -> Self {
        HomeCfg {
            screen: "summary".into(),
            note: String::new(),
            widgets: ["recent", "tasks", "stats", "activity"]
                .map(String::from)
                .to_vec(),
            beside: Vec::new(),
            below: Vec::new(),
            temperature_unit: "celsius".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiCfg {
    pub theme: String,
    pub mode: String,
    pub sidebar_visible: bool,
    pub sidebar_width: u32,
    /// The note panel on the right (SPEC §5.14): outline, tasks, links, history, info.
    pub note_panel_visible: bool,
    pub note_panel_width: u32,
    pub preview_visible: bool,
    /// Editor and preview side by side; off: one of the two at a time.
    pub side_by_side: bool,
    /// Clicking anything in the preview edits its Markdown source in place (SPEC §8.9).
    /// Replaces `edit_in_preview` (off by default, text blocks only), which is dropped.
    pub preview_editing: bool,
    pub preview_split: f64,
    pub library_view: String,
    pub strike_done_tasks: bool,
    /// Clicking a link in the preview opens it (SPEC §8.1); off: links are plain text to click.
    pub clickable_links: bool,
    pub ui_font_size: u32,
    /// The editor's text spans the pane instead of the readable column.
    pub editor_full_width: bool,
    /// The preview's text spans the pane instead of the readable column.
    pub preview_full_width: bool,
    /// The home screen's summary spans the main area instead of its centered column.
    pub home_full_width: bool,
    /// The sidebar and the title bar let the desktop show through the window material; the
    /// note pane stays opaque. Off by default.
    pub transparency: bool,
    /// Presentation mode: a note with `view: slides` shown slide by slide, slides divided by `---` (SPEC §8.10).
    pub presentation: bool,
    /// Reveal presentation slides step by step instead of showing each one whole.
    pub presentation_steps: bool,
}

impl Default for UiCfg {
    fn default() -> Self {
        UiCfg {
            theme: "nodio".into(),
            mode: "system".into(),
            sidebar_visible: true,
            sidebar_width: 248,
            note_panel_visible: false,
            note_panel_width: 240,
            preview_visible: true,
            side_by_side: false,
            preview_editing: true,
            preview_split: 0.5,
            library_view: "list".into(),
            strike_done_tasks: true,
            clickable_links: true,
            ui_font_size: 13,
            editor_full_width: false,
            preview_full_width: false,
            home_full_width: false,
            transparency: false,
            presentation: true,
            presentation_steps: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarCfg {
    pub sort: String,
    pub show_other_files: bool,
}

impl Default for SidebarCfg {
    fn default() -> Self {
        SidebarCfg {
            sort: "name".into(),
            show_other_files: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotesCfg {
    pub autosave: bool,
    pub rename_from_title: bool,
    /// Renaming or moving a note or folder rewrites the links to it (SPEC §4.2).
    pub update_links: bool,
    /// Folder of the daily notes (SPEC §4.8), relative to the workspace; `""`: the root.
    pub daily_folder: String,
    /// Folder of the note templates (SPEC §4.8), relative to the workspace.
    pub templates_folder: String,
}

impl Default for NotesCfg {
    fn default() -> Self {
        NotesCfg {
            autosave: true,
            rename_from_title: true,
            update_links: true,
            daily_folder: "Daily".into(),
            templates_folder: "Templates".into(),
        }
    }
}

impl NotesCfg {
    /// A configured folder as a workspace-relative path (`/` trimmed, `""`: the root).
    pub fn folder(path: &str) -> String {
        path.trim().trim_matches('/').to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorCfg {
    pub font_family: String,
    pub font_size: u32,
    pub line_height: f64,
    pub max_line_width: u32,
    pub line_numbers: bool,
    pub line_wrapping: bool,
    pub spell_check: bool,
    pub smart_markdown: bool,
    pub table_autoformat: bool,
    pub vim: bool,
}

impl Default for EditorCfg {
    fn default() -> Self {
        EditorCfg {
            font_family: "mono".into(),
            font_size: 15,
            line_height: 1.6,
            max_line_width: 72,
            line_numbers: false,
            line_wrapping: true,
            spell_check: true,
            smart_markdown: true,
            table_autoformat: true,
            vim: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SheetsCfg {
    pub decimal_separator: String,
    pub thousands_separator: String,
    pub currency: String,
    pub date_format: String,
    pub inline_formulas: bool,
}

impl Default for SheetsCfg {
    fn default() -> Self {
        SheetsCfg {
            decimal_separator: ".".into(),
            thousands_separator: ",".into(),
            currency: String::new(),
            date_format: "YYYY-MM-DD".into(),
            inline_formulas: true,
        }
    }
}

impl SheetsCfg {
    pub fn locale(&self) -> nodio_sheet::Locale {
        let d = self.decimal_separator.chars().next().unwrap_or('.');
        let t = self
            .thousands_separator
            .chars()
            .next()
            .unwrap_or(if d == ',' { '.' } else { ',' });
        nodio_sheet::Locale {
            decimal: d,
            thousands: if t == d { ' ' } else { t },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpCfg {
    pub enabled: bool,
    pub access: String,
    pub port: u16,
}

impl Default for McpCfg {
    fn default() -> Self {
        McpCfg {
            enabled: false,
            access: "read".into(),
            port: 7339,
        }
    }
}

/// Transcription of recordings (SPEC §4.9); can be on only while the model is downloaded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranscriptionCfg {
    pub enabled: bool,
    pub microphone: bool,
    /// The sound other apps play (meetings in Zoom, Google Meet, …).
    pub system_audio: bool,
    /// Where transcripts are saved, relative to the workspace (`""`: the root).
    pub folder: String,
    /// Language code (`"pl"`); `""` detects it.
    pub language: String,
}

impl Default for TranscriptionCfg {
    fn default() -> Self {
        TranscriptionCfg {
            enabled: false,
            microphone: true,
            system_audio: true,
            folder: "Recordings".into(),
            language: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatesCfg {
    pub check_automatically: bool,
    /// A release the user chose to skip: background checks don't offer it again.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub skipped_version: String,
}

impl Default for UpdatesCfg {
    fn default() -> Self {
        UpdatesCfg {
            check_automatically: true,
            skipped_version: String::new(),
        }
    }
}

/// Window geometry (not in the spec's list, kept with the config as in kayet).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowCfg {
    pub width: u32,
    pub height: u32,
    pub x: Option<i32>,
    pub y: Option<i32>,
}

impl Default for WindowCfg {
    fn default() -> Self {
        WindowCfg {
            width: 1280,
            height: 820,
            x: None,
            y: None,
        }
    }
}

impl Config {
    pub fn push_recent(&mut self, path: &str) {
        self.workspace.recent.retain(|p| p != path);
        self.workspace.recent.insert(0, path.to_string());
        self.workspace.recent.truncate(5);
    }

    /// Drops `path` (in any spelling: `~/…` or absolute) from the recent workspaces.
    pub fn forget_recent(&mut self, path: &Path) {
        self.workspace.recent.retain(|p| expand_tilde(p) != path);
    }
}

/// Forgets a workspace that isn't open: its per-workspace state and index cache in
/// `~/.nodio/`. The folder and its notes are never touched.
pub fn forget_workspace_files(workspace: &Path) {
    let _ = std::fs::remove_file(state_path(workspace));
    let _ = std::fs::remove_dir_all(cache_dir(workspace));
}

/// Per-workspace UI state (SPEC §12).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceState {
    pub pinned: Vec<String>,
    pub expanded: Vec<String>,
    pub last_note: Option<String>,
    pub history: Vec<String>,
    pub library_sort: String,
    pub library_desc: bool,
    pub library_folder: Option<String>,
    pub library_tag: Option<String>,
    pub recent_commands: Vec<String>,
    pub user_named: Vec<String>,
    /// Preview-only table grouping (SPEC §8.6): note path → table id (or `tableN`) → column.
    pub table_groups:
        std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    /// Tables shown at the preview's full width (SPEC §8.6): note path → table ids (or `tableN`).
    pub wide_tables: std::collections::BTreeMap<String, Vec<String>>,
    /// Charts shown at the preview's full width (SPEC §8.7): note path → `chartN` (position
    /// among the note's charts).
    pub wide_charts: std::collections::BTreeMap<String, Vec<String>>,
    /// Column widths of the spreadsheet view (SPEC §8.11): note path → table id (or `tableN`) →
    /// px per column, 0 = automatic.
    pub sheet_columns:
        std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<u32>>>,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        WorkspaceState {
            pinned: Vec::new(),
            expanded: Vec::new(),
            last_note: None,
            history: Vec::new(),
            library_sort: "modified".into(),
            library_desc: true,
            library_folder: None,
            library_tag: None,
            recent_commands: Vec::new(),
            user_named: Vec::new(),
            table_groups: std::collections::BTreeMap::new(),
            wide_tables: std::collections::BTreeMap::new(),
            wide_charts: std::collections::BTreeMap::new(),
            sheet_columns: std::collections::BTreeMap::new(),
        }
    }
}

impl WorkspaceState {
    /// Keeps paths in the state pointing to a renamed / moved entry (also below a folder).
    pub fn rename_path(&mut self, old: &str, new: &str) {
        let map = |p: &str| -> Option<String> {
            if p == old {
                Some(new.to_string())
            } else {
                p.strip_prefix(&format!("{old}/"))
                    .map(|rest| format!("{new}/{rest}"))
            }
        };
        for list in [
            &mut self.pinned,
            &mut self.expanded,
            &mut self.history,
            &mut self.user_named,
        ] {
            for p in list.iter_mut() {
                if let Some(n) = map(p) {
                    *p = n;
                }
            }
        }
        if let Some(l) = &self.last_note
            && let Some(n) = map(l)
        {
            self.last_note = Some(n);
        }
    }

    pub fn remove_path(&mut self, old: &str) {
        let gone = |p: &String| p == old || p.starts_with(&format!("{old}/"));
        self.pinned.retain(|p| !gone(p));
        self.expanded.retain(|p| !gone(p));
        self.history.retain(|p| !gone(p));
        self.user_named.retain(|p| !gone(p));
        if self.last_note.as_ref().is_some_and(gone) {
            self.last_note = None;
        }
    }
}

/// `~/.nodio/` (overridable with `NODIO_HOME` for tests and development).
pub fn nodio_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("NODIO_HOME") {
        return PathBuf::from(p);
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".nodio")
}

pub fn config_path() -> PathBuf {
    nodio_dir().join("config.toml")
}

/// A stable short hash of a workspace path for state / cache file names (FNV-1a).
pub fn path_hash(p: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in p.to_string_lossy().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

pub fn state_path(workspace: &Path) -> PathBuf {
    nodio_dir()
        .join("workspaces")
        .join(format!("{}.toml", path_hash(workspace)))
}

pub fn cache_dir(workspace: &Path) -> PathBuf {
    nodio_dir().join("cache").join(path_hash(workspace))
}

pub fn expand_tilde(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
        None if path == "~" => dirs::home_dir().unwrap_or_default(),
        None => PathBuf::from(path),
    }
}

pub fn contract_tilde(path: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

pub fn parse(text: &str) -> Result<Config, toml::de::Error> {
    toml::from_str(text)
}

/// Loads the config, writing it back when keys were missing; an unreadable / invalid file is
/// left alone and defaults are used.
pub fn load_from(path: &Path) -> (Config, Option<String>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        let cfg = Config::default();
        let _ = save_to(path, &cfg);
        return (cfg, None);
    };
    match parse(&text) {
        Ok(cfg) => {
            if toml::to_string_pretty(&cfg).is_ok_and(|t| t != text) {
                let _ = save_to(path, &cfg);
            }
            (cfg, None)
        }
        Err(e) => (
            Config::default(),
            Some(format!(
                "config.toml has an error and was not applied: {}",
                e.message()
            )),
        ),
    }
}

pub fn save_to(path: &Path, cfg: &Config) -> std::io::Result<()> {
    let text = toml::to_string_pretty(cfg).map_err(std::io::Error::other)?;
    crate::fs_ops::write_atomic(path, text.as_bytes())
}

pub fn load_state(workspace: &Path) -> WorkspaceState {
    std::fs::read_to_string(state_path(workspace))
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_state(workspace: &Path, state: &WorkspaceState) -> std::io::Result<()> {
    let text = toml::to_string_pretty(state).map_err(std::io::Error::other)?;
    crate::fs_ops::write_atomic(&state_path(workspace), text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_keys_get_defaults_and_are_written_back() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        std::fs::write(&p, "[ui]\nmode = \"dark\"\n").unwrap();
        let (cfg, err) = load_from(&p);
        assert!(err.is_none());
        assert_eq!(cfg.ui.mode, "dark");
        assert_eq!(cfg.ui.theme, "nodio");
        assert!(std::fs::read_to_string(&p).unwrap().contains("[mcp]"));
    }

    #[test]
    fn presentation_is_on_unless_turned_off() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        std::fs::write(&p, "[ui]\nmode = \"dark\"\n").unwrap();
        let (cfg, _) = load_from(&p);
        assert!(cfg.ui.presentation && cfg.ui.presentation_steps);
        std::fs::write(
            &p,
            "[ui]\npresentation = false\npresentation_steps = false\n",
        )
        .unwrap();
        let (cfg, _) = load_from(&p);
        assert!(!cfg.ui.presentation && !cfg.ui.presentation_steps);
    }

    #[test]
    fn invalid_config_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        std::fs::write(&p, "[ui\n").unwrap();
        let (cfg, err) = load_from(&p);
        assert!(err.is_some());
        assert_eq!(cfg, Config::default());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "[ui\n");
    }

    #[test]
    fn recent_is_capped_and_deduplicated() {
        let mut c = Config::default();
        for p in ["a", "b", "c", "d", "e", "f", "b"] {
            c.push_recent(p);
        }
        assert_eq!(c.workspace.recent, vec!["b", "f", "e", "d", "c"]);
    }

    #[test]
    fn forget_recent_matches_tilde_and_absolute_spellings() {
        let mut c = Config::default();
        c.push_recent("/tmp/abs-notes");
        c.push_recent("~/notes");
        c.push_recent("~/keep");
        c.forget_recent(&expand_tilde("~/notes"));
        c.forget_recent(Path::new("/tmp/abs-notes"));
        assert_eq!(c.workspace.recent, vec!["~/keep"]);
    }

    #[test]
    fn forgetting_a_workspace_removes_only_nodio_files() {
        crate::mcp::tests::set_home();
        let notes = tempfile::tempdir().unwrap();
        std::fs::write(notes.path().join("a.md"), "# A\n").unwrap();
        save_state(notes.path(), &WorkspaceState::default()).unwrap();
        std::fs::create_dir_all(cache_dir(notes.path())).unwrap();
        std::fs::write(cache_dir(notes.path()).join("index.json"), b"x").unwrap();
        forget_workspace_files(notes.path());
        assert!(!state_path(notes.path()).exists());
        assert!(!cache_dir(notes.path()).exists());
        assert!(notes.path().join("a.md").is_file());
    }

    #[test]
    fn state_follows_renames() {
        let mut s = WorkspaceState {
            pinned: vec!["trips/a.md".into(), "x.md".into()],
            last_note: Some("trips/a.md".into()),
            ..Default::default()
        };
        s.rename_path("trips", "travel");
        assert_eq!(s.pinned, vec!["travel/a.md", "x.md"]);
        assert_eq!(s.last_note.as_deref(), Some("travel/a.md"));
        s.remove_path("travel");
        assert_eq!(s.pinned, vec!["x.md"]);
        assert!(s.last_note.is_none());
    }

    #[test]
    fn locale_from_separators() {
        let s = SheetsCfg {
            decimal_separator: ",".into(),
            thousands_separator: ".".into(),
            ..Default::default()
        };
        assert_eq!(
            s.locale(),
            nodio_sheet::Locale {
                decimal: ',',
                thousands: '.'
            }
        );
    }
}
