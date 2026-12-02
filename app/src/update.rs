//! Update check against GitHub Releases (SPEC §5.10 About) and the one other network use:
//! downloading remote images on request. A generic User-Agent is sent; nothing personal.

use serde::Serialize;

const RELEASES: &str = "https://api.github.com/repos/pwittchen/nodio/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/pwittchen/nodio/releases/latest";

#[derive(Serialize, Debug)]
pub struct UpdateInfo {
    pub latest: Option<String>,
    pub url: String,
    pub newer: bool,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .user_agent("nodio")
        .build()
        .into()
}

pub fn check() -> Result<UpdateInfo, String> {
    let mut resp = agent()
        .get(RELEASES)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Could not check for updates: {e}"))?;
    let v: serde_json::Value = resp.body_mut().read_json().map_err(|e| e.to_string())?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .map(|t| t.trim_start_matches('v').to_string());
    let url = v
        .get("html_url")
        .and_then(|u| u.as_str())
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    let newer = tag
        .as_deref()
        .is_some_and(|t| is_newer(t, env!("CARGO_PKG_VERSION")));
    Ok(UpdateInfo {
        latest: tag,
        url,
        newer,
    })
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.split(['.', '-'])
            .take(3)
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    parse(candidate) > parse(current)
}

/// Downloads an image (max 25 MB). Returns the bytes and the file extension.
pub fn download(url: &str) -> Result<(Vec<u8>, String), String> {
    let mut resp = agent().get(url).call().map_err(|e| e.to_string())?;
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
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
    }
}
