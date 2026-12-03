//! Server-level tests: the HTTP guard and a full round trip over Streamable HTTP.

use std::sync::{Arc, Mutex, OnceLock};

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use serde_json::{Value as Json, json};

use super::server::{self, Backend, Options, check_request};
use super::tools::{Access, WriteInfo};
use super::{client_snippet, token};
use crate::workspace::Workspace;

/// Points `NODIO_HOME` at a temp dir once, so tests never touch the real `~/.nodio`.
pub fn set_home() {
    static HOME: OnceLock<tempfile::TempDir> = OnceLock::new();
    HOME.get_or_init(|| {
        let d = tempfile::tempdir().expect("temp dir");
        // SAFETY: set once, before any test of this module reads it; the value never changes.
        unsafe { std::env::set_var("NODIO_HOME", d.path()) };
        d
    });
}

fn headers(pairs: &[(header::HeaderName, &str)]) -> HeaderMap {
    let mut h = HeaderMap::new();
    for (k, v) in pairs {
        h.insert(k.clone(), HeaderValue::from_str(v).unwrap());
    }
    h
}

#[test]
fn guard_requires_token_and_rejects_browsers() {
    let t = "secret";
    let ok = [
        (header::HOST, "127.0.0.1:7339"),
        (header::AUTHORIZATION, "Bearer secret"),
    ];
    assert_eq!(check_request(&headers(&ok), t), Ok(()));
    assert_eq!(
        check_request(
            &headers(&[
                (header::HOST, "localhost:7339"),
                (header::AUTHORIZATION, "bearer secret")
            ]),
            t
        ),
        Ok(())
    );
    let code = |h: &[(header::HeaderName, &str)]| check_request(&headers(h), t).unwrap_err().0;
    assert_eq!(
        code(&[(header::HOST, "127.0.0.1:7339")]),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        code(&[
            (header::HOST, "127.0.0.1:7339"),
            (header::AUTHORIZATION, "Bearer wrong!")
        ]),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        code(&[
            (header::HOST, "127.0.0.1:7339"),
            (header::AUTHORIZATION, "Basic secret")
        ]),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        code(&[
            (header::HOST, "127.0.0.1:7339"),
            (header::AUTHORIZATION, "Bearer secret"),
            (header::ORIGIN, "http://127.0.0.1:7339")
        ]),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        code(&[
            (header::HOST, "evil.example:7339"),
            (header::AUTHORIZATION, "Bearer secret")
        ]),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        code(&[(header::AUTHORIZATION, "Bearer secret")]),
        StatusCode::FORBIDDEN
    );
}

#[test]
fn client_snippets() {
    let cc = client_snippet("claude_code", 7340, Some("abc")).unwrap();
    assert_eq!(
        cc,
        "claude mcp add --transport http nodio http://127.0.0.1:7340/mcp --header \"Authorization: Bearer abc\""
    );
    let cd: Json =
        serde_json::from_str(&client_snippet("claude_desktop", 7340, None).unwrap()).unwrap();
    assert_eq!(cd["mcpServers"]["nodio"]["args"], json!(["mcp"]));
    let http: Json =
        serde_json::from_str(&client_snippet("http", 7340, Some("abc")).unwrap()).unwrap();
    assert_eq!(
        http["mcpServers"]["nodio"]["url"],
        "http://127.0.0.1:7340/mcp"
    );
    assert_eq!(
        http["mcpServers"]["nodio"]["headers"]["Authorization"],
        "Bearer abc"
    );
    assert!(client_snippet("claude_code", 7340, None).is_err());
    assert!(client_snippet("nope", 7340, Some("abc")).is_err());
}

#[test]
fn note_uris_round_trip() {
    assert_eq!(
        server::note_uri("Projects/My budget.md"),
        "nodio://note/Projects/My%20budget.md"
    );
}

struct TestBackend {
    ws: Arc<Workspace>,
    writes: Mutex<Vec<(String, WriteInfo)>>,
}

impl Backend for TestBackend {
    fn workspace(&self) -> Option<Arc<Workspace>> {
        Some(self.ws.clone())
    }
    fn locale(&self) -> nodio_sheet::Locale {
        nodio_sheet::Locale::default()
    }
    fn on_write(&self, client: &str, write: &WriteInfo) {
        self.writes
            .lock()
            .unwrap()
            .push((client.to_string(), write.clone()));
    }
    fn on_clients(&self, _clients: usize) {}
}

struct Client {
    agent: ureq::Agent,
    url: String,
    token: String,
    session: Option<String>,
}

impl Client {
    fn post(
        &self,
        body: &Json,
        auth: Option<&str>,
        origin: Option<&str>,
    ) -> (u16, Option<String>, String) {
        let mut req = self
            .agent
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        if let Some(a) = auth {
            req = req.header("Authorization", &format!("Bearer {a}"));
        }
        if let Some(o) = origin {
            req = req.header("Origin", o);
        }
        if let Some(s) = &self.session {
            req = req
                .header("Mcp-Session-Id", s)
                .header("MCP-Protocol-Version", "2025-06-18");
        }
        let resp = req.send(body.to_string().as_bytes()).expect("request");
        let status = resp.status().as_u16();
        let session = resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let text = resp.into_body().read_to_string().unwrap_or_default();
        (status, session, text)
    }

    /// The JSON-RPC response with `id` from a JSON or SSE body.
    fn rpc(&mut self, id: u64, method: &str, params: Json) -> Json {
        let mut request = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        request["params"] = params;
        let (status, session, body) = self.post(&request, Some(&self.token.clone()), None);
        assert_eq!(status, 200, "{method}: {body}");
        if session.is_some() {
            self.session = session;
        }
        let msgs: Vec<Json> = if body.trim_start().starts_with('{') {
            vec![serde_json::from_str(&body).unwrap()]
        } else {
            body.lines()
                .filter_map(|l| l.strip_prefix("data:"))
                .filter_map(|d| serde_json::from_str(d.trim()).ok())
                .collect()
        };
        msgs.into_iter()
            .find(|m| m["id"] == json!(id))
            .unwrap_or_else(|| panic!("no response to {method}: {body}"))
    }
}

#[test]
fn http_round_trip() {
    set_home();
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("Budget.md"),
        "# Budget\n\n| Item | Amount |\n|---|---:|\n| Rent | 1200 |\n| Total | =SUM([Amount]) |\n",
    )
    .unwrap();
    let ws = Workspace::open(d.path()).unwrap();
    let backend = Arc::new(TestBackend {
        ws,
        writes: Mutex::new(Vec::new()),
    });
    let tok = token::generate();
    let running = server::start(
        Options {
            port: 0,
            token: tok.clone(),
            access: Access::ReadWrite,
        },
        backend.clone(),
    )
    .unwrap();
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .build()
        .new_agent();
    let mut c = Client {
        agent,
        url: format!("http://127.0.0.1:{}/mcp", running.port),
        token: tok.clone(),
        session: None,
    };

    // Guard: no token, wrong token, browser origin.
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "Claude", "version": "1.0" } } });
    assert_eq!(c.post(&init, None, None).0, 401);
    assert_eq!(c.post(&init, Some("0000"), None).0, 401);
    assert_eq!(
        c.post(&init, Some(&tok), Some("http://evil.example")).0,
        403
    );

    let r = c.rpc(1, "initialize", init["params"].clone());
    assert_eq!(r["result"]["serverInfo"]["name"], "nodio");
    let instructions = r["result"]["instructions"].as_str().unwrap();
    assert!(
        instructions.contains("syntax_guide") && instructions.contains("```chart"),
        "{instructions}"
    );
    assert!(
        r["result"]["capabilities"]["resources"]["listChanged"]
            .as_bool()
            .unwrap()
    );
    assert!(c.session.is_some(), "session id");
    let (status, _, _) = c.post(
        &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        Some(&tok),
        None,
    );
    assert_eq!(status, 202);

    let r = c.rpc(2, "tools/list", json!({}));
    let names: Vec<&str> = r["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(
        names.contains(&"read_note") && names.contains(&"create_note"),
        "{names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|n| n.contains("delete") || n.contains("trash"))
    );

    let r = c.rpc(
        3,
        "tools/call",
        json!({ "name": "read_note", "arguments": { "path": "Budget.md" } }),
    );
    assert_eq!(
        r["result"]["content"][0]["text"].as_str().unwrap(),
        std::fs::read_to_string(d.path().join("Budget.md")).unwrap()
    );

    let r = c.rpc(
        4,
        "tools/call",
        json!({ "name": "read_note", "arguments": { "path": "../etc/passwd.md" } }),
    );
    assert_eq!(r["result"]["isError"], true);

    let r = c.rpc(5, "tools/call", json!({ "name": "append_to_note", "arguments": { "path": "Budget.md", "content": "Done." } }));
    assert_ne!(r["result"]["isError"], true, "{r}");
    let writes = backend.writes.lock().unwrap().clone();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].0, "Claude");
    assert_eq!(writes[0].1.title, "Budget");

    let r = c.rpc(6, "resources/list", json!({}));
    assert_eq!(r["result"]["resources"][0]["uri"], "nodio://note/Budget.md");
    let r = c.rpc(
        7,
        "resources/read",
        json!({ "uri": "nodio://note/Budget.md" }),
    );
    assert!(
        r["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .ends_with("Done.\n")
    );

    // Teaching agents the syntax: instructions, the guide (tool + resource), checks.
    let r = c.rpc(
        8,
        "tools/call",
        json!({ "name": "syntax_guide", "arguments": {} }),
    );
    let guide = r["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        guide.contains("SUMIF(range, criterion[, sum_range])"),
        "{guide}"
    );
    assert!(guide.contains("```chart"));
    let r = c.rpc(
        9,
        "resources/read",
        json!({ "uri": "nodio://guide/syntax" }),
    );
    assert_eq!(r["result"]["contents"][0]["text"].as_str().unwrap(), guide);
    let r = c.rpc(10, "resources/list", json!({}));
    assert!(
        r["result"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["uri"] == "nodio://guide/syntax")
    );
    let draft = "| Item | Amount |\n|---|---|\n| a | 2 |\n| Total | =SUM([Amout]) |\n";
    let r = c.rpc(
        11,
        "tools/call",
        json!({ "name": "check_note", "arguments": { "content": draft } }),
    );
    let report: Json =
        serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["problems"][0]["line"], 4);
    assert_eq!(
        report["problems"][0]["location"],
        "table1!B2 (column \"Amount\", summary row 2)"
    );
    let r = c.rpc(12, "tools/call", json!({ "name": "update_note", "arguments": { "path": "Budget.md", "content": format!("# Budget\n\n{draft}") } }));
    let text = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("Saved Budget.md\nCheck: 1 table, 0 charts, 0 inline formulas — 1 problem. Fix them:\n- line 6: table1!B2"), "{text}");
    assert!(
        text.contains("#REF!") && text.contains("(in `=SUM([Amout])`)"),
        "{text}"
    );
    let r = c.rpc(13, "tools/call", json!({ "name": "create_note", "arguments": { "folder": "", "title": "Plain", "content": "# Plain\n\nNo tables." } }));
    let created: Json =
        serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(created.get("check").is_none(), "{created}");

    running.notify(&["Budget.md".into()], true);
    running.stop();
    assert!(
        std::net::TcpStream::connect((
            "127.0.0.1",
            c.url
                .split(':')
                .nth(2)
                .unwrap()
                .trim_end_matches("/mcp")
                .parse::<u16>()
                .unwrap()
        ))
        .is_err()
    );
}

#[test]
fn read_mode_hides_write_tools() {
    set_home();
    let d = tempfile::tempdir().unwrap();
    let ws = Workspace::open(d.path()).unwrap();
    let backend = Arc::new(TestBackend {
        ws,
        writes: Mutex::new(Vec::new()),
    });
    let tok = token::generate();
    let running = server::start(
        Options {
            port: 0,
            token: tok.clone(),
            access: Access::Read,
        },
        backend,
    )
    .unwrap();
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut c = Client {
        agent,
        url: format!("http://127.0.0.1:{}/mcp", running.port),
        token: tok,
        session: None,
    };
    c.rpc(1, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }));
    let r = c.rpc(2, "tools/list", json!({}));
    let names: Vec<&str> = r["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"get_table"));
    assert!(!names.contains(&"update_note"), "{names:?}");
    let r = c.rpc(
        3,
        "tools/call",
        json!({ "name": "create_note", "arguments": { "folder": "", "title": "x" } }),
    );
    assert_eq!(r["result"]["isError"], true);
    assert!(!d.path().join("x.md").exists());
    running.stop();
}

/// A `Write` the test can read back.
#[derive(Clone, Default)]
struct Buf(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn stdio_bridge_proxies_json_rpc_lines() {
    set_home();
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("Note.md"), "# Note\n\nHello\n").unwrap();
    let ws = Workspace::open(d.path()).unwrap();
    let backend = Arc::new(TestBackend {
        ws,
        writes: Mutex::new(Vec::new()),
    });
    let tok = token::generate();
    let running = server::start(
        Options {
            port: 0,
            token: tok.clone(),
            access: Access::Read,
        },
        backend,
    )
    .unwrap();
    let ep = token::Endpoint {
        port: running.port,
        token: tok,
        pid: std::process::id(),
    };
    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "bridge-test", "version": "1" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "read_note", "arguments": { "path": "Note.md" } } }),
    ]
    .map(|m| m.to_string())
    .join("\n")
        + "\nnot json\n";
    let buf = Buf::default();
    assert_eq!(
        super::bridge::run_with(&ep, std::io::Cursor::new(input), Box::new(buf.clone())),
        0
    );
    let out = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let msgs: Vec<Json> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect();
    let by_id = |id: Json| {
        msgs.iter()
            .find(|m| m["id"] == id)
            .unwrap_or_else(|| panic!("no {id} in {out}"))
    };
    assert_eq!(by_id(json!(1))["result"]["serverInfo"]["name"], "nodio");
    assert_eq!(
        by_id(json!(2))["result"]["content"][0]["text"],
        "# Note\n\nHello\n"
    );
    assert_eq!(by_id(Json::Null)["error"]["code"], -32700);
    running.stop();
    // Nothing listens: a clear failure. Not the freed port: servers of tests running in
    // parallel may get it again. Port 1 is privileged and outside the ephemeral range.
    let down = token::Endpoint { port: 1, ..ep };
    assert_eq!(
        super::bridge::run_with(
            &down,
            std::io::Cursor::new(String::new()),
            Box::new(Buf::default())
        ),
        1
    );
}
