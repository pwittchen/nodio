//! The app's control socket (SPEC §4.7): `nodio open` asks the running app to come to the front
//! and open a note or a workspace. A Unix socket in `~/.nodio/` (owner-only), one JSON request
//! per connection, answered with `ok` or `error: …`. Also `Install Command Line Tool…`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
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

/// What became of Install / Uninstall Command Line Tool….
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CliOutcome {
    Installed,
    AlreadyInstalled,
    Uninstalled,
    NotInstalled,
    Cancelled,
}

/// Whether the menu currently offers Uninstall (rebuilt only when that changes).
static MENU_CLI_INSTALLED: AtomicBool = AtomicBool::new(false);

fn this_exe() -> Result<PathBuf, String> {
    std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|e| format!("Couldn't find nodio's binary: {e}"))
}

/// A copy run from the disk image or a translocated download goes away; a link to it wouldn't last.
fn transient(exe: &Path) -> bool {
    let s = exe.to_string_lossy();
    s.starts_with("/Volumes/") || s.contains("/AppTranslocation/")
}

/// Whether `link` is a symbolic link that leads to `exe`. A link to another copy of nodio, or
/// one left dangling when nodio moved, isn't ours.
fn links_to(link: &Path, exe: &Path) -> bool {
    std::fs::symlink_metadata(link).is_ok_and(|m| m.file_type().is_symlink())
        && link.canonicalize().is_ok_and(|t| t == exe)
}

/// Whether `/usr/local/bin/nodio` runs this app: the nodio menu, the palette and Settings →
/// Terminal then offer Uninstall instead of Install. A few file system calls.
#[must_use]
pub fn installed() -> bool {
    this_exe().is_ok_and(|exe| links_to(Path::new(LINK), &exe))
}

/// The menu item for the command line tool, as it should read now.
pub fn menu_item() -> (&'static str, &'static str) {
    let on = installed();
    MENU_CLI_INSTALLED.store(on, Ordering::SeqCst);
    if on {
        ("uninstall_cli", "Uninstall Command Line Tool…")
    } else {
        ("install_cli", "Install Command Line Tool…")
    }
}

/// Rebuilds the menu and tells the UI when the link appeared or went away (after Install /
/// Uninstall, or when the window gets focus — it may have changed in a terminal).
pub fn refresh(app: &AppHandle) {
    let on = installed();
    if on == MENU_CLI_INSTALLED.load(Ordering::SeqCst) {
        return;
    }
    match crate::menu::build(app) {
        Ok(menu) => {
            let _ = app.set_menu(menu);
        }
        Err(e) => eprintln!("nodio: menu not rebuilt: {e}"),
    }
    let _ = app.emit("cli://changed", on);
}

fn quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "'\\''"))
}

/// Runs `shell` as an administrator after macOS asks for the password with `prompt`.
/// `Ok(false)` when the user cancels.
fn as_admin(shell: &str, prompt: &str, failed: &str) -> Result<bool, String> {
    let script = format!(
        "do shell script \"{}\" with prompt \"{prompt}\" with administrator privileges",
        shell.replace('\\', "\\\\").replace('"', "\\\"")
    );
    let out = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .output()
        .map_err(|e| format!("Couldn't ask for permission: {e}"))?;
    if out.status.success() {
        Ok(true)
    } else {
        let msg = String::from_utf8_lossy(&out.stderr);
        if msg.contains("-128") {
            Ok(false)
        } else {
            Err(format!("{failed}: {}", msg.trim()))
        }
    }
}

/// Links `/usr/local/bin/nodio` to this binary, asking for an administrator password when the
/// folder isn't writable.
fn install() -> Result<CliOutcome, String> {
    let exe = this_exe()?;
    if transient(&exe) {
        return Err("Move nodio to the Applications folder and open it from there first".into());
    }
    let link = Path::new(LINK);
    if links_to(link, &exe) {
        return Ok(CliOutcome::AlreadyInstalled);
    }
    if link.exists() && !std::fs::symlink_metadata(link).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("{LINK} exists and isn't a link — remove it first"));
    }
    let direct = (|| -> std::io::Result<()> {
        std::fs::create_dir_all("/usr/local/bin")?;
        let _ = std::fs::remove_file(link);
        std::os::unix::fs::symlink(&exe, link)
    })();
    if direct.is_ok() {
        return Ok(CliOutcome::Installed);
    }
    let shell = format!(
        "mkdir -p /usr/local/bin && ln -sfn {} {}",
        quote(&exe),
        quote(link)
    );
    let done = as_admin(
        &shell,
        "nodio wants to install the nodio command in /usr/local/bin.",
        "Couldn't install the nodio command",
    )?;
    Ok(if done {
        CliOutcome::Installed
    } else {
        CliOutcome::Cancelled
    })
}

/// Removes `/usr/local/bin/nodio`, only when it's this app's link, asking for an administrator
/// password when the folder isn't writable.
fn uninstall() -> Result<CliOutcome, String> {
    let exe = this_exe()?;
    let link = Path::new(LINK);
    if !links_to(link, &exe) {
        return Ok(CliOutcome::NotInstalled);
    }
    if std::fs::remove_file(link).is_ok() {
        return Ok(CliOutcome::Uninstalled);
    }
    let done = as_admin(
        &format!("rm -f {}", quote(link)),
        "nodio wants to remove the nodio command from /usr/local/bin.",
        "Couldn't remove the nodio command",
    )?;
    Ok(if done {
        CliOutcome::Uninstalled
    } else {
        CliOutcome::Cancelled
    })
}

/// Whether the `nodio` command is installed (Settings → Terminal).
#[tauri::command]
pub async fn cli_status() -> bool {
    installed()
}

/// Install Command Line Tool… (nodio menu, palette, Settings → Terminal).
#[tauri::command]
pub async fn install_cli(app: AppHandle) -> Result<CliOutcome, String> {
    let done = tauri::async_runtime::spawn_blocking(install)
        .await
        .map_err(|e| e.to_string())?;
    refresh(&app);
    done
}

/// Uninstall Command Line Tool…: removes the link, if it's this app's.
#[tauri::command]
pub async fn uninstall_cli(app: AppHandle) -> Result<CliOutcome, String> {
    let done = tauri::async_runtime::spawn_blocking(uninstall)
        .await
        .map_err(|e| e.to_string())?;
    refresh(&app);
    done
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

    #[test]
    fn transient_locations() {
        assert!(transient(Path::new(
            "/Volumes/nodio/nodio.app/Contents/MacOS/nodio"
        )));
        assert!(transient(Path::new(
            "/private/var/folders/x/AppTranslocation/1/d/nodio.app/Contents/MacOS/nodio"
        )));
        assert!(!transient(Path::new(
            "/Applications/nodio.app/Contents/MacOS/nodio"
        )));
    }

    #[test]
    fn only_a_link_to_this_binary_counts() {
        let dir = std::env::temp_dir().join(format!("nodio-cli-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let exe = dir.join("nodio");
        let other = dir.join("other");
        std::fs::write(&exe, "").unwrap();
        std::fs::write(&other, "").unwrap();
        let link = dir.join("link");
        assert!(!links_to(&link, &exe));
        std::os::unix::fs::symlink(&exe, &link).unwrap();
        assert!(links_to(&link, &exe));
        assert!(!links_to(&link, &other));
        assert!(!links_to(&exe, &exe), "a plain file isn't a link");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn outcomes_serialize_in_camel_case() {
        assert_eq!(
            serde_json::to_string(&CliOutcome::AlreadyInstalled).unwrap(),
            "\"alreadyInstalled\""
        );
    }
}
