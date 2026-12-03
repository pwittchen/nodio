//! The MCP server core (SPEC §4.6): rmcp's Streamable HTTP service behind an axum guard
//! (Host / Origin / bearer token), on its own tokio runtime and thread. Independent of Tauri:
//! the app plugs in through [`Backend`].

use std::borrow::Cow;
use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeRequestParams, InitializeResult, ListResourceTemplatesResult, ListResourcesResult,
    ListToolsResult, PaginatedRequestParams, ProtocolVersion, ReadResourceRequestParams,
    ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, ResourceTemplate,
    ResourceUpdatedNotificationParam, ServerCapabilities, ServerConfig, SubscribeRequestParams,
    Tool, UnsubscribeRequestParams,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData as McpError, Peer, RoleServer, ServerHandler};
use serde_json::Value as Json;

use nodio_sheet::Locale;

use super::token::ct_eq;
use super::tools::{self, Access, Output, WriteInfo};
use crate::workspace::Workspace;

/// What the server needs from the app.
pub trait Backend: Send + Sync + 'static {
    /// The open workspace (the server always serves the current one).
    fn workspace(&self) -> Option<Arc<Workspace>>;
    fn locale(&self) -> Locale;
    /// A write tool changed a note; `client` is the MCP client's name.
    fn on_write(&self, client: &str, write: &WriteInfo);
    /// The number of connected sessions changed.
    fn on_clients(&self, clients: usize);
}

pub struct Options {
    /// Preferred port; the next free one (up to +20) is used when taken. 0: any free port.
    pub port: u16,
    pub token: String,
    pub access: Access,
}

/// How many ports after the configured one are tried.
const PORT_TRIES: u16 = 20;
const MAX_BODY: usize = 8 << 20;
pub const NOTE_URI_PREFIX: &str = "nodio://note/";
/// The syntax guide for agents (tables, formulas, charts), also the `syntax_guide` tool.
pub const GUIDE_URI: &str = "nodio://guide/syntax";

/// Characters escaped in resource URIs (path separators stay).
const URI_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'[')
    .add(b']')
    .add(b'\\')
    .add(b'^')
    .add(b'|');

pub fn note_uri(rel: &str) -> String {
    format!("{NOTE_URI_PREFIX}{}", utf8_percent_encode(rel, URI_SET))
}

fn uri_path(uri: &str) -> Option<String> {
    uri.strip_prefix(NOTE_URI_PREFIX)
        .map(|p| percent_decode_str(p).decode_utf8_lossy().into_owned())
}

// ───────────────────────────── shared state ─────────────────────────────

struct PeerEntry {
    id: u64,
    peer: Peer<RoleServer>,
    subscriptions: HashSet<String>,
}

struct Shared {
    backend: Arc<dyn Backend>,
    access: Access,
    peers: Mutex<Vec<PeerEntry>>,
    clients: AtomicUsize,
    next_id: AtomicU64,
}

impl Shared {
    fn register(&self, id: u64, peer: Peer<RoleServer>) {
        if let Ok(mut peers) = self.peers.lock() {
            peers.retain(|p| !p.peer.is_transport_closed() && p.id != id);
            peers.push(PeerEntry {
                id,
                peer,
                subscriptions: HashSet::new(),
            });
        }
    }

    fn subscribe(&self, id: u64, uri: String, on: bool) {
        if let Ok(mut peers) = self.peers.lock()
            && let Some(p) = peers.iter_mut().find(|p| p.id == id)
        {
            if on {
                p.subscriptions.insert(uri);
            } else {
                p.subscriptions.remove(&uri);
            }
        }
    }

    fn call(&self, client: &str, name: &str, args: Json) -> Result<Output, String> {
        if name == "syntax_guide" {
            return Ok(Output::Text(tools::syntax_guide())); // needs no workspace
        }
        let ws = self
            .backend
            .workspace()
            .ok_or("no workspace is open in nodio")?;
        let locale = self.backend.locale();
        let (out, write) = tools::call(
            &tools::Ctx {
                ws: &ws,
                locale: &locale,
                access: self.access,
            },
            name,
            args,
        )?;
        if let Some(w) = &write {
            self.backend.on_write(client, w);
        }
        Ok(out)
    }
}

// ───────────────────────────── the MCP handler ─────────────────────────────

/// One per session (rmcp creates a handler per session in session mode).
#[derive(Clone)]
struct Handler {
    shared: Arc<Shared>,
    id: u64,
}

fn tool_list(access: Access) -> Vec<Tool> {
    tools::definitions()
        .into_iter()
        .filter(|d| access == Access::ReadWrite || !d.write)
        .map(|d| {
            let schema = match d.schema {
                Json::Object(m) => m,
                _ => serde_json::Map::new(),
            };
            let annotations = rmcp::model::ToolAnnotations::new()
                .read_only(!d.write)
                .destructive(false)
                .open_world(false);
            Tool::new(d.name, d.description, Arc::new(schema)).with_annotations(annotations)
        })
        .collect()
}

const INSTRUCTIONS: &str = "nodio is a Markdown note app. This server exposes the notes of the workspace open in nodio: paths are relative to the workspace root and end in .md; notes are also resources (nodio://note/<path>).

Notes can hold computed tables, inline formulas and charts, all as plain Markdown text. Call syntax_guide (or read nodio://guide/syntax) before writing any of them. In short:
- A GFM table cell starting with = is an Excel-like formula: =SUM([Amount]), =[@Price]*[@Qty], =SUMIF([Category], \"Food\", [Amount]), =PROGRESS([Done]). [Column] is a whole column by header, [@Column] the same row, B2 / B2:D5 cells and ranges, other!Column refers to another table of the note. Trailing total rows of formulas are summary rows that whole-column references skip.
- Name a table and set display formats with a comment line directly above it: <!-- nodio:table id=budget format=\"Amount: 0.00 €; Share: 0%\" -->
- Inline code starting with = in prose is evaluated: `=SUM(budget![Amount])`.
- A ```chart fenced block draws a table: type: bar|hbar|line|area|pie|donut|scatter, data: <table id>, x: <column>, y: <columns>, title: ….
After writing, fix every problem the write tool reports, or call check_note; read computed values with get_table, read_note_rendered or eval_formula.";

#[allow(
    clippy::unused_async_trait_impl,
    reason = "rmcp's handler methods are async; most of ours answer from memory"
)]
impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        let caps = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_resources_list_changed()
            .enable_resources_subscribe()
            .build();
        ServerConfig::new(caps)
            .with_server_info(Implementation::new("nodio", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    /// Versions with an `initialize` handshake and sessions (client counts, notifications).
    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(ProtocolVersion::known_up_to(&ProtocolVersion::V_2025_11_25))
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, McpError> {
        context.peer.set_peer_info(request.clone());
        self.shared.register(self.id, context.peer.clone());
        self.negotiate_initialize(&request)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(tool_list(
            self.shared.access,
        )))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let name = request.name.to_string();
        if !tools::definitions().iter().any(|d| d.name == name) {
            return Err(McpError::invalid_params(
                format!("unknown tool: {name}"),
                None,
            ));
        }
        let client = context
            .client_info()
            .map(|i| i.title.unwrap_or(i.name))
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "An agent".into());
        let args = request.arguments.map_or(Json::Null, Json::Object);
        let shared = self.shared.clone();
        let res = tokio::task::spawn_blocking(move || shared.call(&client, &name, args))
            .await
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        Ok(match res {
            Ok(Output::Text(s)) => CallToolResult::success(vec![ContentBlock::text(s)]),
            Ok(Output::Json(v)) => CallToolResult::success(vec![ContentBlock::text(
                serde_json::to_string_pretty(&v).unwrap_or_default(),
            )]),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
        }
        .into())
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let guide = Resource::new(GUIDE_URI, "nodio syntax guide")
            .with_title("nodio syntax: computed tables, formulas, charts")
            .with_description("How to write tables with Excel-like formulas, inline formulas and charts in nodio notes")
            .with_mime_type("text/markdown");
        let Some(ws) = self.shared.backend.workspace() else {
            return Ok(ListResourcesResult::with_all_items(vec![guide]));
        };
        let idx = ws
            .index
            .read()
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        let resources = idx
            .notes
            .values()
            .map(|n| {
                Resource::new(note_uri(&n.path), n.path.clone())
                    .with_title(n.title.clone())
                    .with_mime_type("text/markdown")
                    .with_size(n.size)
            })
            .chain(std::iter::once(guide))
            .collect();
        Ok(ListResourcesResult::with_all_items(resources))
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, McpError> {
        let t = ResourceTemplate::new(format!("{NOTE_URI_PREFIX}{{path}}"), "note")
            .with_description("A note of the nodio workspace by its relative path")
            .with_mime_type("text/markdown");
        Ok(ListResourceTemplatesResult::with_all_items(vec![t]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let not_found = |m: String| McpError::resource_not_found(m, None);
        if request.uri == GUIDE_URI {
            return Ok(ReadResourceResult::new(vec![
                ResourceContents::text(tools::syntax_guide(), request.uri)
                    .with_mime_type("text/markdown"),
            ])
            .into());
        }
        let rel = uri_path(&request.uri)
            .ok_or_else(|| not_found(format!("unknown resource: {}", request.uri)))?;
        let ws = self
            .shared
            .backend
            .workspace()
            .ok_or_else(|| not_found("no workspace is open in nodio".into()))?;
        let rel = tools::existing_note(&ws, &rel).map_err(not_found)?;
        let text = ws.read_note(&rel).map_err(not_found)?;
        Ok(ReadResourceResult::new(vec![
            ResourceContents::text(text, request.uri).with_mime_type("text/markdown"),
        ])
        .into())
    }

    async fn subscribe(
        &self,
        request: SubscribeRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<(), McpError> {
        if uri_path(&request.uri).is_none() {
            return Err(McpError::resource_not_found(
                format!("unknown resource: {}", request.uri),
                None,
            ));
        }
        self.shared.subscribe(self.id, request.uri, true);
        Ok(())
    }

    async fn unsubscribe(
        &self,
        request: UnsubscribeRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<(), McpError> {
        self.shared.subscribe(self.id, request.uri, false);
        Ok(())
    }
}

// ───────────────────────────── HTTP guard ─────────────────────────────

/// Host / Origin / token checks for every request (SPEC §11.5).
pub fn check_request(headers: &HeaderMap, token: &str) -> Result<(), (StatusCode, &'static str)> {
    // Browsers always send Origin on cross-origin and POST requests: no browser may talk to us
    // (DNS rebinding, drive-by pages).
    if headers.contains_key(header::ORIGIN) {
        return Err((
            StatusCode::FORBIDDEN,
            "Forbidden: browser origins are not allowed",
        ));
    }
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let name = host
        .rsplit_once(':')
        .filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit()))
        .map_or(host, |(h, _)| h);
    if !(name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")) {
        return Err((StatusCode::FORBIDDEN, "Forbidden: invalid Host"));
    }
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let given = auth
        .split_once(' ')
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map_or("", |(_, t)| t.trim());
    if given.is_empty() || !ct_eq(given.as_bytes(), token.as_bytes()) {
        return Err((
            StatusCode::UNAUTHORIZED,
            "Unauthorized: a valid Authorization: Bearer <token> header is required (nodio Settings → MCP)",
        ));
    }
    Ok(())
}

async fn guard(
    State(token): State<Arc<String>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    match check_request(req.headers(), &token) {
        Ok(()) => next.run(req).await,
        Err((status, msg)) => {
            let mut r = (status, msg).into_response();
            if status == StatusCode::UNAUTHORIZED {
                r.headers_mut()
                    .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            }
            r
        }
    }
}

// ───────────────────────────── running server ─────────────────────────────

pub struct Running {
    pub port: u16,
    shared: Arc<Shared>,
    rt: tokio::runtime::Handle,
    stop: Box<dyn Fn() + Send + Sync>,
    thread: Option<JoinHandle<()>>,
}

fn bind(port: u16) -> Result<TcpListener, String> {
    let ip = Ipv4Addr::LOCALHOST;
    if port == 0 {
        return TcpListener::bind((ip, 0)).map_err(|e| e.to_string());
    }
    let mut last = String::new();
    for p in port..=port.saturating_add(PORT_TRIES) {
        match TcpListener::bind(SocketAddr::from((ip, p))) {
            Ok(l) => return Ok(l),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!(
        "no free port in {port}–{}: {last}",
        port.saturating_add(PORT_TRIES)
    ))
}

/// Starts the server: binds 127.0.0.1 synchronously (so the port is known), then serves on a
/// dedicated thread with its own tokio runtime.
pub fn start(opts: Options, backend: Arc<dyn Backend>) -> Result<Running, String> {
    let listener = bind(opts.port)?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("nodio-mcp")
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let shared = Arc::new(Shared {
        backend,
        access: opts.access,
        peers: Mutex::new(Vec::new()),
        clients: AtomicUsize::new(0),
        next_id: AtomicU64::new(1),
    });
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts(["127.0.0.1", "localhost"])
        .enforce_origin_validation()
        .with_max_request_body_bytes(MAX_BODY)
        .with_sse_keep_alive(Some(Duration::from_secs(15)));
    let ct = config.cancellation_token.clone();
    let sessions = Arc::new(LocalSessionManager::default());
    let s2 = shared.clone();
    let service = StreamableHttpService::new(
        move || {
            Ok(Handler {
                shared: s2.clone(),
                id: s2.next_id.fetch_add(1, Ordering::Relaxed),
            })
        },
        sessions.clone(),
        config,
    );
    let router = axum::Router::new().route_service("/mcp", service).layer(
        axum::middleware::from_fn_with_state(Arc::new(opts.token), guard),
    );
    let handle = rt.handle().clone();
    let (ct_serve, ct_stop, s3) = (ct.clone(), ct.clone(), shared.clone());
    let thread = std::thread::Builder::new()
        .name("nodio-mcp".into())
        .spawn(move || {
            rt.block_on(async move {
                let listener = match tokio::net::TcpListener::from_std(listener) {
                    Ok(l) => l,
                    Err(e) => {
                        eprintln!("nodio mcp: {e}");
                        return;
                    }
                };
                tokio::spawn(count_clients(sessions, s3, ct.clone().cancelled_owned()));
                let serve = axum::serve(listener, router)
                    .with_graceful_shutdown(async move { ct_serve.cancelled().await });
                // Long-lived SSE streams must not hold the shutdown up.
                let deadline = async {
                    ct.cancelled().await;
                    tokio::time::sleep(Duration::from_millis(300)).await;
                };
                tokio::select! {
                    r = serve => if let Err(e) = r { eprintln!("nodio mcp: {e}") },
                    () = deadline => {}
                }
            });
            rt.shutdown_timeout(Duration::from_millis(500));
        })
        .map_err(|e| e.to_string())?;
    Ok(Running {
        port,
        shared,
        rt: handle,
        stop: Box::new(move || ct_stop.cancel()),
        thread: Some(thread),
    })
}

/// Polls the session manager: connected clients = live sessions.
async fn count_clients(
    sessions: Arc<LocalSessionManager>,
    shared: Arc<Shared>,
    cancelled: impl std::future::Future<Output = ()>,
) {
    tokio::pin!(cancelled);
    let mut last = 0;
    loop {
        tokio::select! {
            () = &mut cancelled => break,
            () = tokio::time::sleep(Duration::from_millis(750)) => {}
        }
        let n = sessions.sessions.read().await.len();
        if n != last {
            last = n;
            shared.clients.store(n, Ordering::Relaxed);
            if let Ok(mut peers) = shared.peers.lock() {
                peers.retain(|p| !p.peer.is_transport_closed());
            }
            shared.backend.on_clients(n);
        }
    }
}

impl Running {
    pub fn clients(&self) -> usize {
        self.shared.clients.load(Ordering::Relaxed)
    }

    /// Tells connected clients what changed: `notifications/resources/list_changed` when the
    /// set of notes changed (or the workspace switched), `notifications/resources/updated` for
    /// subscribed notes.
    pub fn notify(&self, changed: &[String], list_changed: bool) {
        let targets: Vec<(Peer<RoleServer>, Vec<String>)> = match self.shared.peers.lock() {
            Ok(mut peers) => {
                peers.retain(|p| !p.peer.is_transport_closed());
                peers
                    .iter()
                    .map(|p| {
                        (
                            p.peer.clone(),
                            changed
                                .iter()
                                .map(|c| note_uri(c))
                                .filter(|u| p.subscriptions.contains(u))
                                .collect::<Vec<_>>(),
                        )
                    })
                    .filter(|(_, uris)| list_changed || !uris.is_empty())
                    .collect()
            }
            Err(_) => return,
        };
        if targets.is_empty() {
            return;
        }
        self.rt.spawn(async move {
            for (peer, uris) in targets {
                if list_changed {
                    let _ = peer.notify_resource_list_changed().await;
                }
                for uri in uris {
                    let _ = peer
                        .notify_resource_updated(ResourceUpdatedNotificationParam::new(uri))
                        .await;
                }
            }
        });
    }

    /// Stops listening and closes every session; waits for the server thread (bounded).
    pub fn stop(mut self) {
        (self.stop)();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        (self.stop)();
    }
}
