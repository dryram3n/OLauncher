use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const MAX_JSON_BYTES: u64 = 8 * 1024 * 1024;
const USER_AGENT: &str = concat!("OLauncher/", env!("CARGO_PKG_VERSION"), " (Windows; Rust)");

fn tls_config() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

/// Shared keep-alive HTTP client explicitly configured for Windows Native TLS (Schannel)
/// using the OS platform root certificate store.
pub fn shared_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .tls_config(tls_config())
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
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(600)))
            .user_agent(USER_AGENT)
            .build()
            .into()
    })
}

/// Fetch HTTPS JSON and return `(http_status_code, parsed_json)`.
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
        .map_err(|e| format!("HTTP request failed: {e}"))?;
    let status = resp.status().as_u16();
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(MAX_JSON_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading response body: {e}"))?;
    if bytes.len() as u64 > MAX_JSON_BYTES {
        return Err("Response exceeded 8 MB limit.".to_string());
    }
    let val = serde_json::from_slice::<Value>(&bytes)
        .map_err(|e| format!("HTTP {status} invalid JSON: {e}"))?;
    Ok((status, val))
}

/// Download raw bytes from an HTTPS URL with strict 200 status and byte cap.
pub fn download_bytes(url: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("Refused non-HTTPS URL.".to_string());
    }
    let mut resp = shared_agent()
        .get(url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Read failed: {e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err("Download exceeded size limit.".to_string());
    }
    Ok(bytes)
}

/// Stream an HTTPS download to disk, enforcing a byte cap and removing partial files on failure.
pub fn download_to_file(url: &str, dest: &Path, max_bytes: u64) -> Result<u64, String> {
    let res = download_to_file_inner(url, dest, max_bytes);
    if res.is_err() {
        let _ = fs::remove_file(dest);
    }
    res
}

fn download_to_file_inner(url: &str, dest: &Path, max_bytes: u64) -> Result<u64, String> {
    if !url.starts_with("https://") {
        return Err("Refused non-HTTPS URL.".to_string());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating download dir: {e}"))?;
    }
    let mut resp = download_agent()
        .get(url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("Download failed: HTTP {status}"));
    }
    let mut reader = resp.body_mut().as_reader();
    let mut file = File::create(dest).map_err(|e| format!("Failed creating download file: {e}"))?;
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
    Ok(total)
}
