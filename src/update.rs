//! Update checking and downloading for OverHUD.
//!
//! The requests go through WinHTTP (a system Windows library, no third-party
//! dependencies): the latest release is read from the GitHub API, its version
//! is compared with the version of the current executable, and the setup
//! installer asset is downloaded to the temp folder. Any network error (no
//! internet, timeout, unexpected response) is returned as a regular error —
//! the app shows it in settings and keeps working.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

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
    /// Direct HTTPS URL of the setup installer asset, when the release has one.
    pub asset_url: Option<String>,
    /// File name of the setup installer asset.
    pub asset_name: Option<String>,
    /// Size of the setup installer asset in bytes, when reported by GitHub.
    pub asset_size: Option<u64>,
}

impl UpdateInfo {
    /// Whether the release includes a downloadable setup installer.
    pub fn has_download(&self) -> bool {
        self.asset_url.is_some()
    }
}

#[derive(Deserialize)]
struct ReleaseInfo {
    tag_name: Option<String>,
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: Option<String>,
    browser_download_url: Option<String>,
    size: Option<u64>,
}

/// Picks the setup installer among the release assets.
///
/// Preference: the asset named exactly `OverHUD-Setup-<version>.exe`, then any
/// `OverHUD-Setup-*.exe`, then any other `.exe` whose name mentions `setup`.
/// Only HTTPS links are accepted.
fn pick_setup_asset<'a>(
    assets: &'a [ReleaseAsset],
    version: &str,
) -> Option<(&'a str, &'a str, Option<u64>)> {
    let expected = format!("overhud-setup-{}.exe", version).to_ascii_lowercase();
    let mut best: Option<(u8, &'a str, &'a str, Option<u64>)> = None;
    for asset in assets {
        let Some(name) = asset.name.as_deref().map(str::trim) else {
            continue;
        };
        let Some(url) = asset.browser_download_url.as_deref().map(str::trim) else {
            continue;
        };
        if !url.starts_with("https://") {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let rank = if lower == expected {
            0
        } else if lower.starts_with("overhud-setup-") && lower.ends_with(".exe") {
            1
        } else if lower.contains("setup") && lower.ends_with(".exe") {
            2
        } else {
            continue;
        };
        if best.as_ref().map(|(r, _, _, _)| rank < *r).unwrap_or(true) {
            best = Some((rank, name, url, asset.size.filter(|size| *size > 0)));
        }
    }
    best.map(|(_, name, url, size)| (name, url, size))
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
        let asset = pick_setup_asset(&release.assets, &tag);
        let (asset_name, asset_url, asset_size) = match asset {
            Some((name, asset_url, size)) => {
                (Some(name.to_owned()), Some(asset_url.to_owned()), size)
            }
            None => (None, None, None),
        };
        Ok(Some(UpdateInfo {
            version: tag,
            url,
            asset_url,
            asset_name,
            asset_size,
        }))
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
// Downloading the setup installer
// ---------------------------------------------------------------------------

/// Progress event of the background installer download.
#[derive(Debug)]
pub enum DownloadEvent {
    /// Bytes received so far and the total size, when known.
    Progress { received: u64, total: Option<u64> },
    /// The download finished: the path to the setup installer, or an error.
    Finished(std::result::Result<PathBuf, String>),
}

/// Destination path of the downloaded setup installer in the temp folder.
pub fn download_path(version: &str) -> PathBuf {
    let safe: String = version
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    std::env::temp_dir()
        .join("OverHUD-Updates")
        .join(format!("OverHUD-Setup-{safe}.exe"))
}

/// Starts downloading the setup installer in a background thread.
///
/// Progress and the final result are delivered over the returned channel.
pub fn spawn_update_download(
    version: &str,
    asset_url: &str,
    expected_size: Option<u64>,
) -> std::sync::mpsc::Receiver<DownloadEvent> {
    let (tx, rx) = std::sync::mpsc::channel();
    let version = version.to_owned();
    let asset_url = asset_url.to_owned();
    std::thread::spawn(move || {
        let destination = download_path(&version);
        let mut last_report = std::time::Instant::now();
        let mut report = |received: u64, total: Option<u64>| {
            let now = std::time::Instant::now();
            if last_report.elapsed() >= std::time::Duration::from_millis(80) {
                last_report = now;
                let _ = tx.send(DownloadEvent::Progress { received, total });
            }
        };
        let result = download_file(&asset_url, &destination, expected_size, &mut report)
            .map_err(|error| format!("{error:#}"));
        let _ = tx.send(DownloadEvent::Finished(result));
    });
    rx
}

/// Downloads `url` to `destination` over HTTPS (following redirects).
///
/// The file is written to a `.part` file first, checked for the `MZ` header
/// and (when known) the expected size, and only then moved into place.
#[cfg(windows)]
pub fn download_file(
    url: &str,
    destination: &Path,
    expected_size: Option<u64>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<PathBuf> {
    use std::ffi::c_void;
    use std::io::{Read, Write};
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
        WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
        WinHttpSetOption, WinHttpSetTimeouts, INTERNET_DEFAULT_HTTPS_PORT,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
        WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
        WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    if !url.starts_with("https://") {
        bail!("update URL must use HTTPS");
    }
    let (host, path, secure) = split_url(url)?;
    if !secure {
        bail!("update URL must use HTTPS");
    }
    const MAX_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;

    let agent = wide(&format!("OverHUD/{}", CURRENT_VERSION));
    let host_w = wide(&host);
    let path_w = wide(&path);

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

    let session = Handle(unsafe {
        let mut session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            session = WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
        }
        session
    });
    if session.0.is_null() {
        bail!("WinHttpOpen: {}", std::io::Error::last_os_error());
    }
    // Generous timeouts: the connection can be slow, but must not hang forever.
    let _ = unsafe { WinHttpSetTimeouts(session.0, 8000, 10000, 15000, 30000) };

    let connection = Handle(unsafe {
        WinHttpConnect(
            session.0,
            PCWSTR(host_w.as_ptr()),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        )
    });
    if connection.0.is_null() {
        bail!("WinHttpConnect: {}", std::io::Error::last_os_error());
    }

    let verb = wide("GET");
    let request = Handle(unsafe {
        WinHttpOpenRequest(
            connection.0,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if request.0.is_null() {
        bail!("WinHttpOpenRequest: {}", std::io::Error::last_os_error());
    }

    // GitHub release assets redirect to a CDN. Follow HTTPS -> HTTPS redirects,
    // but never allow a redirect from HTTPS to plain HTTP.
    let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP.to_le_bytes();
    let _ = unsafe {
        WinHttpSetOption(
            Some(request.0 as *const c_void),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy),
        )
    };

    let mut status = 0u32;
    let mut content_length = 0u32;
    unsafe {
        let headers = wide("Accept: application/octet-stream\r\nUser-Agent: OverHUD");
        WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0)
            .context("WinHttpSendRequest")?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .context("WinHttpReceiveResponse")?;

        let mut status_len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .context("WinHttpQueryHeaders(status)")?;
        if status != 200 {
            bail!("server returned HTTP {status}");
        }

        let mut length_len = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut content_length as *mut u32 as *mut c_void),
            &mut length_len,
            std::ptr::null_mut(),
        );
    }

    let from_header = (content_length > 0).then_some(content_length as u64);
    let total = from_header.or(expected_size.filter(|size| *size > 0));
    if let Some(total) = total {
        if total > MAX_DOWNLOAD_BYTES {
            bail!("the update file is too large ({total} bytes)");
        }
    }
    if let (Some(header), Some(expected)) = (from_header, expected_size.filter(|size| *size > 0)) {
        if header != expected {
            bail!("release asset size mismatch: expected {expected} bytes, server reports {header}");
        }
    }

    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).context("could not create the update folder")?;
    }
    let part = destination.with_extension("exe.part");
    let _ = std::fs::remove_file(&part);

    let result = (|| -> Result<()> {
        let mut file = std::fs::File::create(&part).context("could not create the update file")?;

        let mut received: u64 = 0;
        let mut buffer = vec![0u8; 64 * 1024];
        progress(0, total);
        loop {
            let mut available: u32 = 0;
            unsafe {
                WinHttpQueryDataAvailable(request.0, &mut available)
                    .context("WinHttpQueryDataAvailable")?;
            }
            if available == 0 {
                break;
            }
            let want = (available as usize).min(buffer.len());
            let mut read: u32 = 0;
            unsafe {
                WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr() as *mut c_void,
                    want as u32,
                    &mut read,
                )
                .context("WinHttpReadData")?;
            }
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read as usize])
                .context("could not write the update file")?;
            received += read as u64;
            if received > MAX_DOWNLOAD_BYTES {
                bail!("the update file is too large");
            }
            progress(received, total);
        }
        file.flush().context("could not flush the update file")?;
        drop(file);

        if received < 16 * 1024 {
            bail!("the downloaded update is too small ({received} bytes)");
        }
        if let Some(expected) = expected_size.filter(|size| *size > 0) {
            if received != expected {
                bail!("download is incomplete: got {received} of {expected} bytes");
            }
        }
        let mut magic = [0u8; 2];
        std::fs::File::open(&part)
            .and_then(|mut file| file.read_exact(&mut magic))
            .context("could not verify the downloaded update")?;
        if &magic != b"MZ" {
            bail!("the downloaded update is not a Windows executable");
        }
        if destination.exists() {
            let _ = std::fs::remove_file(destination);
        }
        std::fs::rename(&part, destination).context("could not move the update into place")?;
        progress(received, total);
        Ok(())
    })();

    match result {
        Ok(()) => Ok(destination.to_owned()),
        Err(error) => {
            let _ = std::fs::remove_file(&part);
            Err(error)
        }
    }
}

#[cfg(not(windows))]
pub fn download_file(
    _url: &str,
    _destination: &Path,
    _expected_size: Option<u64>,
    _progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<PathBuf> {
    bail!("update downloads are not supported on this platform")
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
        assert_eq!(info.asset_url, None);
        assert!(!info.has_download());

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
    fn release_response_picks_the_setup_installer_asset() {
        let body = r#"{
            "tag_name": "v1.2.0",
            "html_url": "https://github.com/los71ng/OverHUD/releases/tag/v1.2.0",
            "assets": [
                {"name": "OverHUD-Sources.zip", "browser_download_url": "https://example.com/sources.zip", "size": 100},
                {"name": "OverHUD-Setup-1.2.0.exe", "browser_download_url": "https://example.com/OverHUD-Setup-1.2.0.exe", "size": 123456},
                {"name": "checksums.txt", "browser_download_url": "https://example.com/checksums.txt", "size": 50}
            ]
        }"#;
        let info = parse_release_response(body, "1.1.2")
            .expect("parse")
            .expect("update");
        assert_eq!(info.version, "1.2.0");
        assert_eq!(
            info.asset_url.as_deref(),
            Some("https://example.com/OverHUD-Setup-1.2.0.exe")
        );
        assert_eq!(info.asset_name.as_deref(), Some("OverHUD-Setup-1.2.0.exe"));
        assert_eq!(info.asset_size, Some(123456));
        assert!(info.has_download());

        // Fallback: a differently named setup executable is still accepted.
        let fallback = r#"{
            "tag_name": "v2.0.0",
            "assets": [
                {"name": "notes.txt", "browser_download_url": "https://example.com/notes.txt"},
                {"name": "OverHUD-Setup.exe", "browser_download_url": "https://example.com/OverHUD-Setup.exe"}
            ]
        }"#;
        let info = parse_release_response(fallback, "1.1.2")
            .expect("parse")
            .expect("update");
        assert_eq!(
            info.asset_url.as_deref(),
            Some("https://example.com/OverHUD-Setup.exe")
        );
        assert_eq!(info.asset_size, None);

        // Insecure or unrelated assets are ignored.
        let insecure = r#"{
            "tag_name": "v2.0.0",
            "assets": [
                {"name": "OverHUD-Setup-2.0.0.exe", "browser_download_url": "http://example.com/OverHUD-Setup-2.0.0.exe"},
                {"name": "OverHUD-Sources.zip", "browser_download_url": "https://example.com/OverHUD-Sources.zip"}
            ]
        }"#;
        let info = parse_release_response(insecure, "1.1.2")
            .expect("parse")
            .expect("update");
        assert_eq!(info.asset_url, None);
        assert!(!info.has_download());
    }

    #[test]
    fn download_path_is_safe_and_version_specific() {
        let path = download_path("1.2.3");
        assert!(path.starts_with(std::env::temp_dir().join("OverHUD-Updates")));
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("OverHUD-Setup-1.2.3.exe")
        );
        let dirty = download_path("../1.2.3\\evil");
        let name = dirty.file_name().and_then(|name| name.to_str()).unwrap();
        assert!(name.starts_with("OverHUD-Setup-"));
        assert!(!name.contains('/') && !name.contains('\\'));
        assert_eq!(dirty.parent(), path.parent());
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
