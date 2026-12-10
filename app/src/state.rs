//! Process-wide state: configuration, the open workspace, the MCP server, trash undo.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use tauri::AppHandle;

use crate::config::{self, Config};
use crate::workspace::Workspace;

pub struct AppState {
    pub config: Mutex<Config>,
    /// Problem reading config.toml at startup (shown as a toast).
    pub config_error: Mutex<Option<String>>,
    pub workspace: RwLock<Option<Arc<Workspace>>>,
    /// Set when the persisted workspace folder no longer exists.
    pub missing_workspace: Mutex<Option<String>>,
    /// Entries moved to the Trash last (for "Moved to Trash — Undo").
    pub last_trash: Mutex<Vec<PathBuf>>,
    pub mcp: crate::mcp::Mcp,
    pub transcribe: crate::transcribe::Transcriber,
}

impl AppState {
    pub fn new() -> Self {
        let (config, err) = config::load_from(&config::config_path());
        AppState {
            config: Mutex::new(config),
            config_error: Mutex::new(err),
            workspace: RwLock::new(None),
            missing_workspace: Mutex::new(None),
            last_trash: Mutex::new(Vec::new()),
            mcp: crate::mcp::Mcp::new(),
            transcribe: crate::transcribe::Transcriber::new(),
        }
    }

    /// The open workspace or an error for commands that need one.
    pub fn ws(&self) -> Result<Arc<Workspace>, String> {
        self.workspace
            .read()
            .map_err(|e| e.to_string())?
            .clone()
            .ok_or_else(|| "no workspace is open".to_string())
    }

    pub fn config(&self) -> Config {
        self.config.lock().map(|c| c.clone()).unwrap_or_default()
    }

    pub fn save_config(&self) {
        if let Ok(c) = self.config.lock() {
            let _ = config::save_to(&config::config_path(), &c);
        }
    }

    pub fn update_config(&self, f: impl FnOnce(&mut Config)) {
        if let Ok(mut c) = self.config.lock() {
            f(&mut c);
            let _ = config::save_to(&config::config_path(), &c);
        }
    }

    /// Opens (or switches to) a workspace: stops the old watcher, builds the index, starts
    /// watching, remembers it in the config and tells the MCP server.
    pub fn open_workspace(
        &self,
        app: &AppHandle,
        path: &std::path::Path,
    ) -> Result<Arc<Workspace>, String> {
        let ws = Workspace::open(path)?;
        {
            let mut cur = self.workspace.write().map_err(|e| e.to_string())?;
            if let Some(old) = cur.take() {
                old.unwatch();
                old.save_index();
                old.save_state();
            }
            *cur = Some(ws.clone());
        }
        ws.watch(app);
        let shown = config::contract_tilde(&ws.root);
        self.update_config(|c| {
            c.workspace.path.clone_from(&shown);
            c.push_recent(&shown);
        });
        if let Ok(mut m) = self.missing_workspace.lock() {
            *m = None;
        }
        self.mcp.workspace_changed(app);
        Ok(ws)
    }
}
