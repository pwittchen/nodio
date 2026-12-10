//! Access to the microphone and to system audio. macOS lists an app under Privacy & Security
//! only once it has asked, so Settings → Transcription asks from here, before the first
//! recording. The microphone has a public status; system audio (a Core Audio process tap)
//! has none: asking is recording it for a moment.

use serde::Serialize;

use super::capture::{self, Source};

/// What macOS says about microphone access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Granted,
    Denied,
    /// Not asked yet: asking shows the macOS prompt.
    Undetermined,
}

#[derive(Debug, Clone, Serialize)]
pub struct Permissions {
    pub microphone: Access,
    /// Whether nodio runs from its app bundle. A bare binary started from a terminal
    /// (`tauri dev`) can't be granted access: macOS asks on behalf of the app that started it,
    /// and refuses silently when that app may not record.
    pub bundled: bool,
}

pub fn status() -> Permissions {
    Permissions {
        microphone: microphone(),
        bundled: std::env::current_exe().is_ok_and(|p| in_bundle(&p)),
    }
}

/// `…/nodio.app/Contents/MacOS/nodio`.
fn in_bundle(exe: &std::path::Path) -> bool {
    let mut up = exe.ancestors().skip(1);
    up.next()
        .and_then(|p| p.file_name())
        .is_some_and(|n| n == "MacOS")
        && up
            .next()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n == "Contents")
        && up
            .next()
            .and_then(|p| p.extension())
            .is_some_and(|e| e == "app")
}

#[cfg(target_os = "macos")]
fn microphone() -> Access {
    use objc2_avf_audio::{AVAudioApplication, AVAudioApplicationRecordPermission as P};
    // SAFETY: a plain property read on the shared instance (macOS 14+, nodio's minimum).
    match unsafe { AVAudioApplication::sharedInstance().recordPermission() } {
        P::Granted => Access::Granted,
        P::Denied => Access::Denied,
        _ => Access::Undetermined,
    }
}

#[cfg(not(target_os = "macos"))]
fn microphone() -> Access {
    Access::Granted
}

/// Asks for microphone access: shows the macOS prompt when not asked yet and waits for the
/// answer. Blocks; call it off the main thread.
#[cfg(target_os = "macos")]
fn request_microphone() {
    use objc2_avf_audio::AVAudioApplication;
    let (tx, rx) = std::sync::mpsc::channel();
    let block = block2::RcBlock::new(move |granted: objc2::runtime::Bool| {
        let _ = tx.send(granted.as_bool());
    });
    // SAFETY: the block is retained by AVFAudio until it has been called.
    unsafe { AVAudioApplication::requestRecordPermissionWithCompletionHandler(&block) };
    let _ = rx.recv();
}

#[cfg(not(target_os = "macos"))]
fn request_microphone() {}

/// Asks macOS for access to `source` (`"microphone"` / `"system_audio"`); returns the status
/// after. Blocks until the user answers the prompt.
pub fn request(source: &str) -> Result<Permissions, String> {
    match source {
        "microphone" => request_microphone(),
        "system_audio" => capture::probe(Source::System)?,
        _ => return Err(format!("unknown source {source:?}")),
    }
    Ok(status())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_an_app_bundle_from_a_bare_binary() {
        use std::path::Path;
        assert!(in_bundle(Path::new(
            "/Applications/nodio.app/Contents/MacOS/nodio"
        )));
        assert!(!in_bundle(Path::new("/Users/me/nodio/target/debug/nodio")));
        assert!(!in_bundle(Path::new("/x/Contents/MacOS/nodio")));
    }

    #[test]
    fn microphone_status_is_readable_without_asking() {
        // Reading never prompts; it only has to map to one of the three states.
        let s = status();
        assert!(matches!(
            s.microphone,
            Access::Granted | Access::Denied | Access::Undetermined
        ));
    }
}
