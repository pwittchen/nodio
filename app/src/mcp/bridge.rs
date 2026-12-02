//! `nodio mcp`: a stdio ↔ Streamable HTTP bridge for MCP clients that only speak stdio
//! (SPEC §4.6). Reads the port and token of the running app from `~/.nodio/mcp.json`, forwards
//! each newline-delimited JSON-RPC message from stdin as a POST to `/mcp` and writes every
//! JSON-RPC message of the response (JSON or SSE) as one line to stdout. Server-initiated
//! notifications arrive over a GET SSE stream opened after `initialize`.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value as Json, json};

use super::token::{self, Endpoint};

pub const NOT_RUNNING: &str =
    "nodio is not running or its MCP server is off — turn it on in Settings → Integrations";

type Out = Arc<Mutex<Box<dyn Write + Send>>>;

fn emit(out: &Out, msg: &Json) {
    if let Ok(mut o) = out.lock() {
        let _ = writeln!(o, "{msg}");
        let _ = o.flush();
    }
}

fn rpc_error(out: &Out, id: &Json, message: &str) {
    if !id.is_null() {
        emit(
            out,
            &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32603, "message": message } }),
        );
    }
}

/// Reads an SSE stream, emitting the JSON of every `data:` event.
fn forward_sse(reader: impl Read, out: &Out, mut on_message: impl FnMut(&Json)) {
    let mut data = String::new();
    for line in BufReader::new(reader).lines() {
        let Ok(line) = line else { break };
        if line.is_empty() {
            if !data.is_empty() {
                if let Ok(msg) = serde_json::from_str::<Json>(&data) {
                    on_message(&msg);
                    emit(out, &msg);
                }
                data.clear();
            }
            continue;
        }
        if let Some(d) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(d.strip_prefix(' ').unwrap_or(d));
        }
    }
    if let Ok(msg) = serde_json::from_str::<Json>(&data) {
        on_message(&msg);
        emit(out, &msg);
    }
}

struct Bridge {
    agent: ureq::Agent,
    url: String,
    auth: String,
    session: Option<String>,
    protocol: Option<String>,
    out: Out,
}

enum Sent {
    Ok,
    /// The app is gone: stop.
    Unreachable,
}

impl Bridge {
    fn new(ep: &Endpoint, out: Out) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(3)))
            .build()
            .new_agent();
        Bridge {
            agent,
            url: format!("http://127.0.0.1:{}/mcp", ep.port),
            auth: format!("Bearer {}", ep.token),
            session: None,
            protocol: None,
            out,
        }
    }

    fn send(&mut self, line: &str) -> Sent {
        let msg: Json = match serde_json::from_str(line) {
            Ok(m) => m,
            Err(e) => {
                emit(
                    &self.out,
                    &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("parse error: {e}") } }),
                );
                return Sent::Ok;
            }
        };
        let id = msg.get("id").cloned().unwrap_or(Json::Null);
        let is_init = msg.get("method").and_then(Json::as_str) == Some("initialize");
        let mut req = self
            .agent
            .post(&self.url)
            .header("Authorization", &self.auth)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        if let Some(s) = &self.session {
            req = req.header("Mcp-Session-Id", s);
        }
        if let Some(v) = &self.protocol {
            req = req.header("MCP-Protocol-Version", v);
        }
        let resp = match req.send(msg.to_string().as_bytes()) {
            Ok(r) => r,
            Err(e) if is_unreachable(&e) => return Sent::Unreachable,
            Err(e) => {
                rpc_error(&self.out, &id, &format!("nodio: {e}"));
                return Sent::Ok;
            }
        };
        let status = resp.status().as_u16();
        if is_init {
            self.session = resp
                .headers()
                .get("mcp-session-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
        }
        let ctype = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut body = resp.into_body();
        if !(200..300).contains(&status) {
            let text = body.read_to_string().unwrap_or_default();
            let hint = if status == 401 {
                " (the token changed? restart the MCP client)"
            } else {
                ""
            };
            rpc_error(
                &self.out,
                &id,
                &format!("nodio: HTTP {status}{hint}: {}", text.trim()),
            );
            return Sent::Ok;
        }
        let mut protocol = None;
        let mut capture = |m: &Json| {
            if is_init {
                protocol = m
                    .pointer("/result/protocolVersion")
                    .and_then(Json::as_str)
                    .map(str::to_string);
            }
        };
        if ctype.starts_with("text/event-stream") {
            forward_sse(body.into_reader(), &self.out, &mut capture);
        } else if ctype.starts_with("application/json")
            && let Ok(m) = serde_json::from_reader::<_, Json>(body.into_reader())
        {
            // A batch answer is forwarded message by message.
            for m in m.as_array().cloned().unwrap_or_else(|| vec![m]) {
                capture(&m);
                emit(&self.out, &m);
            }
        }
        if is_init {
            self.protocol = protocol;
        }
        // Once the handshake is complete, listen for server notifications.
        if msg.get("method").and_then(Json::as_str) == Some("notifications/initialized") {
            self.listen();
        }
        Sent::Ok
    }

    /// The GET stream for server-initiated notifications (resource list changes).
    fn listen(&self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let req = self
            .agent
            .get(&self.url)
            .header("Authorization", &self.auth)
            .header("Accept", "text/event-stream")
            .header("Mcp-Session-Id", &session);
        let req = match &self.protocol {
            Some(v) => req.header("MCP-Protocol-Version", v),
            None => req,
        };
        let out = self.out.clone();
        std::thread::spawn(move || {
            let Ok(resp) = req.call() else { return };
            if resp.status().is_success() {
                forward_sse(resp.into_body().into_reader(), &out, |_| {});
            }
        });
    }

    fn close(&self) {
        if let Some(s) = &self.session {
            let _ = self
                .agent
                .delete(&self.url)
                .header("Authorization", &self.auth)
                .header("Mcp-Session-Id", s)
                .call();
        }
    }
}

fn is_unreachable(e: &ureq::Error) -> bool {
    match e {
        ureq::Error::Io(io) => matches!(
            io.kind(),
            std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::NotConnected
        ),
        ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => true,
        _ => false,
    }
}

pub fn run() -> i32 {
    let Some(ep) = token::read_endpoint() else {
        eprintln!("{NOT_RUNNING}");
        return 1;
    };
    run_with(&ep, std::io::stdin().lock(), Box::new(std::io::stdout()))
}

/// The bridge loop: `input` lines → the server, responses → `out`. Returns the exit code.
pub fn run_with(ep: &Endpoint, input: impl BufRead, out: Box<dyn Write + Send>) -> i32 {
    // Fail fast with a clear message when nothing listens on the port.
    if std::net::TcpStream::connect_timeout(
        &([127, 0, 0, 1], ep.port).into(),
        Duration::from_secs(2),
    )
    .is_err()
    {
        eprintln!("{NOT_RUNNING}");
        return 1;
    }
    let mut bridge = Bridge::new(ep, Arc::new(Mutex::new(out)));
    for line in input.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Sent::Unreachable = bridge.send(&line) {
            eprintln!("{NOT_RUNNING}");
            return 1;
        }
    }
    bridge.close();
    0
}
