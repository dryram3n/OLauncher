use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use ureq::config::RedirectAuthHeaders;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

static DL_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
const MAX_JSON_BYTES: u64 = 8 * 1024 * 1024;
const USER_AGENT: &str = concat!("OLauncher/", env!("CARGO_PKG_VERSION"), " (Windows; Rust)");

fn tls_config() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

fn sanitize_err_text(raw: &str) -> String {
    // Never leak URL query parameters (such as Steam Web API ?key=...) into logs or UI toasts
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let bytes = raw.as_bytes();
    while i < bytes.len() {
        if raw[i..].starts_with("key=") {
            out.push_str("key=REDACTED");
            i += 4;
            while i < bytes.len() && !matches!(bytes[i], b'&' | b' ' | b'\'' | b'"' | b')') {
                i += 1;
            }
        } else {
            let ch = raw[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Shared keep-alive HTTP client explicitly configured for Windows Native TLS (Schannel)
/// using the OS platform root certificate store and strict HTTPS-only redirects.
pub fn shared_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .tls_config(tls_config())
            .https_only(true)
            .max_redirects(5)
            .redirect_auth_headers(RedirectAuthHeaders::Never)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(6)))
            .timeout_global(Some(Duration::from_secs(14)))
            .user_agent(USER_AGENT)
            .build()
            .into()
    })
}

/// Larger binary downloads get a longer overall timeout than small JSON lookups.
fn download_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .tls_config(tls_config())
            .https_only(true)
            .max_redirects(5)
            .redirect_auth_headers(RedirectAuthHeaders::Never)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_body(Some(Duration::from_secs(30)))
            .timeout_global(Some(Duration::from_secs(600)))
            .user_agent(USER_AGENT)
            .build()
            .into()
    })
}

/// Fetch HTTPS JSON and return `(http_status_code, parsed_json)`.
/// For non-2xx responses with non-JSON bodies (e.g. Steam 403/429 HTML), returns `(status, Value::Null)`
/// so callers can inspect the HTTP status cleanly.
pub fn get_json(url: &str, auth_header: Option<&str>) -> Result<(u16, Value), String> {
    if !url.starts_with("https://") {
        return Err("Refused non-HTTPS URL.".to_string());
    }
    let mut req = shared_agent().get(url);
    if let Some(auth) = auth_header {
        req = req.header("Authorization", auth);
    }
    let mut resp = req
        .call()
        .map_err(|e| format!("HTTP request failed: {}", sanitize_err_text(&e.to_string())))?;
    let status = resp.status().as_u16();
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(MAX_JSON_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading response body: {e}"))?;
    if bytes.len() as u64 > MAX_JSON_BYTES {
        return Err("Response exceeded 8 MB limit.".to_string());
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(val) => Ok((status, val)),
        Err(_) if !(200..300).contains(&status) => Ok((status, Value::Null)),
        Err(e) => Err(format!("HTTP {status} invalid JSON: {e}")),
    }
}

/// Download raw bytes from an HTTPS URL with strict 200 status and byte cap.
pub fn download_bytes(url: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("Refused non-HTTPS URL.".to_string());
    }
    let mut resp = shared_agent()
        .get(url)
        .call()
        .map_err(|e| format!("Download failed: {}", sanitize_err_text(&e.to_string())))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Read failed: {e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err("Download exceeded size limit.".to_string());
    }
    Ok(bytes)
}

/// Atomically stream an HTTPS download to disk via a temp file + rename.
/// Never deletes a pre-existing `dest` on pre-open or transfer failure.
pub fn download_to_file(url: &str, dest: &Path, max_bytes: u64) -> Result<u64, String> {
    if !url.starts_with("https://") {
        return Err("Refused non-HTTPS URL.".to_string());
    }
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating download dir: {e}"))?;
    }
    let mut resp = download_agent()
        .get(url)
        .call()
        .map_err(|e| format!("Download failed: {}", sanitize_err_text(&e.to_string())))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("Download failed: HTTP {status}"));
    }
    let seq = DL_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let fname = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download.bin");
    let tmp = dest.with_file_name(format!(".{fname}.{pid}.{seq}.dlpart"));

    let res = (|| -> Result<u64, String> {
        let mut reader = resp.body_mut().as_reader();
        let mut file =
            File::create(&tmp).map_err(|e| format!("Failed creating download file: {e}"))?;
        let mut buf = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Download read failed: {e}"))?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            if total > max_bytes {
                return Err("Download exceeded size limit.".to_string());
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("Download write failed: {e}"))?;
        }
        file.sync_all()
            .map_err(|e| format!("Download sync failed: {e}"))?;
        drop(file);
        fs::rename(&tmp, dest).map_err(|e| format!("Failed finalizing download file: {e}"))?;
        Ok(total)
    })();

    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}
