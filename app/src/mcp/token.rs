//! The MCP bearer token (SPEC §4.6): 32 random bytes as hex, kept in the macOS Keychain, plus
//! `~/.nodio/mcp.json` (0600) that tells the stdio bridge where the running server is.

use std::fmt::Write as _;
use std::path::PathBuf;

use rand::RngCore as _;
use serde::{Deserialize, Serialize};

const SERVICE: &str = "com.github.pwittchen.nodio.mcp";
const ACCOUNT: &str = "token";

/// A fresh token: 32 random bytes, hex encoded.
pub fn generate() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Constant-time comparison (no early exit on the first differing byte).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Where the token lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Store {
    Keychain,
    /// The Keychain could not be used: the token only lives in memory (and `mcp.json`).
    Memory(String),
}

fn keychain_disabled() -> bool {
    cfg!(test) || std::env::var_os("NODIO_MCP_NO_KEYCHAIN").is_some()
}

#[cfg(target_os = "macos")]
fn keychain_get() -> Result<Option<String>, String> {
    use security_framework::passwords::get_generic_password;
    match get_generic_password(SERVICE, ACCOUNT) {
        Ok(bytes) => Ok(String::from_utf8(bytes)
            .ok()
            .filter(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()))),
        // errSecItemNotFound
        Err(e) if e.code() == -25300 => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(target_os = "macos")]
fn keychain_set(token: &str) -> Result<(), String> {
    security_framework::passwords::set_generic_password(SERVICE, ACCOUNT, token.as_bytes())
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
fn keychain_get() -> Result<Option<String>, String> {
    Err("no Keychain on this platform".into())
}

#[cfg(not(target_os = "macos"))]
fn keychain_set(_token: &str) -> Result<(), String> {
    Err("no Keychain on this platform".into())
}

fn memory(reason: &str) -> Store {
    Store::Memory(format!(
        "Keychain unavailable ({reason}) — using a temporary token until nodio quits"
    ))
}

/// The stored token, creating one when there is none and `create` is set.
pub fn load(create: bool) -> (Option<String>, Store) {
    if keychain_disabled() {
        return (create.then(generate), memory("disabled"));
    }
    match keychain_get() {
        Ok(Some(t)) => (Some(t), Store::Keychain),
        Ok(None) if !create => (None, Store::Keychain),
        Ok(None) => {
            let t = generate();
            match keychain_set(&t) {
                Ok(()) => (Some(t), Store::Keychain),
                Err(e) => (Some(t), memory(&e)),
            }
        }
        Err(e) => (create.then(generate), memory(&e)),
    }
}

/// Replaces the token.
pub fn regenerate() -> (String, Store) {
    let t = generate();
    if keychain_disabled() {
        return (t, memory("disabled"));
    }
    match keychain_set(&t) {
        Ok(()) => (t, Store::Keychain),
        Err(e) => (t, memory(&e)),
    }
}

/// `~/.nodio/mcp.json`: what the stdio bridge needs to reach the running app.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

pub fn endpoint_path() -> PathBuf {
    crate::config::nodio_dir().join("mcp.json")
}

/// Writes `mcp.json` readable by the user only (written to a 0600 temp file, then renamed).
pub fn write_endpoint(ep: &Endpoint) -> std::io::Result<()> {
    use std::io::Write as _;
    let path = endpoint_path();
    let dir = path.parent().map(PathBuf::from).unwrap_or_default();
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!(".mcp.json.{}.tmp", std::process::id()));
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(serde_json::to_string(ep).unwrap_or_default().as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, &path)
}

pub fn read_endpoint() -> Option<Endpoint> {
    serde_json::from_slice(&std::fs::read(endpoint_path()).ok()?).ok()
}

/// Removes `mcp.json` if it belongs to this process.
pub fn remove_endpoint() {
    if read_endpoint().is_some_and(|e| e.pid == std::process::id()) {
        let _ = std::fs::remove_file(endpoint_path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (generate(), generate());
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn constant_time_eq() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"abcd"));
        assert!(ct_eq(b"", b""));
    }

    #[test]
    fn keychain_is_not_touched_in_tests() {
        let (t, store) = load(true);
        assert!(t.is_some());
        assert!(matches!(store, Store::Memory(_)));
        assert_eq!(load(false).0, None);
    }
}
