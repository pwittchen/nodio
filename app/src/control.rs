//! The app's control socket (SPEC §4.7): `nodio open` asks the running app to come to the front
//! and open a note or a workspace. A Unix socket in `~/.nodio/` (owner-only), one JSON request
//! per connection, answered with `ok` or `error: …`. Also `Install Command Line Tool…`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::config;

/// What `nodio open` asks for: a workspace folder and / or a note in it (workspace-relative).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRequest {
    pub workspace: Option<String>,
    pub note: Option<String>,
}

/// The request the UI hasn't picked up yet (it may still be starting).
#[derive(Default)]
pub struct Pending(pub Mutex<Option<OpenRequest>>);

pub fn socket_path() -> PathBuf {
    config::nodio_dir().join("app.sock")
}

// ───────────────────────────── app side ─────────────────────────────

/// Listens on the control socket for the app's lifetime (a background thread).
pub fn serve(app: &AppHandle) {
    let path = socket_path();
    if UnixStream::connect(&path).is_ok() {
        // Another nodio is listening; leave it be.
        return;
    }
    let _ = std::fs::create_dir_all(config::nodio_dir());
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("nodio: control socket {}: {e}", path.display());
            return;
        }
    };
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    let app = app.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            handle(&app, &stream);
        }
    });
}

fn handle(app: &AppHandle, stream: &UnixStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    let reply = match reader.read_line(&mut line) {
        Ok(_) => match serde_json::from_str::<OpenRequest>(line.trim()) {
            Ok(req) => {
                if let Ok(mut p) = app.state::<Pending>().0.lock() {
                    *p = Some(req);
                }
                bring_to_front(app);
                let _ = app.emit("cli://open", ());
                "ok".to_string()
            }
            Err(e) => format!("error: {e}"),
        },
        Err(e) => format!("error: {e}"),
    };
    let mut w = stream;
    let _ = writeln!(w, "{reply}");
}

pub(crate) fn bring_to_front(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.show();
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// The UI takes the pending request (at startup and on `cli://open`).
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "Tauri commands take `State` by value"
)]
pub fn cli_pending(pending: tauri::State<'_, Pending>) -> Option<OpenRequest> {
    pending.0.lock().ok()?.take()
}

// ───────────────────────────── CLI side ─────────────────────────────

/// Brings nodio to the front, opening `note` (workspace-relative) of `workspace`; launches the
/// app when it isn't running.
pub fn open_in_app(workspace: Option<&Path>, note: Option<&str>) -> Result<(), String> {
    let req = OpenRequest {
        workspace: workspace.map(|p| p.display().to_string()),
        note: note.map(str::to_string),
    };
    let line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
    if let Ok(reply) = send(&line) {
        return check_reply(&reply);
    }
    launch()?;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        std::thread::sleep(Duration::from_millis(150));
        match send(&line) {
            Ok(reply) => return check_reply(&reply),
            Err(_) if Instant::now() < deadline => {}
            Err(_) => {
                return Err("nodio started but didn't answer — is it showing a dialog?".into());
            }
        }
    }
}

fn send(line: &str) -> std::io::Result<String> {
    let mut s = UnixStream::connect(socket_path())?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    writeln!(s, "{line}")?;
    let mut reply = String::new();
    BufReader::new(&s).read_line(&mut reply)?;
    Ok(reply.trim().to_string())
}

fn check_reply(reply: &str) -> Result<(), String> {
    match reply.strip_prefix("error: ") {
        Some(e) => Err(e.to_string()),
        None if reply == "ok" => Ok(()),
        None => Err(format!("unexpected answer from nodio: {reply}")),
    }
}

/// The `.app` bundle this binary belongs to, if any.
fn app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

fn launch() -> Result<(), String> {
    let mut cmd = std::process::Command::new("open");
    match app_bundle() {
        Some(bundle) => cmd.arg(bundle),
        None => cmd.args(["-b", "com.github.pwittchen.nodio"]),
    };
    let status = cmd
        .status()
        .map_err(|e| format!("couldn't start nodio: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("couldn't start nodio (is it installed in /Applications?)".into())
    }
}

// ───────────────────────────── install ─────────────────────────────

/// Where `Install Command Line Tool…` links the binary.
const LINK: &str = "/usr/local/bin/nodio";

/// Links `/usr/local/bin/nodio` to this binary (asking for an administrator password when the
/// folder isn't writable). Returns a message for a toast.
#[tauri::command]
pub async fn install_cli() -> Result<String, String> {
    let exe = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|e| e.to_string())?;
    let link = Path::new(LINK);
    if std::fs::read_link(link).is_ok_and(|t| t == exe) {
        return Ok(format!("The nodio command is already installed in {LINK}"));
    }
    if link.exists() && !std::fs::symlink_metadata(link).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("{LINK} exists and isn't a link — remove it first"));
    }
    let direct = (|| -> std::io::Result<()> {
        std::fs::create_dir_all("/usr/local/bin")?;
        let _ = std::fs::remove_file(link);
        std::os::unix::fs::symlink(&exe, link)
    })();
    if direct.is_err() {
        let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "'\\''"));
        let shell = format!(
            "mkdir -p /usr/local/bin && ln -sfn {} {}",
            quote(&exe),
            quote(link)
        );
        let script = format!(
            "do shell script \"{}\" with prompt \"nodio wants to install the nodio command in /usr/local/bin.\" with administrator privileges",
            shell.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let out = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr);
            if msg.contains("-128") {
                return Err("Installation cancelled".into());
            }
            return Err(format!(
                "Couldn't install the nodio command: {}",
                msg.trim()
            ));
        }
    }
    Ok(format!(
        "Installed the nodio command in {LINK} — run `nodio help` in a terminal"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        assert!(check_reply("ok").is_ok());
        assert_eq!(check_reply("error: boom"), Err("boom".into()));
        assert!(check_reply("what").is_err());
    }

    #[test]
    fn request_round_trips_as_one_json_line() {
        let r = OpenRequest {
            workspace: Some("/tmp/notes".into()),
            note: Some("work/Ideas.md".into()),
        };
        let line = serde_json::to_string(&r).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<OpenRequest>(&line).unwrap(), r);
        assert_eq!(
            serde_json::from_str::<OpenRequest>("{}").unwrap(),
            OpenRequest::default()
        );
    }
}
