//! App updates against GitHub Releases (SPEC §5.12), as in kayet, and the one other network
//! use: downloading remote images on request. A generic User-Agent is sent; nothing personal.
//!
//! A check looks up the latest published release of `pwittchen/nodio`; when it is newer than
//! the running app the frontend offers Update / Skip This Version / Later. Installing
//! downloads the release's `.dmg` for this Mac's architecture, checks that the app inside has
//! a valid signature from the same Developer ID team as the running one, swaps the app bundle
//! in place (asking for an administrator password when its folder isn't writable, restoring
//! the old bundle on failure) and lets the frontend restart nodio. Disk-image and signature
//! work goes through the system's `hdiutil`, `codesign` and `ditto`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

const LATEST_RELEASE: &str = "https://api.github.com/repos/pwittchen/nodio/releases/latest";

/// Delay before the first automatic check, so it never competes with startup.
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(10);
/// How often a long-running nodio checks again.
const CHECK_INTERVAL: Duration = Duration::from_hours(24);
/// The largest `.dmg` an update downloads.
const MAX_DMG: u64 = 500 * 1024 * 1024;

/// Set while a check or an install is in progress, so they never overlap.
static BUSY: AtomicBool = AtomicBool::new(false);

/// The newer release last offered to the frontend, until it is installed.
static OFFERED: Mutex<Option<Release>> = Mutex::new(None);

/// What a check found. Background checks only emit `Available` (as `update://checked`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Checked {
    Available {
        version: String,
        current: String,
        /// The release's GitHub page (the fallback when nodio can't update itself).
        page: String,
    },
    UpToDate {
        current: String,
    },
}

/// What became of `install`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstallOutcome {
    /// The new version is in place; the frontend restarts into it.
    Installed,
    /// The administrator password prompt was cancelled.
    Cancelled,
    /// nodio can't replace itself (not a signed bundle, run from a disk image or a translocated
    /// copy, no `.dmg` for this architecture): the frontend opens the release page instead.
    Download,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Version without the leading `v`, e.g. `0.3.0`.
    pub version: String,
    pub page: String,
    /// Download URL of the release's `.dmg` for this Mac's architecture.
    pub dmg: Option<String>,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .user_agent("nodio")
        .https_only(true)
        .build()
        .into()
}

/// Checks once ~10s after launch and then daily while `[updates] check_automatically` is on;
/// a newer, not skipped release is emitted as `update://checked`. Development builds never check.
pub fn start_background_checks(app: &AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK_DELAY);
        loop {
            let updates = app.state::<AppState>().config().updates;
            if updates.check_automatically
                && let Ok(found @ Checked::Available { .. }) = check(&app)
                && !matches!(&found, Checked::Available { version, .. } if *version == updates.skipped_version)
            {
                let _ = app.emit("update://checked", found);
            }
            std::thread::sleep(CHECK_INTERVAL);
        }
    });
}

/// Looks for a newer release (blocking). A manual check ignores a skipped version.
pub fn check(app: &AppHandle) -> Result<Checked, String> {
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("An update is already being checked or installed.".into());
    }
    let release = latest_release();
    BUSY.store(false, Ordering::SeqCst);
    let release = release.map_err(|e| format!("Could not check for updates: {e}"))?;
    let current = app.package_info().version.to_string();
    if !is_newer(&release.version, &current) {
        return Ok(Checked::UpToDate { current });
    }
    let found = Checked::Available {
        version: release.version.clone(),
        current,
        page: release.page.clone(),
    };
    if let Ok(mut offered) = OFFERED.lock() {
        *offered = Some(release);
    }
    Ok(found)
}

/// Installs the release last offered in place of the running app (blocking).
pub fn install() -> Result<InstallOutcome, String> {
    let release = OFFERED
        .lock()
        .ok()
        .and_then(|o| o.clone())
        .ok_or("No update to install — check for updates first.")?;
    let target = installed_bundle()
        .zip(release.dmg.as_deref())
        .and_then(|(bundle, dmg)| Some((team_identifier(&bundle)?, bundle, dmg)));
    let Some((team, bundle, dmg)) = target else {
        return Ok(InstallOutcome::Download);
    };
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("An update is already being checked or installed.".into());
    }
    let result = install_from(dmg, &bundle, &team);
    BUSY.store(false, Ordering::SeqCst);
    let installed = result?;
    if installed {
        if let Ok(mut offered) = OFFERED.lock() {
            *offered = None;
        }
        Ok(InstallOutcome::Installed)
    } else {
        Ok(InstallOutcome::Cancelled)
    }
}

fn latest_release() -> Result<Release, String> {
    let mut resp = agent(Duration::from_secs(15))
        .get(LATEST_RELEASE)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    let json = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    parse_release(&json, std::env::consts::ARCH)
}

/// Parses the latest release; `arch` (`aarch64` or `x86_64`) picks `nodio-macos-<arch>.dmg`,
/// so an update never swaps in an app built for the other architecture.
fn parse_release(json: &str, arch: &str) -> Result<Release, String> {
    let release: GitHubRelease =
        serde_json::from_str(json).map_err(|e| format!("unexpected response: {e}"))?;
    let version = release.tag_name.trim_start_matches('v').to_string();
    if parse_version(&version).is_none() {
        return Err(format!("unexpected release tag {}", release.tag_name));
    }
    let dmg_name = format!("nodio-macos-{arch}.dmg");
    let dmg = release
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(&dmg_name))
        .map(|a| a.browser_download_url);
    Ok(Release {
        version,
        page: release.html_url,
        dmg,
    })
}

/// Parses `X.Y.Z` (an optional leading `v` is ignored); anything else, e.g. a pre-release tag,
/// is not a version an update offers.
fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse().ok();
    let parsed = (next()?, next()?, next()?);
    parts.next().is_none().then_some(parsed)
}

/// Whether `candidate` is a later version than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(candidate), Some(current)) => candidate > current,
        _ => false,
    }
}

/// The running `.app` bundle, if nodio runs from one it can replace (not from a disk image or
/// App Translocation's read-only copy).
fn installed_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    replaceable_bundle(&exe)
}

fn replaceable_bundle(exe: &Path) -> Option<PathBuf> {
    let bundle = exe.parent()?.parent()?.parent()?;
    let is_app = bundle.extension().is_some_and(|e| e == "app");
    let path = bundle.to_string_lossy();
    let movable = !path.contains("/AppTranslocation/") && !path.starts_with("/Volumes/");
    (is_app && movable).then(|| bundle.to_path_buf())
}

/// The Developer ID team that signed `app`, or None if it isn't signed by one.
fn team_identifier(app: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/codesign")
        .args(["--display", "--verbose=2"])
        .arg(app)
        .output()
        .ok()?;
    // codesign prints the signature details to stderr.
    parse_team(&String::from_utf8_lossy(&out.stderr))
}

fn parse_team(details: &str) -> Option<String> {
    details
        .lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "not set")
        .map(String::from)
}

/// Quits nodio and starts it again from its bundle — after an update, the new version.
///
/// Tauri's own restart runs `open -n` while this process is still alive, so for a moment two
/// instances run and the Dock shows two nodio icons (the old one's bundle is already gone).
/// Instead a detached shell waits until this process has exited and only then opens the
/// bundle, so the new version is the only nodio, in the Dock's own nodio tile. Outside a
/// bundle (development) Tauri's restart is used.
pub fn relaunch(app: &AppHandle) {
    let bundle = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.canonicalize().ok())
        .and_then(|exe| exe.parent()?.parent()?.parent().map(Path::to_path_buf))
        .filter(|b| b.extension().is_some_and(|e| e == "app"));
    let Some(bundle) = bundle else {
        app.request_restart();
        return;
    };
    let script = relaunch_script(std::process::id(), &bundle);
    let spawned = {
        use std::os::unix::process::CommandExt;
        use std::process::Stdio;
        Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
    };
    if spawned.is_ok() {
        app.exit(0);
    } else {
        app.request_restart();
    }
}

/// Waits (up to ~30s) for process `pid` to exit, then opens `bundle` through `LaunchServices`.
fn relaunch_script(pid: u32, bundle: &Path) -> String {
    format!(
        "i=0; while kill -0 {pid} 2>/dev/null && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done; \
         exec /usr/bin/open {}",
        sh_quote(&bundle.to_string_lossy())
    )
}

/// Downloads the `.dmg` at `url`, verifies the app inside and puts it in place of `bundle`.
/// Returns false if the user cancelled the administrator password prompt.
fn install_from(url: &str, bundle: &Path, team: &str) -> Result<bool, String> {
    let dir = std::env::temp_dir().join(format!("nodio-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let _cleanup = RemoveOnDrop(dir.clone());

    let dmg = dir.join("nodio.dmg");
    download_to(url, &dmg).map_err(|e| format!("Download failed: {e}"))?;

    let mount = dir.join("mount");
    run(Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-nobrowse",
            "-noautoopen",
            "-readonly",
            "-mountpoint",
        ])
        .arg(&mount)
        .arg(&dmg))
    .map_err(|e| format!("Can't open the disk image: {e}"))?;
    // Declared after `_cleanup`, so the image is detached before the folder is removed.
    let _detach = DetachOnDrop(mount.clone());

    let new_app = std::fs::read_dir(&mount)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .ok_or("The disk image contains no app.")?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&new_app))
    .map_err(|e| format!("The new version's signature is invalid: {e}"))?;
    if team_identifier(&new_app).as_deref() != Some(team) {
        return Err("The new version isn't signed by the nodio developer.".into());
    }
    replace_bundle(&new_app, bundle)
}

fn download_to(url: &str, path: &Path) -> Result<(), String> {
    let resp = agent(Duration::from_secs(600))
        .get(url)
        .call()
        .map_err(|e| e.to_string())?;
    let mut file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut reader = resp.into_body().into_with_config().limit(MAX_DMG).reader();
    std::io::copy(&mut reader, &mut file).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())
}

/// Copies `new_app` over `bundle`, restoring the old bundle if that fails. Asks for an
/// administrator password when the bundle's folder isn't writable.
fn replace_bundle(new_app: &Path, bundle: &Path) -> Result<bool, String> {
    let parent = bundle.parent().ok_or("The app has no parent folder.")?;
    let script = swap_script(new_app, bundle, parent);
    if writable(parent) {
        run(Command::new("/bin/sh").arg("-c").arg(&script)).map(|_| true)
    } else {
        run_as_admin(&script)
    }
    .map_err(|e| format!("Can't replace {}: {e}", bundle.display()))
}

fn swap_script(new_app: &Path, bundle: &Path, parent: &Path) -> String {
    let quote = |p: &Path| sh_quote(&p.to_string_lossy());
    let (new, target) = (quote(new_app), quote(bundle));
    let stage = quote(&parent.join(".nodio-update.app"));
    let old = quote(&parent.join(".nodio-old.app"));
    format!(
        "set -e; owner=$(stat -f %u:%g {target}); rm -rf {stage} {old}; ditto {new} {stage}; \
         mv {target} {old}; \
         if mv {stage} {target}; then chown -R \"$owner\" {target} 2>/dev/null || true; rm -rf {old}; \
         else mv {old} {target}; exit 1; fi"
    )
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".nodio-write-test-{}", std::process::id()));
    std::fs::create_dir(&probe).is_ok() && std::fs::remove_dir(&probe).is_ok()
}

/// Runs a shell `command` with administrator privileges, asking for the password.
/// Returns false if the user cancelled the prompt.
fn run_as_admin(command: &str) -> Result<bool, String> {
    let script = format!(
        "do shell script {} with prompt \"nodio wants to install its update.\" with administrator privileges",
        applescript_string(command)
    );
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(true);
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("(-128)") {
        return Ok(false); // "User canceled."
    }
    Err(stderr.trim().to_string())
}

/// Quotes `s` as a single POSIX shell word.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Quotes `s` as an `AppleScript` string literal.
fn applescript_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', r"\\").replace('"', "\\\""))
}

/// Runs `command`, returning its stdout, or its stderr as the error.
fn run(command: &mut Command) -> Result<String, String> {
    let out = command.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct DetachOnDrop(PathBuf);

impl Drop for DetachOnDrop {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force"])
            .arg(&self.0)
            .output();
    }
}

/// Downloads an image (max 25 MB). Returns the bytes and the file extension.
pub fn download(url: &str) -> Result<(Vec<u8>, String), String> {
    let mut resp = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent("nodio")
        .build()
        .new_agent()
        .get(url)
        .call()
        .map_err(|e| e.to_string())?;
    let ctype = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let path_ext = url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext = match ctype.split(';').next().unwrap_or("").trim() {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        _ => match path_ext.as_str() {
            "jpeg" => "jpg",
            e @ ("png" | "jpg" | "gif" | "webp" | "svg") => e,
            _ => return Err("not an image".into()),
        },
    };
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(25 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    Ok((bytes, ext.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("0.2", "0.1.0"));
        assert!(!is_newer("0.3.0-beta", "0.2.0"));
        assert!(!is_newer("0.3.0.1", "0.2.0"));
    }

    #[test]
    fn check_results_serialize_for_the_frontend() {
        let json = |c: &Checked| serde_json::to_string(c).unwrap();
        assert_eq!(
            json(&Checked::Available {
                version: "0.3.0".into(),
                current: "0.2.0".into(),
                page: "https://x".into(),
            }),
            r#"{"kind":"available","version":"0.3.0","current":"0.2.0","page":"https://x"}"#
        );
        assert_eq!(
            json(&Checked::UpToDate {
                current: "0.2.0".into()
            }),
            r#"{"kind":"up-to-date","current":"0.2.0"}"#
        );
        assert_eq!(
            serde_json::to_string(&InstallOutcome::Download).unwrap(),
            r#""download""#
        );
    }

    #[test]
    fn release_picks_the_dmg_for_the_architecture() {
        let json = r#"{
            "tag_name": "v0.3.0",
            "html_url": "https://github.com/pwittchen/nodio/releases/tag/v0.3.0",
            "assets": [
                {"name": "notes.txt", "browser_download_url": "https://x/notes.txt"},
                {"name": "nodio-macos-x86_64.dmg", "browser_download_url": "https://x/intel.dmg"},
                {"name": "nodio-macos-aarch64.dmg", "browser_download_url": "https://x/arm.dmg"}
            ]
        }"#;
        assert_eq!(
            parse_release(json, "aarch64").unwrap(),
            Release {
                version: "0.3.0".into(),
                page: "https://github.com/pwittchen/nodio/releases/tag/v0.3.0".into(),
                dmg: Some("https://x/arm.dmg".into()),
            }
        );
        assert_eq!(
            parse_release(json, "x86_64").unwrap().dmg.as_deref(),
            Some("https://x/intel.dmg")
        );
    }

    #[test]
    fn release_without_dmg_or_with_odd_tag() {
        let json = r#"{"tag_name": "v0.3.0", "html_url": "https://x"}"#;
        assert_eq!(parse_release(json, "aarch64").unwrap().dmg, None);
        let json = r#"{"tag_name": "nightly", "html_url": "https://x", "assets": []}"#;
        assert!(parse_release(json, "aarch64").is_err());
        assert!(parse_release("{}", "aarch64").is_err());
    }

    #[test]
    fn only_an_installed_bundle_is_replaced() {
        let bundle = |p: &str| replaceable_bundle(Path::new(p));
        assert_eq!(
            bundle("/Applications/nodio.app/Contents/MacOS/nodio"),
            Some(PathBuf::from("/Applications/nodio.app"))
        );
        assert_eq!(
            bundle("/Volumes/nodio/nodio.app/Contents/MacOS/nodio"),
            None
        );
        assert_eq!(
            bundle("/private/var/folders/x/AppTranslocation/y/d/nodio.app/Contents/MacOS/nodio"),
            None
        );
        assert_eq!(bundle("/Users/me/target/release/nodio"), None);
    }

    #[test]
    fn team_is_read_from_codesign_output() {
        assert_eq!(
            parse_team("Identifier=com.nodio\nTeamIdentifier=ABCDE12345\nSealed Resources"),
            Some("ABCDE12345".into())
        );
        assert_eq!(parse_team("TeamIdentifier=not set"), None);
        assert_eq!(parse_team("code object is not signed at all"), None);
    }

    #[test]
    fn swap_script_quotes_paths() {
        let s = swap_script(
            Path::new("/tmp/m/nodio.app"),
            Path::new("/Users/o'neil/Apps/nodio.app"),
            Path::new("/Users/o'neil/Apps"),
        );
        assert!(s.contains(
            r"mv '/Users/o'\''neil/Apps/nodio.app' '/Users/o'\''neil/Apps/.nodio-old.app'"
        ));
        assert!(s.contains("ditto '/tmp/m/nodio.app' '/Users/o'\\''neil/Apps/.nodio-update.app'"));
        assert_eq!(applescript_string(r#"a"b\c"#), r#""a\"b\\c""#);
    }

    #[test]
    fn relaunch_waits_for_the_old_process_then_opens_one_instance() {
        let s = relaunch_script(4242, Path::new("/Users/o'neil/Apps/nodio.app"));
        assert!(s.contains("kill -0 4242"));
        assert!(s.ends_with(r"exec /usr/bin/open '/Users/o'\''neil/Apps/nodio.app'"));
        assert!(!s.contains("open -n"));
    }
}
