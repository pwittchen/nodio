//! MCP server (SPEC §4.6): the Tauri glue. The server core lives in [`server`] (rmcp + axum on
//! its own runtime), the tools in [`tools`], the token / Keychain in [`token`] and the
//! `nodio mcp` stdio bridge in [`bridge`].

mod bridge;
mod server;
mod token;
mod tools;

use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;
use crate::workspace::Workspace;

#[derive(Debug, Clone, Serialize, Default)]
pub struct McpStatus {
    pub enabled: bool,
    pub running: bool,
    pub url: Option<String>,
    pub port: Option<u16>,
    pub clients: usize,
    pub token: Option<String>,
    pub access: String,
    pub error: Option<String>,
}

/// Payload of `mcp://write`: an agent changed a note (the UI offers Undo with `previous`).
#[derive(Debug, Clone, Serialize)]
pub struct McpWrite {
    pub client: String,
    pub path: String,
    pub title: String,
    pub previous: Option<String>,
}

#[derive(Default)]
struct Inner {
    server: Option<server::Running>,
    token: Option<String>,
    /// Keychain problem (token kept in memory only).
    token_note: Option<String>,
    /// Why the server is not running although enabled.
    error: Option<String>,
}

pub struct Mcp {
    inner: Mutex<Inner>,
}

/// The app side of the server: current workspace, number locale, events to the UI.
struct TauriBackend {
    app: AppHandle,
}

impl server::Backend for TauriBackend {
    fn workspace(&self) -> Option<Arc<Workspace>> {
        self.app.state::<AppState>().ws().ok()
    }

    fn locale(&self) -> nodio_sheet::Locale {
        self.app.state::<AppState>().config().sheets.locale()
    }

    fn on_write(&self, client: &str, w: &tools::WriteInfo) {
        let _ = self.app.emit(
            "mcp://write",
            McpWrite {
                client: client.to_string(),
                path: w.path.clone(),
                title: w.title.clone(),
                previous: w.previous.clone(),
            },
        );
    }

    fn on_clients(&self, _clients: usize) {
        let state = self.app.state::<AppState>();
        let _ = self.app.emit("mcp://status", state.mcp.status(&self.app));
    }
}

impl Mcp {
    pub fn new() -> Self {
        Mcp {
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Starts the server at launch when `[mcp] enabled`.
    pub fn start_if_enabled(&self, app: &AppHandle) {
        if app.state::<AppState>().config().mcp.enabled {
            self.start(app);
            self.emit(app);
        }
    }

    pub fn status(&self, app: &AppHandle) -> McpStatus {
        let cfg = app.state::<AppState>().config().mcp;
        let inner = self.lock();
        let port = inner.server.as_ref().map(|s| s.port);
        McpStatus {
            enabled: cfg.enabled,
            running: inner.server.is_some(),
            url: port.map(|p| format!("http://127.0.0.1:{p}/mcp")),
            port,
            clients: inner.server.as_ref().map_or(0, server::Running::clients),
            token: inner.token.clone(),
            access: if tools::Access::from_config(&cfg.access) == tools::Access::ReadWrite {
                "read_write".into()
            } else {
                "read".into()
            },
            error: inner.error.clone().or_else(|| inner.token_note.clone()),
        }
    }

    fn emit(&self, app: &AppHandle) {
        let _ = app.emit("mcp://status", self.status(app));
    }

    /// Turns the server on / off (persisted in `[mcp] enabled`), emits `mcp://status`.
    pub fn set_enabled(&self, app: &AppHandle, enabled: bool) -> McpStatus {
        app.state::<AppState>()
            .update_config(|c| c.mcp.enabled = enabled);
        if enabled {
            if self.lock().server.is_none() {
                self.start(app);
            }
        } else {
            self.stop();
            self.lock().error = None;
        }
        self.emit(app);
        self.status(app)
    }

    /// New token (Keychain), disconnects clients.
    pub fn regenerate_token(&self, app: &AppHandle) -> McpStatus {
        let (t, store) = token::regenerate();
        {
            let mut inner = self.lock();
            inner.token = Some(t);
            inner.token_note = note_of(&store);
        }
        if self.stop() {
            self.start(app);
        }
        self.emit(app);
        self.status(app)
    }

    /// Restart after `[mcp] access` / `port` changed in the config.
    pub fn config_changed(&self, app: &AppHandle) {
        if self.stop() {
            self.start(app);
        }
        self.emit(app);
    }

    pub fn client_config(&self, app: &AppHandle, kind: &str) -> Result<String, String> {
        let token = {
            let mut inner = self.lock();
            if inner.token.is_none() {
                let (t, store) = token::load(false);
                inner.token = t;
                inner.token_note = note_of(&store);
            }
            inner.token.clone()
        };
        let port = self
            .lock()
            .server
            .as_ref()
            .map_or_else(|| app.state::<AppState>().config().mcp.port, |s| s.port);
        client_snippet(kind, port, token.as_deref())
    }

    /// The open workspace changed: notify clients (`notifications/resources/list_changed`).
    pub fn workspace_changed(&self, app: &AppHandle) {
        let _ = app;
        if let Some(s) = &self.lock().server {
            s.notify(&[], true);
        }
    }

    /// Notes changed on disk (from the workspace watcher): resource notifications.
    pub fn notes_changed(&self, paths: &[String], structure: bool) {
        if let Some(s) = &self.lock().server {
            s.notify(paths, structure);
        }
    }

    pub fn shutdown(&self) {
        self.stop();
    }

    fn start(&self, app: &AppHandle) {
        let cfg = app.state::<AppState>().config().mcp;
        let token = {
            let mut inner = self.lock();
            if inner.token.is_none() {
                let (t, store) = token::load(true);
                inner.token = t;
                inner.token_note = note_of(&store);
            }
            inner.token.clone()
        };
        let Some(token) = token else {
            self.lock().error = Some("could not create a token".into());
            return;
        };
        let opts = server::Options {
            port: cfg.port,
            token: token.clone(),
            access: tools::Access::from_config(&cfg.access),
        };
        let backend: Arc<dyn server::Backend> = Arc::new(TauriBackend { app: app.clone() });
        match server::start(opts, backend) {
            Ok(running) => {
                let ep = token::Endpoint {
                    port: running.port,
                    token,
                    pid: std::process::id(),
                };
                let file_err = token::write_endpoint(&ep).err().map(|e| {
                    format!(
                        "could not write {} for `nodio mcp`: {e}",
                        token::endpoint_path().display()
                    )
                });
                let mut inner = self.lock();
                inner.server = Some(running);
                inner.error = file_err;
            }
            Err(e) => self.lock().error = Some(format!("MCP server could not start: {e}")),
        }
    }

    /// Stops the server (closing sessions). Returns whether it was running.
    fn stop(&self) -> bool {
        // Not under the lock: the server thread may be emitting a status (which locks).
        let running = self.lock().server.take();
        let was = running.is_some();
        if let Some(r) = running {
            r.stop();
            token::remove_endpoint();
        }
        was
    }
}

fn note_of(store: &token::Store) -> Option<String> {
    match store {
        token::Store::Keychain => None,
        token::Store::Memory(m) => Some(m.clone()),
    }
}

/// Snippets for Settings → Integrations → Copy client config.
fn client_snippet(kind: &str, port: u16, token: Option<&str>) -> Result<String, String> {
    let url = format!("http://127.0.0.1:{port}/mcp");
    let need_token =
        || token.ok_or_else(|| "Turn the MCP server on first to create a token".to_string());
    match kind {
        "claude_code" => Ok(format!(
            "claude mcp add --transport http nodio {url} --header \"Authorization: Bearer {}\"",
            need_token()?
        )),
        "claude_desktop" => {
            let v = serde_json::json!({ "mcpServers": { "nodio": { "command": "/Applications/nodio.app/Contents/MacOS/nodio", "args": ["mcp"] } } });
            serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
        }
        "http" => {
            let v = serde_json::json!({ "mcpServers": { "nodio": { "type": "http", "url": url, "headers": { "Authorization": format!("Bearer {}", need_token()?) } } } });
            serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
        }
        _ => Err(format!("unknown client kind: {kind}")),
    }
}

/// `nodio mcp`: stdio ↔ the running app's HTTP endpoint. Returns the process exit code.
pub fn run_stdio_bridge() -> i32 {
    bridge::run()
}

#[cfg(test)]
pub(crate) mod tests;
