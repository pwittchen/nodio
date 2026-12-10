//! The speech model on disk (`~/.nodio/models/whisper-large-v3-turbo/`): status, download
//! (pinned URLs, verified by size and SHA-256) and removal (Settings → Transcription).

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::config;

pub const NAME: &str = "Whisper large-v3-turbo";
const DIR: &str = "whisper-large-v3-turbo";

pub struct File {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// The MLX conversion of Whisper large-v3-turbo and Whisper's vocabulary, at fixed revisions.
pub const FILES: [File; 3] = [
    File {
        name: nodio_whisper::CONFIG_FILE,
        url: "https://huggingface.co/mlx-community/whisper-large-v3-turbo/resolve/a4aaeec0636e6fef84abdcbe3544cb2bf7e9f6fb/config.json",
        size: 268,
        sha256: "b34fc29e4e11e0a25e812775dd67f4dd16fc2c8eb43d28ae25ff7d660ecb6379",
    },
    File {
        name: nodio_whisper::VOCAB_FILE,
        url: "https://raw.githubusercontent.com/openai/whisper/86098128c0b4f24f0e2aa2994de830614b474227/whisper/assets/multilingual.tiktoken",
        size: 816_730,
        sha256: "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126",
    },
    File {
        name: nodio_whisper::WEIGHTS_FILE,
        url: "https://huggingface.co/mlx-community/whisper-large-v3-turbo/resolve/a4aaeec0636e6fef84abdcbe3544cb2bf7e9f6fb/weights.safetensors",
        size: 1_613_977_612,
        sha256: "951ed3fc1203e6a62467abb2144a96ce7eafca8fa77e3704fdb8635ff3e7f8a6",
    },
];

pub fn total_size() -> u64 {
    FILES.iter().map(|f| f.size).sum()
}

pub fn dir() -> PathBuf {
    config::nodio_dir().join("models").join(DIR)
}

/// Whether every file is in place with its expected size (contents were verified when they
/// were downloaded).
pub fn is_ready(dir: &Path) -> bool {
    FILES.iter().all(|f| {
        std::fs::metadata(dir.join(f.name)).is_ok_and(|m| m.is_file() && m.len() == f.size)
    })
}

/// What Settings shows about the model.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ModelStatus {
    pub name: &'static str,
    /// `absent`, `downloading` or `ready`.
    pub state: &'static str,
    /// Bytes of the whole download.
    pub size: u64,
    /// Bytes downloaded so far (while downloading).
    pub downloaded: u64,
    /// Why the last download failed.
    pub error: Option<String>,
    pub path: String,
}

/// Downloads the missing files into `dir`; `progress(done, total)` is called as bytes arrive
/// (at most every 200 ms). Stops with `Err("cancelled")` once `cancel` is set. Files already
/// present with the right size are kept.
pub fn download(
    dir: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_body(None)
        .user_agent("nodio")
        .https_only(true)
        .build()
        .into();
    let total = total_size();
    let mut done = 0u64;
    let mut last = Instant::now();
    for f in &FILES {
        let target = dir.join(f.name);
        if std::fs::metadata(&target).is_ok_and(|m| m.len() == f.size) {
            done += f.size;
            continue;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let part = dir.join(format!("{}.part", f.name));
        let result = (|| -> Result<(), String> {
            let mut resp = agent.get(f.url).call().map_err(|e| e.to_string())?;
            let mut body = resp.body_mut().with_config().limit(f.size + 1).reader();
            let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
            let mut hasher = Sha256::new();
            let mut buf = vec![0u8; 1 << 20];
            let mut got = 0u64;
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err("cancelled".into());
                }
                let n = body.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                hasher.update(&buf[..n]);
                got += n as u64;
                if last.elapsed() >= Duration::from_millis(200) {
                    last = Instant::now();
                    progress(done + got, total);
                }
            }
            out.sync_all().map_err(|e| e.to_string())?;
            if got != f.size {
                return Err(format!("{}: expected {} bytes, got {got}", f.name, f.size));
            }
            if hex(&hasher.finalize()) != f.sha256 {
                return Err(format!("{}: checksum mismatch", f.name));
            }
            std::fs::rename(&part, &target).map_err(|e| e.to_string())
        })();
        if let Err(e) = result {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        done += f.size;
        progress(done, total);
    }
    Ok(())
}

/// Removes the model's folder.
pub fn remove(dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_needs_every_file_at_its_size() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!is_ready(tmp.path()));
        for f in &FILES[..2] {
            std::fs::write(
                tmp.path().join(f.name),
                vec![0u8; usize::try_from(f.size).unwrap()],
            )
            .unwrap();
        }
        assert!(!is_ready(tmp.path()), "weights missing");
        let w = std::fs::File::create(tmp.path().join(FILES[2].name)).unwrap();
        w.set_len(FILES[2].size - 1).unwrap();
        assert!(!is_ready(tmp.path()), "weights truncated");
        w.set_len(FILES[2].size).unwrap();
        assert!(is_ready(tmp.path()));
        remove(tmp.path()).unwrap();
        assert!(!tmp.path().exists());
        remove(tmp.path()).unwrap();
    }

    #[test]
    fn pinned_files_are_https_and_hashed() {
        for f in &FILES {
            assert!(f.url.starts_with("https://"), "{}", f.url);
            assert_eq!(f.sha256.len(), 64);
            assert!(f.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        assert!(total_size() > 1_600_000_000);
        assert_eq!(hex(&[0, 15, 255]), "000fff");
    }

    #[test]
    fn a_cancelled_download_leaves_nothing_half_written() {
        let tmp = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(true);
        // Files already in place are kept; the next one stops before any request.
        std::fs::write(tmp.path().join(FILES[0].name), vec![b'x'; 268]).unwrap();
        let err = download(tmp.path(), &cancel, |_, _| {}).unwrap_err();
        assert_eq!(err, "cancelled");
        assert!(!tmp.path().join(format!("{}.part", FILES[1].name)).exists());
        assert!(tmp.path().join(FILES[0].name).exists());
    }
}
