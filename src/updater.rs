use crate::net;
use crate::storage::now_epoch;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

pub const REPO: &str = "dryram3n/OLauncher";
pub const UPDATE_INTERVAL_SECS: u64 = 24 * 3600;
const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024;
const UPDATE_ASSET: &str = "olauncher.exe";
const CHECKSUMS_ASSET: &str = "SHA256SUMS.txt";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// A pre-release sorts before the matching stable version.
    pub pre: bool,
}

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().trim_start_matches(['v', 'V']);
        if s.is_empty() {
            return None;
        }
        let (without_build, _) = match s.split_once('+') {
            Some((a, b)) => (a, Some(b)),
            None => (s, None),
        };
        let (core, pre) = match without_build.split_once('-') {
            Some((a, b)) => (a, Some(b)),
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
        let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre: pre.is_some_and(|p| !p.is_empty()),
        })
    }

    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version must be semver")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let suffix = if self.pre { "-pre" } else { "" };
        write!(f, "{}.{}.{}{suffix}", self.major, self.minor, self.patch)
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch, !self.pre).cmp(&(
            other.major,
            other.minor,
            other.patch,
            !other.pre,
        ))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: Version,
    pub notes: String,
    pub exe_url: String,
    pub exe_size: Option<u64>,
    pub exe_sha256: Option<String>,
    pub checksum_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StagedUpdate {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        release: ReleaseInfo,
    },
    Ready {
        release: ReleaseInfo,
        staged: StagedUpdate,
    },
    Installing,
    Error(String),
}

#[derive(Debug)]
pub enum UpdateEvent {
    CheckFinished(Result<Option<ReleaseInfo>, String>),
    DownloadFinished {
        release: ReleaseInfo,
        result: Result<StagedUpdate, String>,
    },
}

/// Clean, render-ready blocks parsed from a release's Markdown body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseNoteBlock {
    Heading(String),
    Bullet(String),
    Paragraph(String),
}

fn truncate_note(text: String, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text;
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

fn flush_note_paragraph(pending: &mut Vec<String>, blocks: &mut Vec<ReleaseNoteBlock>) {
    if pending.is_empty() {
        return;
    }
    let joined = pending.join(" ");
    pending.clear();
    let cleaned = clean_inline_markdown(&joined);
    if !cleaned.is_empty() {
        blocks.push(ReleaseNoteBlock::Paragraph(truncate_note(cleaned, 500)));
    }
}

/// Convert simple inline Markdown into clean display text: links become their labels,
/// bold/italic/code markers are stripped, and whitespace is normalized.
fn clean_inline_markdown(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut without_links = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '['
            && let Some(close_rel) = chars[i + 1..].iter().position(|&c| c == ']')
        {
            let close = i + 1 + close_rel;
            if close + 1 < chars.len()
                && chars[close + 1] == '('
                && let Some(close_paren_rel) = chars[close + 2..].iter().position(|&c| c == ')')
            {
                for c in &chars[i + 1..close] {
                    without_links.push(*c);
                }
                i = close + 2 + close_paren_rel + 1;
                continue;
            }
        }
        if chars[i] == '<'
            && let Some(close_rel) = chars[i + 1..].iter().position(|&c| c == '>')
        {
            let inner: String = chars[i + 1..i + 1 + close_rel].iter().collect();
            if inner.starts_with("http://") || inner.starts_with("https://") {
                without_links.push_str(&inner);
                i = i + 1 + close_rel + 1;
                continue;
            }
        }
        without_links.push(chars[i]);
        i += 1;
    }

    let mut out = String::with_capacity(without_links.len());
    let mut iter = without_links.chars().peekable();
    while let Some(c) = iter.next() {
        match c {
            '*' | '~' => {
                if iter.peek() == Some(&c) {
                    iter.next();
                }
            }
            '_' => {
                if iter.peek() == Some(&'_') {
                    iter.next();
                } else {
                    out.push('_');
                }
            }
            '`' => {}
            '\\' => {
                if let Some(next) = iter.peek().copied()
                    && (next.is_ascii_punctuation())
                {
                    iter.next();
                    out.push(next);
                } else {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parse a GitHub release body into clean headings, bullets, and paragraphs.
/// Handles the lightweight Markdown used in release notes and strips HTML comments
/// and "Full Changelog" footer lines.
pub fn parse_release_notes(notes: &str) -> Vec<ReleaseNoteBlock> {
    const MAX_BLOCKS: usize = 60;
    let mut blocks: Vec<ReleaseNoteBlock> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut in_comment = false;

    for raw in notes.lines() {
        if blocks.len() >= MAX_BLOCKS {
            break;
        }
        let mut line_owned = raw.trim().to_string();
        if in_comment {
            if let Some(pos) = line_owned.find("-->") {
                in_comment = false;
                line_owned = line_owned[pos + 3..].trim().to_string();
            } else {
                continue;
            }
        }
        while let Some(start) = line_owned.find("<!--") {
            if let Some(end_rel) = line_owned[start + 4..].find("-->") {
                let end = start + 4 + end_rel + 3;
                line_owned.replace_range(start..end, "");
            } else {
                line_owned.truncate(start);
                in_comment = true;
                break;
            }
        }
        let line = line_owned.trim();
        if line.is_empty() {
            flush_note_paragraph(&mut pending, &mut blocks);
            continue;
        }
        let hash_only = line.chars().all(|c| c == '#');
        if hash_only {
            continue;
        }
        // Horizontal rules, code fences, and generated changelog footers are noise.
        if line.chars().count() >= 3 && line.chars().all(|c| c == '-' || c == '_' || c == '*') {
            flush_note_paragraph(&mut pending, &mut blocks);
            continue;
        }
        if line.starts_with("```") {
            flush_note_paragraph(&mut pending, &mut blocks);
            continue;
        }
        let lower = line.to_ascii_lowercase();
        let footer = lower.trim_start_matches('*').trim_start();
        if footer.starts_with("full changelog") {
            flush_note_paragraph(&mut pending, &mut blocks);
            continue;
        }
        if line.starts_with('#') {
            flush_note_paragraph(&mut pending, &mut blocks);
            let heading = clean_inline_markdown(line.trim_start_matches('#').trim());
            if !heading.is_empty() {
                blocks.push(ReleaseNoteBlock::Heading(truncate_note(heading, 120)));
            }
            continue;
        }
        let bullet = if let Some(rest) = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .or_else(|| line.strip_prefix("+ "))
        {
            Some(rest)
        } else {
            let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 {
                let rest = &line[digits..];
                rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))
            } else {
                None
            }
        };
        if let Some(rest) = bullet {
            flush_note_paragraph(&mut pending, &mut blocks);
            let mut text = rest.trim();
            for prefix in ["[ ] ", "[x] ", "[X] "] {
                if let Some(stripped) = text.strip_prefix(prefix) {
                    text = stripped;
                    break;
                }
            }
            let cleaned = clean_inline_markdown(text);
            if !cleaned.is_empty() {
                blocks.push(ReleaseNoteBlock::Bullet(truncate_note(cleaned, 500)));
            }
            continue;
        }
        pending.push(line.to_string());
    }
    flush_note_paragraph(&mut pending, &mut blocks);
    blocks.truncate(MAX_BLOCKS);
    blocks
}

pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Failed opening file for hashing: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed reading file for hashing: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

pub fn parse_sha256sums(text: &str, filename: &str) -> Option<String> {
    let cleaned = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in cleaned.lines() {
        let trimmed = line.trim();
        let Some((hash, rest)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let name = rest
            .trim_start()
            .trim_start_matches('*')
            .trim_start_matches("./")
            .trim_start_matches(".\\");
        if name.eq_ignore_ascii_case(filename) && is_sha256_hex(hash) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn is_allowed_github_asset_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        host.as_str(),
        "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    )
}

fn parse_asset_digest(digest: &str) -> Option<String> {
    let hash = digest.trim().strip_prefix("sha256:")?;
    if is_sha256_hex(hash) {
        Some(hash.to_ascii_lowercase())
    } else {
        None
    }
}

/// Parse a GitHub `/releases/latest` JSON payload into updater metadata.
pub fn parse_release_json(val: &Value) -> Result<ReleaseInfo, String> {
    if val.get("draft").and_then(Value::as_bool).unwrap_or(false)
        || val
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return Err("Latest release is not a stable release.".to_string());
    }
    let tag = val
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Release metadata is missing tag_name.".to_string())?
        .to_string();
    let version = Version::parse(&tag)
        .ok_or_else(|| format!("Release tag '{tag}' is not a valid version."))?;
    let notes = val
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let mut exe_url: Option<String> = None;
    let mut exe_size: Option<u64> = None;
    let mut exe_sha256: Option<String> = None;
    let mut checksum_url: Option<String> = None;

    if let Some(assets) = val.get("assets").and_then(Value::as_array) {
        for asset in assets {
            let Some(name) = asset.get("name").and_then(Value::as_str) else {
                continue;
            };
            let url = asset
                .get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if name.eq_ignore_ascii_case(UPDATE_ASSET) {
                if !is_allowed_github_asset_url(&url) {
                    return Err("Release asset URL is not an allowed GitHub HTTPS host.".to_string());
                }
                exe_url = Some(url);
                exe_size = asset.get("size").and_then(Value::as_u64);
                exe_sha256 = asset
                    .get("digest")
                    .and_then(Value::as_str)
                    .and_then(parse_asset_digest);
            } else if name.eq_ignore_ascii_case(CHECKSUMS_ASSET)
                && is_allowed_github_asset_url(&url)
            {
                checksum_url = Some(url);
            }
        }
    }

    let exe_url =
        exe_url.ok_or_else(|| "Release does not contain the olauncher.exe asset.".to_string())?;
    if exe_sha256.is_none() && checksum_url.is_none() {
        return Err("Release has no SHA-256 checksum; refusing insecure update.".to_string());
    }

    Ok(ReleaseInfo {
        version,
        notes,
        exe_url,
        exe_size,
        exe_sha256,
        checksum_url,
    })
}

pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let (status, val) = net::get_json(&url, None)?;
    if status == 404 {
        return Err("No published release found on GitHub yet.".to_string());
    }
    if status == 403 || status == 429 {
        return Err(format!(
            "GitHub API rate limit reached (HTTP {status}). Try again later."
        ));
    }
    if status != 200 {
        return Err(format!("GitHub API returned HTTP {status}."));
    }
    parse_release_json(&val)
}

/// Returns `Some(release)` only when the latest GitHub release is newer than this build.
pub fn check_for_update() -> Result<Option<ReleaseInfo>, String> {
    let release = fetch_latest_release()?;
    if release.version > Version::current() {
        Ok(Some(release))
    } else {
        Ok(None)
    }
}

pub fn resolve_expected_sha256(release: &ReleaseInfo) -> Result<String, String> {
    if let Some(hash) = &release.exe_sha256 {
        return Ok(hash.clone());
    }
    let url = release
        .checksum_url
        .as_ref()
        .ok_or_else(|| "Release has no SHA-256 checksum.".to_string())?;
    let bytes = net::download_bytes(url, 1024 * 1024)?;
    let text = String::from_utf8_lossy(&bytes);
    parse_sha256sums(&text, UPDATE_ASSET)
        .ok_or_else(|| "SHA256SUMS.txt does not list olauncher.exe.".to_string())
}

fn default_install_dir() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    if local.trim().is_empty() {
        return None;
    }
    Some(PathBuf::from(local).join("Programs").join("OLauncher"))
}

pub fn installed_exe_path() -> Option<PathBuf> {
    default_install_dir().map(|d| d.join("olauncher.exe"))
}

pub fn current_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Failed locating OLauncher executable: {e}"))
}

#[cfg(windows)]
fn registered_install_dir() -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu.open_subkey(r"Software\OLauncher").ok()?;
    let path: String = key.get_value("InstallPath").ok()?;
    let trimmed = path.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

#[cfg(not(windows))]
fn registered_install_dir() -> Option<PathBuf> {
    None
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => {
            let sa = a.to_string_lossy().replace('/', "\\");
            let sb = b.to_string_lossy().replace('/', "\\");
            sa.trim_end_matches('\\')
                .eq_ignore_ascii_case(sb.trim_end_matches('\\'))
        }
    }
}

/// If running from the per-user installer layout, returns that installed exe target.
pub fn current_installed_exe() -> Option<PathBuf> {
    let cur = current_exe().ok()?;
    if let Some(dir) = registered_install_dir() {
        let exe = dir.join("olauncher.exe");
        if same_path(&cur, &exe) {
            return Some(exe);
        }
    }
    if let Some(exe) = installed_exe_path()
        && same_path(&cur, &exe)
    {
        return Some(exe);
    }
    None
}

pub fn is_installed_layout() -> bool {
    current_installed_exe().is_some()
}

/// Shared staging area for downloaded updates and the swap helper.
pub fn updates_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.trim().is_empty()
    {
        return PathBuf::from(local).join("OLauncher").join("updates");
    }
    std::env::temp_dir().join("OLauncher").join("updates")
}

pub fn staged_exe_path(version: &Version) -> PathBuf {
    updates_dir().join(format!("olauncher-{version}.exe"))
}

const MAX_UPDATE_LOG_BYTES: u64 = 256 * 1024;
static PART_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn append_update_log(line: &str) {
    let dir = updates_dir();
    let _ = fs::create_dir_all(&dir);
    let log_path = dir.join("update.log");
    if let Ok(meta) = fs::metadata(&log_path)
        && meta.len() > MAX_UPDATE_LOG_BYTES
    {
        let _ = fs::rename(&log_path, dir.join("update.log.old"));
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = writeln!(file, "[{}] {line}", now_epoch());
    }
}

/// Remove leftover swap helpers, partial downloads, old staged binaries, and stale `.bak` files.
pub fn cleanup_stale_updater_files() {
    let dir = updates_dir();
    let current = Version::current();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let is_helper = name.starts_with("olauncher-updater-") && name.ends_with(".exe");
            let is_part = name.ends_with(".part") || name.ends_with(".dlpart");
            let is_old_staged = name
                .strip_prefix("olauncher-")
                .and_then(|s| s.strip_suffix(".exe"))
                .and_then(Version::parse)
                .is_some_and(|v| v <= current);
            if is_helper || is_part || is_old_staged {
                let _ = fs::remove_file(&path);
            }
        }
    }
    if let Ok(exe) = current_exe() {
        let bak = exe.with_extension("exe.bak");
        if bak.is_file() {
            let _ = fs::remove_file(&bak);
        }
    }
}

/// Download the release executable, verify its SHA-256, and stage it locally.
pub fn download_and_verify(release: &ReleaseInfo) -> Result<StagedUpdate, String> {
    let expected = resolve_expected_sha256(release)?;
    let dir = updates_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed creating updates folder: {e}"))?;
    let dest = staged_exe_path(&release.version);

    if dest.is_file()
        && sha256_file(&dest)
            .map(|h| h.eq_ignore_ascii_case(&expected))
            .unwrap_or(false)
    {
        return Ok(StagedUpdate {
            path: dest,
            sha256: expected,
        });
    }

    let seq = PART_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(
        "olauncher-{}-{}-{seq}.part",
        release.version,
        std::process::id()
    ));
    let result = (|| -> Result<u64, String> {
        let written = net::download_to_file(&release.exe_url, &tmp, MAX_UPDATE_BYTES)?;
        if let Some(size) = release.exe_size
            && written != size
        {
            return Err(format!(
                "Downloaded size mismatch (expected {size} bytes, got {written})."
            ));
        }
        let actual = sha256_file(&tmp)?;
        if !actual.eq_ignore_ascii_case(&expected) {
            return Err(format!(
                "SHA-256 mismatch for update: expected {expected}, got {actual}."
            ));
        }
        Ok(written)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    let _ = fs::remove_file(&dest);
    if fs::rename(&tmp, &dest).is_err() {
        if let Err(e) = fs::copy(&tmp, &dest) {
            let _ = fs::remove_file(&tmp);
            let _ = fs::remove_file(&dest);
            return Err(format!("Failed staging update executable: {e}"));
        }
        let _ = fs::remove_file(&tmp);
    }

    Ok(StagedUpdate {
        path: dest,
        sha256: expected,
    })
}

/// Copy the running executable to the updates folder and launch it in helper mode.
/// The helper waits for this process to exit, verifies the staged exe again, swaps it
/// into place (keeping a `.bak` rollback copy), and relaunches OLauncher.
pub fn launch_update_helper(
    staged: &StagedUpdate,
    target: &Path,
    expected_version: &Version,
) -> Result<(), String> {
    if !staged.path.is_file() {
        return Err("Staged update executable is missing.".to_string());
    }
    let cur = current_exe()?;
    let dir = updates_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Failed creating updates folder: {e}"))?;
    cleanup_stale_updater_files();

    let helper = dir.join(format!("olauncher-updater-{}.exe", std::process::id()));
    fs::copy(&cur, &helper).map_err(|e| format!("Failed preparing update helper: {e}"))?;

    let mut cmd = Command::new(&helper);
    cmd.arg("--apply-update")
        .arg("--staged")
        .arg(&staged.path)
        .arg("--target")
        .arg(target)
        .arg("--parent-pid")
        .arg(std::process::id().to_string())
        .arg("--sha256")
        .arg(&staged.sha256)
        .arg("--version")
        .arg(expected_version.to_string())
        .arg("--relaunch")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }

    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed launching update helper: {e}"))
}

pub fn run_apply_update_helper(args: &[String]) -> Result<(), String> {
    let result = apply_update_helper_inner(args);
    match &result {
        Ok(()) => append_update_log("Update applied successfully."),
        Err(e) => append_update_log(&format!("Update failed: {e}")),
    }
    result
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == name {
            return args.get(i + 1).cloned();
        }
        // Skip flag value pairs so a value matching a flag name is never mistaken for a flag
        if matches!(
            args[i].as_str(),
            "--staged" | "--target" | "--sha256" | "--parent-pid" | "--version"
        ) {
            i += 2;
        } else {
            i += 1;
        }
    }
    None
}

fn wait_for_process_exit(pid: u32, timeout: Duration) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
        use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return true;
        }
        let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
        let rc = WaitForSingleObject(handle, ms);
        CloseHandle(handle);
        rc == WAIT_OBJECT_0
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, timeout);
        thread::sleep(Duration::from_secs(2));
        true
    }
}

fn remove_file_with_retry(path: &Path) -> Result<(), String> {
    let mut last_err = String::new();
    for attempt in 0..20 {
        match fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                last_err = e.to_string();
                if attempt < 19 {
                    thread::sleep(Duration::from_millis(150));
                }
            }
        }
    }
    Err(last_err)
}

fn rename_with_retry(from: &Path, to: &Path) -> Result<(), String> {
    let mut last_err = String::new();
    for attempt in 0..30 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e.to_string();
                if e.raw_os_error() == Some(17) {
                    return Err(last_err);
                }
                if attempt < 29 {
                    thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }
    Err(last_err)
}

fn spawn_updated(target: &Path) -> Result<(), String> {
    let mut cmd = Command::new(target);
    if let Some(parent) = target.parent() {
        cmd.current_dir(parent);
    }
    cmd.arg("--updated")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(DETACHED_PROCESS);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed launching updated OLauncher: {e}"))
}

fn apply_update_helper_inner(args: &[String]) -> Result<(), String> {
    let staged = PathBuf::from(
        arg_value(args, "--staged").ok_or_else(|| "Missing --staged argument.".to_string())?,
    );
    let target = PathBuf::from(
        arg_value(args, "--target").ok_or_else(|| "Missing --target argument.".to_string())?,
    );
    let expected_sha = arg_value(args, "--sha256")
        .ok_or_else(|| "Missing --sha256 argument.".to_string())?
        .to_ascii_lowercase();
    let parent_pid: u32 = arg_value(args, "--parent-pid")
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "Missing or invalid --parent-pid argument.".to_string())?;
    let version = arg_value(args, "--version").unwrap_or_else(|| "unknown".to_string());
    let relaunch = args.iter().any(|a| a == "--relaunch");

    if !is_sha256_hex(&expected_sha) {
        return Err("Invalid expected SHA-256 value.".to_string());
    }
    // Restrict update helper strictly to OLauncher's own staged updates & registered install location
    let allowed_updates = updates_dir();
    let staged_in_updates = staged
        .parent()
        .is_some_and(|p| same_path(p, &allowed_updates));
    if !staged_in_updates || !staged.is_file() {
        return Err(format!("Staged update path rejected: {}", staged.display()));
    }
    let target_name_ok = target
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(UPDATE_ASSET));
    let target_dir_ok = target.parent().is_some_and(|p| {
        registered_install_dir().is_some_and(|d| same_path(&d, p))
            || default_install_dir().is_some_and(|d| same_path(&d, p))
    });
    if !target_name_ok || !target_dir_ok {
        return Err(format!(
            "Target executable path rejected: {}",
            target.display()
        ));
    }

    if !wait_for_process_exit(parent_pid, Duration::from_secs(45)) {
        return Err("Timed out waiting for OLauncher to exit before updating.".to_string());
    }

    let actual = sha256_file(&staged)?;
    if !actual.eq_ignore_ascii_case(&expected_sha) {
        return Err(format!(
            "Staged update failed integrity check (expected {expected_sha}, got {actual})."
        ));
    }

    let parent = target
        .parent()
        .ok_or_else(|| "Target executable has no parent folder.".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("Failed creating install folder: {e}"))?;

    // Stage into target's own folder first (atomic same-volume swap, never partial overwrite)
    let local_new = target.with_extension("exe.new");
    let _ = remove_file_with_retry(&local_new);
    if fs::rename(&staged, &local_new).is_err() {
        fs::copy(&staged, &local_new)
            .map_err(|e| format!("Failed copying staged update into install folder: {e}"))?;
        if let Ok(f) = File::open(&local_new) {
            let _ = f.sync_all();
        }
    }
    let new_sha = sha256_file(&local_new)?;
    if !new_sha.eq_ignore_ascii_case(&expected_sha) {
        let _ = fs::remove_file(&local_new);
        return Err("Local staged update failed integrity verification.".to_string());
    }

    let backup = target.with_extension("exe.bak");
    if let Err(e) = remove_file_with_retry(&backup) {
        let _ = fs::remove_file(&local_new);
        return Err(format!("Failed clearing previous backup executable: {e}"));
    }
    let had_target = target.is_file();
    if had_target && let Err(e) = rename_with_retry(&target, &backup) {
        let _ = fs::remove_file(&local_new);
        return Err(format!("Failed backing up current executable: {e}"));
    }

    if let Err(e) = rename_with_retry(&local_new, &target) {
        if had_target {
            let _ = rename_with_retry(&backup, &target);
        }
        let _ = fs::remove_file(&local_new);
        return Err(format!("Failed swapping updated executable into place: {e}"));
    }
    let _ = fs::remove_file(&staged);

    if relaunch && let Err(e) = spawn_updated(&target) {
        let _ = remove_file_with_retry(&target);
        if had_target {
            let _ = rename_with_retry(&backup, &target);
            let _ = spawn_updated(&target);
        }
        return Err(e);
    }

    append_update_log(&format!(
        "Replaced {} with version {version} (backup: {}).",
        target.display(),
        backup.display()
    ));
    refresh_install_metadata(&target, &version);
    Ok(())
}

/// Best-effort refresh of the Add/Remove Programs version after an in-app update so
/// Windows Settings and the installer's "already installed" screen report the new
/// version even if the updater's version resource is somehow unavailable.
fn refresh_install_metadata(target: &Path, version: &str) {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

        let Some(parent_dir) = target.parent() else {
            return;
        };
        let is_registered_target = registered_install_dir()
            .map(|dir| same_path(&dir, parent_dir))
            .unwrap_or(false)
            || default_install_dir()
                .map(|dir| same_path(&dir, parent_dir))
                .unwrap_or(false);
        if !is_registered_target {
            return;
        }
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(key) = hkcu.open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\OLauncher",
            KEY_SET_VALUE,
        ) {
            let _ = key.set_value("DisplayVersion", &version.to_string());
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (target, version);
    }
}
