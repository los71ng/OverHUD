//! Update checking for OverHUD.
//!
//! The request goes through WinHTTP (a system Windows library, no third-party
//! dependencies): the latest release is read from the GitHub API, its version
//! is compared with the version of the current executable. Any network
//! error (no internet, timeout, unexpected response) is returned as a
//! regular error — the app shows it in settings and keeps
//! working.

use anyhow::{bail, Context, Result};
use serde::Deserialize;

/// Version of this executable.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// GitHub API endpoint for the latest release. Change the repository if
/// releases are published elsewhere.
pub const RELEASE_API_URL: &str = "https://api.github.com/repos/los71ng/OverHUD/releases/latest";

/// Releases page — opened when a newer version is available.
pub const RELEASES_PAGE_URL: &str = "https://github.com/los71ng/OverHUD/releases";

/// Result of a successful check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Latest release version without the leading `v` (for example, `1.2.0`).
    pub version: String,
    /// Release page URL.
    pub url: String,
}

#[derive(Deserialize)]
struct ReleaseInfo {
    tag_name: Option<String>,
    html_url: Option<String>,
}

/// Checks whether an update is available.
///
/// * `Ok(Some(info))` — a newer version is available;
/// * `Ok(None)` — the latest version is installed;
/// * `Err(error)` — the check failed (no network, etc.).
pub fn check_for_update() -> Result<Option<UpdateInfo>> {
    let body = http_get(RELEASE_API_URL).context("HTTP request failed")?;
    parse_release_response(&body, CURRENT_VERSION)
}

/// Parses the GitHub API response and compares versions.
fn parse_release_response(body: &str, current: &str) -> Result<Option<UpdateInfo>> {
    let release: ReleaseInfo = serde_json::from_str(body).context("invalid release response")?;
    let tag = release
        .tag_name
        .as_deref()
        .map(normalize_version)
        .filter(|version| !version.is_empty())
        .context("release has no version tag")?;
    if is_newer(&tag, current) {
        let url = release
            .html_url
            .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
            .unwrap_or_else(|| RELEASES_PAGE_URL.to_owned());
        Ok(Some(UpdateInfo { version: tag, url }))
    } else {
        Ok(None)
    }
}

/// Strips the leading `v`/`V` and whitespace from a version tag.
pub fn normalize_version(tag: &str) -> String {
    tag.trim()
        .trim_start_matches(['v', 'V'])
        .trim()
        .to_owned()
}

/// Compares two versions in the `1.2.3` format (suffixes like `-beta` are dropped).
/// Returns `true` if `candidate` is newer than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    fn parts(version: &str) -> Vec<u64> {
        version
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .map(|part| part.trim().parse::<u64>().unwrap_or(0))
            .collect()
    }
    let left = parts(candidate);
    let right = parts(current);
    let len = left.len().max(right.len());
    for index in 0..len {
        let a = left.get(index).copied().unwrap_or(0);
        let b = right.get(index).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

/// Opens a URL in the default browser.
pub fn open_url(url: &str) -> Result<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("unsupported URL");
    }
    #[cfg(windows)]
    {
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .context("could not open the browser")?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .context("could not open the browser")?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
    // HTTP via WinHTTP
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn http_get(url: &str) -> Result<String> {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
        WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
        INTERNET_DEFAULT_HTTP_PORT, INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    let (host, path, secure) = split_url(url)?;
    let agent = wide(&format!("OverHUD/{}", CURRENT_VERSION));
    let host_w = wide(&host);
    let path_w = wide(&path);

    // RAII wrapper for a WinHTTP handle.
    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    unsafe {
        let mut session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            // Older Windows versions do not know AUTOMATIC_PROXY.
            session = WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
        }
        if session.is_null() {
            bail!("WinHttpOpen: {}", std::io::Error::last_os_error());
        }
        let session = Handle(session);
        let _ = WinHttpSetTimeouts(session.0, 4000, 5000, 5000, 8000);

        let port = if secure {
            INTERNET_DEFAULT_HTTPS_PORT
        } else {
            INTERNET_DEFAULT_HTTP_PORT
        };
        let connection = WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), port, 0);
        if connection.is_null() {
            bail!("WinHttpConnect: {}", std::io::Error::last_os_error());
        }
        let connection = Handle(connection);

        let verb = wide("GET");
        let flags = if secure {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = WinHttpOpenRequest(
            connection.0,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if request.is_null() {
            bail!("WinHttpOpenRequest: {}", std::io::Error::last_os_error());
        }
        let request = Handle(request);

        let headers = wide("Accept: application/vnd.github+json\r\nUser-Agent: OverHUD");
        WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0)
            .context("WinHttpSendRequest")?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).context("WinHttpReceiveResponse")?;

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .context("WinHttpQueryHeaders")?;
        if status != 200 {
            bail!("server returned HTTP {status}");
        }

        let mut body: Vec<u8> = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            let mut read: u32 = 0;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr() as *mut c_void,
                buffer.len() as u32,
                &mut read,
            )
            .context("WinHttpReadData")?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buffer[..read as usize]);
            if body.len() > 256 * 1024 {
                bail!("response is too large");
            }
        }
        String::from_utf8(body).context("response is not UTF-8")
    }
}

#[cfg(not(windows))]
fn http_get(_url: &str) -> Result<String> {
    bail!("update checks are not supported on this platform")
}

/// Parses `https://host/path` into host, path, and a TLS flag.
fn split_url(url: &str) -> Result<(String, String, bool)> {
    let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (false, rest)
    } else {
        bail!("unsupported URL: {url}");
    };
    let (host, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    if host.is_empty() {
        bail!("URL has no host: {url}");
    }
    Ok((host.to_owned(), path.to_owned(), secure))
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_normalization_strips_v_prefix() {
        assert_eq!(normalize_version("v1.2.3"), "1.2.3");
        assert_eq!(normalize_version(" V2.0 "), "2.0");
        assert_eq!(normalize_version("1.0.0"), "1.0.0");
    }

    #[test]
    fn version_comparison_handles_missing_parts_and_suffixes() {
        assert!(is_newer("1.1.0", "1.0.0"));
        assert!(is_newer("1.0.1", "1.0"));
        assert!(is_newer("2.0", "1.9.9"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0", "1.0.0"));
        assert!(!is_newer("0.9.9", "1.0.0"));
        assert!(is_newer("1.2.0-beta", "1.1.9"));
        assert!(!is_newer("1.2.0-beta", "1.2.0"));
    }

    #[test]
    fn release_response_parses_update_or_up_to_date() {
        let newer = r#"{"tag_name":"v9.9.9","html_url":"https://example.com/release"}"#;
        let info = parse_release_response(newer, "1.0.0")
            .expect("parse")
            .expect("update");
        assert_eq!(info.version, "9.9.9");
        assert_eq!(info.url, "https://example.com/release");

        let same = r#"{"tag_name":"v1.0.0","html_url":"https://example.com/release"}"#;
        assert_eq!(parse_release_response(same, "1.0.0").expect("parse"), None);

        let no_url = r#"{"tag_name":"v2.0.0"}"#;
        let info = parse_release_response(no_url, "1.0.0")
            .expect("parse")
            .expect("update");
        assert_eq!(info.url, RELEASES_PAGE_URL);

        assert!(parse_release_response("not json", "1.0.0").is_err());
        assert!(parse_release_response("{}", "1.0.0").is_err());
    }

    #[test]
    fn url_split_reads_host_path_and_scheme() {
        assert_eq!(
            split_url("https://api.github.com/repos/a/b").expect("url"),
            ("api.github.com".to_owned(), "/repos/a/b".to_owned(), true)
        );
        assert_eq!(
            split_url("http://example.com").expect("url"),
            ("example.com".to_owned(), "/".to_owned(), false)
        );
        assert!(split_url("ftp://example.com").is_err());
        assert!(split_url("https:///path").is_err());
    }
}
