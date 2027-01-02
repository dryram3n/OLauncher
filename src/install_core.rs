//! Shared Windows installation helpers used by both the OLauncher app (uninstall mode)
//! and the standalone `olauncher-setup` installer.
//!
//! Everything here is per-user (HKCU + folders the user owns) so setup never needs a
//! UAC prompt, matching the existing updater layout:
//!   `HKCU\Software\OLauncher\InstallPath` -> install folder containing `olauncher.exe`.

#![allow(dead_code)]

use std::cmp::Ordering;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};

pub const APP_NAME: &str = "OLauncher";
pub const EXE_NAME: &str = "olauncher.exe";
pub const APP_REG_SUBKEY: &str = r"Software\OLauncher";
pub const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\OLauncher";
/// Inno Setup key written by OLauncher installers up to v0.1.1 (AppId + `_is1`).
pub const LEGACY_UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{B6C2E0F7-4C1A-4E7A-9D5B-2F3A8D3C1E42}_is1";
pub const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "OLauncher";

pub const SUPPORT_URL: &str = "https://github.com/dryram3n/OLauncher/issues";
pub const UPDATES_URL: &str = "https://github.com/dryram3n/OLauncher/releases";
pub const ABOUT_URL: &str = "https://github.com/dryram3n/OLauncher";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstalledKind {
    /// Registered by `olauncher-setup` (this installer) or a newer build with `--uninstall`.
    Current,
    /// Installed by the older Inno Setup installer (`unins000.exe`).
    LegacyInno,
    /// Files present without any uninstall registration (for example a copied portable build).
    Unmanaged,
}

#[derive(Debug, Clone, Default)]
pub struct RegistryInfo {
    pub install_path: Option<PathBuf>,
    pub own_version: Option<String>,
    pub own_location: Option<PathBuf>,
    pub own_key_present: bool,
    pub legacy_version: Option<String>,
    pub legacy_location: Option<PathBuf>,
    pub legacy_uninstaller: Option<PathBuf>,
    pub legacy_key_present: bool,
    pub run_value: Option<String>,
    pub config_start_with_windows: Option<bool>,
}

/// A previously installed OLauncher copy discovered on this machine.
#[derive(Debug, Clone)]
pub struct ExistingInstall {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub exe_present: bool,
    pub version: Option<String>,
    pub kind: InstalledKind,
    pub legacy_uninstaller: Option<PathBuf>,
    pub desktop_shortcut: bool,
    pub start_menu_shortcut: bool,
    pub startup_enabled: bool,
}

// ---------------------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------------------

pub fn env_path(var: &str) -> Option<PathBuf> {
    let value = std::env::var(var).ok()?;
    if value.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(value))
    }
}

pub fn local_app_data() -> Option<PathBuf> {
    env_path("LOCALAPPDATA")
}

pub fn roaming_app_data() -> Option<PathBuf> {
    env_path("APPDATA")
}

pub fn default_install_dir() -> PathBuf {
    match local_app_data() {
        Some(local) => local.join("Programs").join(APP_NAME),
        None => PathBuf::from(r"C:\Program Files\OLauncher"),
    }
}

pub fn shared_data_dir() -> Option<PathBuf> {
    local_app_data().map(|local| local.join(APP_NAME))
}

pub fn updates_dir() -> Option<PathBuf> {
    shared_data_dir().map(|d| d.join("updates"))
}

pub fn user_data_dir() -> Option<PathBuf> {
    roaming_app_data().map(|roaming| roaming.join(APP_NAME))
}

pub fn config_file() -> Option<PathBuf> {
    user_data_dir().map(|d| d.join("config.json"))
}

/// Renders a path for display/registry without a trailing separator (except drive roots).
pub fn clean_path_string(path: &Path) -> String {
    let s = path.to_string_lossy().replace('/', "\\");
    let trimmed = s.trim_end_matches('\\');
    let is_root = trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':';
    if is_root {
        format!("{trimmed}\\")
    } else if trimmed.is_empty() {
        s
    } else {
        trimmed.to_string()
    }
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (fs::canonicalize(a), fs::canonicalize(b))
        && ca == cb
    {
        return true;
    }
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let na = norm(a);
    let nb = norm(b);
    !na.is_empty() && na == nb
}

/// True for `C:\`, `D:\`, or a UNC share root - folders we must never install into or remove.
pub fn is_drive_root(path: &Path) -> bool {
    let text = clean_path_string(path);
    let trimmed = text.trim_end_matches('\\');
    if trimmed.len() == 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        return true;
    }
    let mut comps = Path::new(&text).components();
    matches!(
        (comps.next(), comps.next(), comps.next()),
        (
            Some(std::path::Component::Prefix(_)),
            Some(std::path::Component::RootDir),
            None
        )
    )
}

/// Expands `%VAR%` references (case-insensitive) in a user-typed path.
pub fn expand_env_vars(input: &str) -> String {
    let mut known: Vec<(String, String)> = std::env::vars().collect();
    known.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let name = &after[..end];
            if !name.is_empty() && !name.contains('\\') && !name.contains('/') {
                if let Some((_, value)) = known.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
                    out.push_str(value);
                } else {
                    out.push('%');
                    out.push_str(name);
                    out.push('%');
                }
                rest = &after[end + 1..];
                continue;
            }
        }
        out.push('%');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Normalizes and validates a user-entered install folder.
pub fn normalize_install_dir(raw: &str) -> Result<PathBuf, String> {
    let mut text = raw.trim();
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        text = text[1..text.len() - 1].trim();
    }
    if text.is_empty() {
        return Err("Enter an install location.".to_string());
    }
    let expanded = expand_env_vars(text).replace('/', "\\");
    if expanded.trim().is_empty() {
        return Err("Enter an install location.".to_string());
    }
    if expanded.chars().any(|c| c.is_control()) {
        return Err("The install location contains invalid characters.".to_string());
    }
    if expanded.contains(['<', '>', '"', '|', '?', '*']) {
        return Err("The install location contains characters Windows does not allow.".to_string());
    }
    let mut path = PathBuf::from(expanded.trim());
    if !path.is_absolute() {
        return Err("Enter a full path, like C:\\Games\\OLauncher.".to_string());
    }
    let mut has_disk_prefix = false;
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    for component in path.components() {
        match component {
            std::path::Component::Prefix(p) => {
                if matches!(p.kind(), std::path::Prefix::Disk(_)) {
                    has_disk_prefix = true;
                } else {
                    return Err("Choose a folder on a local drive.".to_string());
                }
            }
            std::path::Component::ParentDir | std::path::Component::CurDir => {
                return Err("Install path cannot contain '.' or '..' segments.".to_string());
            }
            std::path::Component::Normal(name) => {
                let text = name.to_string_lossy();
                if text.contains(':') {
                    return Err("Folder names cannot contain ':'.".to_string());
                }
                if text.ends_with('.') || text.ends_with(' ') {
                    return Err("Folder names can't end with a space or a period.".to_string());
                }
                let upper = text.to_ascii_uppercase();
                let stem = upper.split('.').next().unwrap_or(&upper);
                if RESERVED.contains(&stem) {
                    return Err("Folder name uses a reserved Windows device name.".to_string());
                }
            }
            std::path::Component::RootDir => {}
        }
    }
    if !has_disk_prefix {
        return Err("Choose a folder on a local drive.".to_string());
    }
    // Bare drive-relative paths like "C:Games" are not absolute; verified above.
    let cleaned = clean_path_string(&path);
    path = PathBuf::from(cleaned.clone());
    if is_drive_root(&path) {
        return Err("Choose a folder inside a drive, not the drive itself.".to_string());
    }
    if let Some(parent) = path.parent()
        && parent.as_os_str().is_empty()
    {
        return Err("Choose a folder on a local drive.".to_string());
    }
    Ok(path)
}

pub fn exe_path_in(dir: &Path) -> PathBuf {
    dir.join(EXE_NAME)
}

// ---------------------------------------------------------------------------------------
// Known folders, disk space
// ---------------------------------------------------------------------------------------

#[cfg(windows)]
fn known_folder(id: windows_sys::core::GUID) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;

    unsafe {
        let mut pw: windows_sys::core::PWSTR = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(&id, 0, std::ptr::null_mut(), &mut pw);
        let path_opt = if hr >= 0 && !pw.is_null() {
            let mut len = 0usize;
            while *pw.add(len) != 0 {
                len += 1;
            }
            let os = OsString::from_wide(std::slice::from_raw_parts(pw, len));
            Some(PathBuf::from(os))
        } else {
            None
        };
        if !pw.is_null() {
            CoTaskMemFree(pw as *const core::ffi::c_void);
        }
        let path = path_opt?;
        if path.as_os_str().is_empty() {
            None
        } else {
            Some(path)
        }
    }
}

#[cfg(not(windows))]
fn known_folder(_id: ()) -> Option<PathBuf> {
    None
}

pub fn desktop_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        known_folder(windows_sys::Win32::UI::Shell::FOLDERID_Desktop)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn start_menu_programs_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        known_folder(windows_sys::Win32::UI::Shell::FOLDERID_Programs)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn desktop_shortcut_path() -> Option<PathBuf> {
    desktop_dir().map(|d| d.join(format!("{APP_NAME}.lnk")))
}

pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    start_menu_programs_dir().map(|d| d.join(format!("{APP_NAME}.lnk")))
}

/// Free bytes available to the current user on the volume that will hold `target`.
pub fn free_space_bytes(target: &Path) -> Option<u64> {
    let mut probe = target.to_path_buf();
    while !probe.is_dir() {
        match probe.parent() {
            Some(parent) if parent != probe => probe = parent.to_path_buf(),
            _ => return None,
        }
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let wide: Vec<u16> = probe
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut free_to_caller: u64 = 0;
        let ok = GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_to_caller,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if ok != 0 { Some(free_to_caller) } else { None }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

// ---------------------------------------------------------------------------------------
// Versions
// ---------------------------------------------------------------------------------------

fn parse_version_parts(text: &str) -> Option<Vec<u64>> {
    let trimmed = text.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let core = trimmed
        .split(['-', '+', ' ', '\t'])
        .next()
        .unwrap_or(trimmed);
    let mut parts = Vec::new();
    for part in core.split('.') {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            break;
        }
        parts.push(digits.parse::<u64>().ok()?);
    }
    if parts.is_empty() { None } else { Some(parts) }
}

/// Compares dotted numeric versions (`0.1.1` vs `0.1.2`). Missing components count as zero.
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let pa = parse_version_parts(a)?;
    let pb = parse_version_parts(b)?;
    for i in 0..pa.len().max(pb.len()).max(4) {
        let va = pa.get(i).copied().unwrap_or(0);
        let vb = pb.get(i).copied().unwrap_or(0);
        match va.cmp(&vb) {
            Ordering::Equal => continue,
            other => return Some(other),
        }
    }
    Some(Ordering::Equal)
}

#[repr(C)]
struct VsFixedFileInfo {
    signature: u32,
    struc_version: u32,
    file_version_ms: u32,
    file_version_ls: u32,
    product_version_ms: u32,
    product_version_ls: u32,
    file_flags_mask: u32,
    file_flags: u32,
    file_os: u32,
    file_type: u32,
    file_subtype: u32,
    file_date_ms: u32,
    file_date_ls: u32,
}

/// Reads the numeric `FILEVERSION` resource from a Windows executable (e.g. `0.1.1`).
pub fn read_exe_version(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
        };

        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), &mut handle);
        if size == 0 || size > 16 * 1024 * 1024 {
            return None;
        }
        let mut buf: Vec<u32> = vec![0; (size as usize).div_ceil(4)];
        if GetFileVersionInfoW(
            wide.as_ptr(),
            0,
            size,
            buf.as_mut_ptr() as *mut core::ffi::c_void,
        ) == 0
        {
            return None;
        }
        let sub: Vec<u16> = vec![b'\\' as u16, 0];
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if VerQueryValueW(
            buf.as_ptr() as *const core::ffi::c_void,
            sub.as_ptr(),
            &mut ptr,
            &mut len,
        ) == 0
            || ptr.is_null()
            || (len as usize) < std::mem::size_of::<VsFixedFileInfo>()
        {
            return None;
        }
        let info = std::ptr::read_unaligned(ptr as *const VsFixedFileInfo);
        if info.signature != 0xFEEF04BD {
            return None;
        }
        let major = info.file_version_ms >> 16;
        let minor = info.file_version_ms & 0xFFFF;
        let patch = info.file_version_ls >> 16;
        let build = info.file_version_ls & 0xFFFF;
        Some(if build > 0 {
            format!("{major}.{minor}.{patch}.{build}")
        } else {
            format!("{major}.{minor}.{patch}")
        })
    }
    #[cfg(not(windows))]
    {
        None
    }
}

// ---------------------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------------------

fn read_string(key: &RegKey, name: &str) -> Option<String> {
    let value: String = key.get_value(name).ok()?;
    let trimmed = value.trim().trim_matches('"').trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// Preserves surrounding quotes so command lines like `"C:\Path\app.exe" --background`
/// keep their leading quote intact for parsing.
fn read_raw_string(key: &RegKey, name: &str) -> Option<String> {
    let value: String = key.get_value(name).ok()?;
    let trimmed = value.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn parse_uninstaller_path(raw: &str) -> Option<PathBuf> {
    let text = raw.trim();
    if let Some(rest) = text.strip_prefix('"') {
        let end = rest.find('"')?;
        Some(PathBuf::from(&rest[..end]))
    } else {
        let exe_end = text.to_ascii_lowercase().find(".exe").map(|i| i + 4);
        match exe_end {
            Some(end) => Some(PathBuf::from(&text[..end])),
            None => text.split_whitespace().next().map(PathBuf::from),
        }
    }
}

fn dir_from_raw(raw: Option<String>) -> Option<PathBuf> {
    let value = raw?;
    let expanded = expand_env_vars(&value);
    let trimmed = expanded
        .trim()
        .trim_matches('"')
        .trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

pub fn read_registry_info() -> RegistryInfo {
    let mut info = RegistryInfo::default();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(software) = hkcu.open_subkey(APP_REG_SUBKEY) else {
        // Still read uninstall / run info below.
        return read_registry_info_tail(info);
    };
    info.install_path = dir_from_raw(read_string(&software, "InstallPath"));
    read_registry_info_tail(info)
}

fn read_registry_info_tail(mut info: RegistryInfo) -> RegistryInfo {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    if let Ok(key) = hkcu.open_subkey(UNINSTALL_SUBKEY) {
        info.own_key_present = true;
        info.own_version = read_string(&key, "DisplayVersion");
        info.own_location = dir_from_raw(read_string(&key, "InstallLocation"));
    }

    if let Ok(key) = hkcu.open_subkey(LEGACY_UNINSTALL_SUBKEY) {
        info.legacy_key_present = true;
        info.legacy_version = read_string(&key, "DisplayVersion");
        info.legacy_location = dir_from_raw(
            read_string(&key, "InstallLocation")
                .or_else(|| read_string(&key, "Inno Setup: App Path")),
        );
        info.legacy_uninstaller = read_raw_string(&key, "UninstallString")
            .and_then(|s| parse_uninstaller_path(&s))
            .filter(|p| p.is_file())
            .or_else(|| {
                info.legacy_location
                    .as_ref()
                    .map(|d| d.join("unins000.exe"))
                    .filter(|p| p.is_file())
            });
    }

    if let Ok(run) = hkcu.open_subkey(RUN_SUBKEY) {
        info.run_value = read_raw_string(&run, RUN_VALUE);
    }

    info.config_start_with_windows = read_config_startup_flag();
    info
}

pub fn read_config_startup_flag() -> Option<bool> {
    let path = config_file()?;
    let text = fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("start_with_windows").and_then(|v| v.as_bool())
}

pub fn parse_run_target(raw: &str) -> Option<PathBuf> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(rest) = text.strip_prefix('"') {
        let end = rest.find('"')?;
        Some(PathBuf::from(&rest[..end]))
    } else {
        let lower = text.to_ascii_lowercase();
        if let Some(end) = lower.find(".exe") {
            Some(PathBuf::from(&text[..end + 4]))
        } else {
            text.split_whitespace().next().map(PathBuf::from)
        }
    }
}

/// Checks whether a folder already looks like an OLauncher installation.
pub fn probe_existing_install(info: &RegistryInfo) -> Option<ExistingInstall> {
    let registry_indicated = info.install_path.is_some()
        || info.own_key_present
        || info.legacy_key_present
        || info.own_location.is_some()
        || info.legacy_location.is_some();
    let default_dir = default_install_dir();

    let mut dir: Option<PathBuf> = None;
    if let Some(p) = info.install_path.as_ref() {
        dir = Some(p.clone());
    }
    if dir.is_none()
        && let Some(p) = info.own_location.as_ref()
    {
        dir = Some(p.clone());
    }
    if dir.is_none()
        && let Some(p) = info.legacy_location.as_ref()
        && (exe_path_in(p).is_file() || p.join("unins000.exe").is_file() || info.legacy_key_present)
    {
        dir = Some(p.clone());
    }
    if dir.is_none() && exe_path_in(&default_dir).is_file() {
        dir = Some(default_dir.clone());
    }
    if dir.is_none()
        && let Some(unins) = info.legacy_uninstaller.as_ref()
        && let Some(parent) = unins.parent()
    {
        dir = Some(parent.to_path_buf());
    }
    if dir.is_none() && registry_indicated && info.legacy_key_present {
        // Registry claims an install even though the location is unknown.
        dir = Some(default_dir.clone());
    }

    let dir = dir?;
    // Ignore noise: no files and no registration at all.
    let exe = exe_path_in(&dir);
    let exe_present = exe.is_file();
    let legacy_unins_in_dir = dir.join("unins000.exe");
    if !exe_present && !legacy_unins_in_dir.is_file() && !registry_indicated {
        return None;
    }

    let legacy_uninstaller = if info.legacy_key_present {
        if legacy_unins_in_dir.is_file() {
            Some(legacy_unins_in_dir.clone())
        } else {
            info.legacy_uninstaller
                .clone()
                .filter(|p| p.is_file() || same_path(p.parent().unwrap_or(Path::new("")), &dir))
        }
    } else {
        // Never treat an unrelated Inno Setup uninstaller as ours unless OLauncher's
        // legacy registration key points at this folder.
        None
    };

    let legacy_matches = info.legacy_key_present
        && (info
            .legacy_location
            .as_ref()
            .map(|d| same_path(d, &dir))
            .unwrap_or(false)
            || legacy_uninstaller
                .as_ref()
                .and_then(|p| p.parent())
                .map(|p| same_path(p, &dir))
                .unwrap_or(false));
    let own_matches = info
        .own_location
        .as_ref()
        .map(|d| same_path(d, &dir))
        .unwrap_or(false);

    let kind = if legacy_matches {
        InstalledKind::LegacyInno
    } else if info.own_key_present && own_matches {
        InstalledKind::Current
    } else {
        InstalledKind::Unmanaged
    };

    // Version precedence: actual exe resource (survives in-app auto updates), then
    // matching uninstall entries (covers older builds without a version resource).
    let mut version = read_exe_version(&exe);
    if version.is_none() {
        if own_matches {
            version = info.own_version.clone();
        }
        if version.is_none() && legacy_matches {
            version = info.legacy_version.clone();
        }
        if version.is_none() {
            version = info
                .own_version
                .clone()
                .or_else(|| info.legacy_version.clone());
        }
    }

    let desktop_shortcut = desktop_shortcut_path()
        .map(|p| shortcut_targets_exe(&p, &exe))
        .unwrap_or(false);
    let start_menu_shortcut = start_menu_shortcut_path()
        .map(|p| shortcut_targets_exe(&p, &exe))
        .unwrap_or(false);
    let run_matches = info
        .run_value
        .as_deref()
        .and_then(parse_run_target)
        .map(|p| same_path(&p, &exe))
        .unwrap_or(false);
    let startup_enabled = info.config_start_with_windows.unwrap_or(run_matches);

    Some(ExistingInstall {
        dir,
        exe,
        exe_present,
        version,
        kind,
        legacy_uninstaller,
        desktop_shortcut,
        start_menu_shortcut,
        startup_enabled,
    })
}

pub fn detect_existing_install() -> Option<ExistingInstall> {
    let info = read_registry_info();
    probe_existing_install(&info)
}

/// Writes `HKCU\Software\OLauncher\InstallPath` plus the Add/Remove Programs entry
/// consumed by Windows Settings and the in-app updater.
pub fn write_install_registry(
    dir: &Path,
    exe: &Path,
    version: &str,
    estimated_size_bytes: u64,
) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let dir_text = clean_path_string(dir);
    let exe_text = clean_path_string(exe);

    let (app_key, _) = hkcu
        .create_subkey(APP_REG_SUBKEY)
        .map_err(|e| format!("Failed writing install path: {e}"))?;
    app_key
        .set_value("InstallPath", &dir_text)
        .map_err(|e| format!("Failed writing install path: {e}"))?;

    let (uninst, _) = hkcu
        .create_subkey(UNINSTALL_SUBKEY)
        .map_err(|e| format!("Failed registering uninstaller: {e}"))?;
    let install_location = format!("{dir_text}\\");
    let display_icon = format!("{exe_text},0");
    let uninstall_string = format!("\"{exe_text}\" --uninstall");
    let quiet_uninstall = format!("\"{exe_text}\" --uninstall --silent");
    let estimated_kb = ((estimated_size_bytes / 1024).max(1)).min(u32::MAX as u64) as u32;

    let set_str = |key: &RegKey, name: &str, value: &str| -> Result<(), String> {
        key.set_value(name, &value.to_string())
            .map_err(|e| format!("Failed writing '{name}': {e}"))
    };
    set_str(&uninst, "DisplayName", APP_NAME)?;
    set_str(&uninst, "DisplayVersion", version)?;
    set_str(&uninst, "Publisher", APP_NAME)?;
    set_str(&uninst, "InstallLocation", &install_location)?;
    set_str(&uninst, "DisplayIcon", &display_icon)?;
    set_str(&uninst, "UninstallString", &uninstall_string)?;
    set_str(&uninst, "QuietUninstallString", &quiet_uninstall)?;
    set_str(&uninst, "URLInfoAbout", ABOUT_URL)?;
    set_str(&uninst, "URLUpdateInfo", UPDATES_URL)?;
    set_str(&uninst, "HelpLink", SUPPORT_URL)?;
    uninst
        .set_value("NoModify", &1u32)
        .map_err(|e| format!("Failed registering uninstaller: {e}"))?;
    uninst
        .set_value("NoRepair", &1u32)
        .map_err(|e| format!("Failed registering uninstaller: {e}"))?;
    uninst
        .set_value("EstimatedSize", &estimated_kb)
        .map_err(|e| format!("Failed registering uninstaller: {e}"))?;

    Ok(())
}

/// Removes the legacy Inno Setup uninstaller and its registry entry once we have taken
/// over an older installation, so Add/Remove Programs never shows a duplicate or a
/// dangling entry.
pub fn cleanup_legacy_inno(dir: &Path) {
    let info = read_registry_info();
    if !info.legacy_key_present {
        // No OLauncher legacy registration key: leave any unrelated Inno uninstaller alone.
        return;
    }
    let location_matches = info
        .legacy_location
        .as_ref()
        .map(|d| same_path(d, dir))
        .unwrap_or(false)
        || info
            .legacy_uninstaller
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| same_path(p, dir))
            .unwrap_or(false);
    if !location_matches {
        return;
    }
    for name in ["unins000.exe", "unins000.dat", "unins000.msg"] {
        let _ = remove_file_retry(&dir.join(name), 10);
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(LEGACY_UNINSTALL_SUBKEY);
}

/// Deletes app registry entries that belong to the given executable's directory.
pub fn remove_registry_for_install(exe: &Path) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let dir = exe.parent().unwrap_or(Path::new(""));

    let info = read_registry_info();

    // HKCU\Software\OLauncher
    let default_dir = default_install_dir();
    let install_path_matches = info
        .install_path
        .as_ref()
        .map(|p| same_path(p, dir))
        .unwrap_or_else(|| !info.own_key_present && same_path(&default_dir, dir));
    if install_path_matches {
        let _ = hkcu.delete_subkey_all(APP_REG_SUBKEY);
    }

    // Our own Add/Remove Programs entry.
    let own_matches = info
        .own_location
        .as_ref()
        .map(|p| same_path(p, dir))
        .unwrap_or_else(|| same_path(&default_dir, dir));
    if info.own_key_present && own_matches {
        let _ = hkcu.delete_subkey_all(UNINSTALL_SUBKEY);
    }

    // Legacy Inno entry and files.
    let legacy_matches = info
        .legacy_location
        .as_ref()
        .map(|p| same_path(p, dir))
        .unwrap_or(false)
        || info
            .legacy_uninstaller
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| same_path(p, dir))
            .unwrap_or(false);
    if legacy_matches {
        for name in ["unins000.exe", "unins000.dat", "unins000.msg"] {
            let _ = remove_file_retry(&dir.join(name), 5);
        }
        if info.legacy_key_present {
            let _ = hkcu.delete_subkey_all(LEGACY_UNINSTALL_SUBKEY);
        }
    }

    // Startup entry, only when it belongs to this installation.
    if let Some(raw) = info.run_value.as_deref()
        && parse_run_target(raw)
            .map(|p| same_path(&p, exe))
            .unwrap_or(false)
        && let Ok(run) = hkcu.open_subkey_with_flags(RUN_SUBKEY, KEY_WRITE)
    {
        let _ = run.delete_value(RUN_VALUE);
    }
}

/// Ensures the app's "Start with Windows" setting is consistent in both the Run key
/// and `%APPDATA%\OLauncher\config.json`.
pub fn sync_start_with_windows(exe: &Path, enabled: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if enabled {
        let exe_text = clean_path_string(exe);
        let value = format!("\"{exe_text}\" --background");
        let (run, _) = hkcu
            .create_subkey(RUN_SUBKEY)
            .map_err(|e| format!("Failed updating startup entry: {e}"))?;
        run.set_value(RUN_VALUE, &value)
            .map_err(|e| format!("Failed updating startup entry: {e}"))?;
    } else if let Ok(run) = hkcu.open_subkey_with_flags(RUN_SUBKEY, KEY_WRITE) {
        let _ = run.delete_value(RUN_VALUE);
    }
    patch_config_startup(enabled);
    Ok(())
}

fn patch_config_startup(enabled: bool) {
    let Some(path) = config_file() else {
        return;
    };
    if path.is_file() {
        let Ok(raw) = fs::read_to_string(&path) else {
            return;
        };
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&raw) else {
            // Never clobber a config we cannot parse; the app will reconcile it on save.
            return;
        };
        let Some(obj) = value.as_object_mut() else {
            return;
        };
        if obj.get("start_with_windows").and_then(|v| v.as_bool()) == Some(enabled) {
            return;
        }
        obj.insert(
            "start_with_windows".to_string(),
            serde_json::Value::Bool(enabled),
        );
        let Ok(pretty) = serde_json::to_string_pretty(&value) else {
            return;
        };
        let _ = write_text_atomic(&path, &pretty);
    } else if enabled {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = write_text_atomic(&path, "{\n  \"start_with_windows\": true\n}\n");
    }
}

fn write_text_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    let mut last_err = None;
    for attempt in 0..4 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 3 {
                    std::thread::sleep(Duration::from_millis(25 * (attempt + 1) as u64));
                }
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

// ---------------------------------------------------------------------------------------
// Shortcuts (WScript.Shell via hidden PowerShell, values passed through env vars)
// ---------------------------------------------------------------------------------------

fn system_powershell_exe() -> PathBuf {
    let root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("WINDIR"))
        .unwrap_or_else(|_| r"C:\Windows".to_string());
    let candidate = PathBuf::from(root)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    if candidate.is_file() {
        candidate
    } else {
        PathBuf::from("powershell.exe")
    }
}

fn run_hidden_powershell(
    script: &str,
    envs: &[(&str, String)],
) -> Result<std::process::Output, String> {
    let mut cmd = Command::new(system_powershell_exe());
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        script,
    ])
    .stdin(Stdio::null())
    .stderr(Stdio::null())
    .stdout(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output()
        .map_err(|e| format!("Failed to launch PowerShell helper: {e}"))
}

pub fn create_shortcut(
    lnk: &Path,
    target: &Path,
    working_dir: &Path,
    icon: &Path,
    description: &str,
) -> Result<(), String> {
    if let Some(parent) = lnk.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Failed creating shortcut folder '{}': {e}",
                parent.display()
            )
        })?;
    }
    let _ = fs::remove_file(lnk);
    let script = "\
$ErrorActionPreference = 'Stop'; \
$ws = New-Object -ComObject WScript.Shell; \
$sc = $ws.CreateShortcut($env:OL_LNK_PATH); \
$sc.TargetPath = $env:OL_TARGET; \
$sc.WorkingDirectory = $env:OL_CWD; \
$sc.IconLocation = $env:OL_ICON; \
$sc.Description = $env:OL_DESC; \
$sc.Save()";
    let icon_value = format!("{},0", clean_path_string(icon));
    let output = run_hidden_powershell(
        script,
        &[
            ("OL_LNK_PATH", clean_path_string(lnk)),
            ("OL_TARGET", clean_path_string(target)),
            ("OL_CWD", clean_path_string(working_dir)),
            ("OL_ICON", icon_value),
            ("OL_DESC", description.to_string()),
        ],
    )?;
    if output.status.success() && lnk.is_file() {
        Ok(())
    } else {
        Err(format!(
            "Failed creating shortcut '{}'.",
            lnk.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("shortcut")
        ))
    }
}

pub fn shortcut_target(lnk: &Path) -> Option<PathBuf> {
    if !lnk.is_file() {
        return None;
    }
    let script = "$ws = New-Object -ComObject WScript.Shell; $ws.CreateShortcut($env:OL_LNK_PATH).TargetPath";
    let output = run_hidden_powershell(script, &[("OL_LNK_PATH", clean_path_string(lnk))]).ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    if line.is_empty() {
        None
    } else {
        Some(PathBuf::from(line))
    }
}

pub fn shortcut_targets_exe(lnk: &Path, exe: &Path) -> bool {
    shortcut_target(lnk)
        .map(|t| same_path(&t, exe))
        .unwrap_or(false)
}

/// Creates the requested shortcuts, or removes stale OLauncher shortcuts when an
/// option was unchecked. Never deletes a shortcut that points somewhere else.
/// Both locations are attempted even if one of them fails, so a single failure never
/// silently skips the other shortcut.
pub fn apply_shortcut_options(exe: &Path, desktop: bool, start_menu: bool) -> Result<(), String> {
    let cwd = exe.parent().unwrap_or(Path::new("."));
    let description = "OLauncher - Unified Game Launcher";
    let mut errors: Vec<String> = Vec::new();

    match desktop_shortcut_path() {
        Some(lnk) => {
            if desktop {
                if let Err(e) = create_shortcut(&lnk, exe, cwd, exe, description) {
                    errors.push(e);
                }
            } else if shortcut_targets_exe(&lnk, exe) {
                let _ = fs::remove_file(&lnk);
            }
        }
        None if desktop => errors.push("Could not locate the Desktop folder.".to_string()),
        None => {}
    }

    match start_menu_shortcut_path() {
        Some(lnk) => {
            if start_menu {
                if let Err(e) = create_shortcut(&lnk, exe, cwd, exe, description) {
                    errors.push(e);
                }
            } else if shortcut_targets_exe(&lnk, exe) {
                let _ = fs::remove_file(&lnk);
            }
        }
        None if start_menu => errors.push("Could not locate the Start Menu folder.".to_string()),
        None => {}
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" "))
    }
}

/// Removes Desktop / Start Menu shortcuts that point at `exe`.
pub fn remove_shortcuts_for_exe(exe: &Path) -> usize {
    let mut removed = 0;
    for lnk in [desktop_shortcut_path(), start_menu_shortcut_path()]
        .into_iter()
        .flatten()
    {
        if shortcut_targets_exe(&lnk, exe) && remove_file_retry(&lnk, 5) {
            removed += 1;
        }
    }
    removed
}

// ---------------------------------------------------------------------------------------
// Processes and files
// ---------------------------------------------------------------------------------------

/// Stops OLauncher processes running from `install_dir`, never touching the current
/// process or copies launched from other folders (for example a dev build).
pub fn stop_running_olauncher(install_dir: &Path, skip_pid: Option<u32>) -> Result<(), String> {
    let exe = exe_path_in(install_dir);
    let script = "\
$target = [IO.Path]::GetFullPath($env:OL_TARGET_EXE); \
$skip = 0; if ($env:OL_SKIP_PID -match '^\\d+$') { $skip = [int]$env:OL_SKIP_PID }; \
$procs = @(Get-Process -Name 'olauncher' -ErrorAction SilentlyContinue | Where-Object { \
  if ($_.Id -eq $skip) { return $false }; \
  try { $p = $_.Path; $p -and ([IO.Path]::GetFullPath($p) -ieq $target) } catch { $false } \
}); \
foreach ($proc in $procs) { try { $null = $proc.CloseMainWindow() } catch {} }; \
foreach ($proc in $procs) { try { if (-not $proc.WaitForExit(1500)) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue; $null = $proc.WaitForExit(3000) } } catch {} }; \
exit 0";
    let output = run_hidden_powershell(
        script,
        &[
            ("OL_TARGET_EXE", clean_path_string(&exe)),
            ("OL_SKIP_PID", skip_pid.unwrap_or(0).to_string()),
        ],
    )?;
    if output.status.success() {
        std::thread::sleep(Duration::from_millis(120));
        Ok(())
    } else {
        Err("Failed while closing running OLauncher processes.".to_string())
    }
}

pub fn remove_file_retry(path: &Path, attempts: u32) -> bool {
    if !path.exists() {
        return true;
    }
    for attempt in 0..attempts.max(1) {
        match fs::remove_file(path) {
            Ok(()) => return true,
            Err(_) if attempt + 1 < attempts => {
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(_) => return false,
        }
    }
    false
}

/// Removes leftover updater/uninstall-staging files that we own in the install folder.
/// Legacy Inno uninstaller files are handled separately by `cleanup_legacy_inno` once the
/// legacy registration has been confirmed to belong to this folder.
pub fn remove_install_leftovers(dir: &Path) {
    for name in ["olauncher.exe.bak", "olauncher.exe.new"] {
        let _ = remove_file_retry(&dir.join(name), 10);
    }
}

pub fn remove_dir_if_empty(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut entries) => {
            if entries.next().is_none() {
                fs::remove_dir(dir).is_ok()
            } else {
                false
            }
        }
        Err(_) => false,
    }
}

/// Removes `%LOCALAPPDATA%\OLauncher\updates` (and the parent if it becomes empty).
pub fn remove_updates_cache() {
    let Some(root) = shared_data_dir() else {
        return;
    };
    let updates = root.join("updates");
    if updates.exists() {
        let _ = fs::remove_dir_all(&updates);
    }
    let _ = remove_dir_if_empty(&root);
}

/// Removes `%APPDATA%\OLauncher` (settings, library, profiles, artwork).
pub fn remove_user_data() -> Result<(), String> {
    let Some(root) = user_data_dir() else {
        return Ok(());
    };
    if !root.exists() {
        return Ok(());
    }
    fs::remove_dir_all(&root).map_err(|e| format!("Failed removing '{}': {e}", root.display()))
}

pub fn ensure_wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

// ---------------------------------------------------------------------------------------
// Tests (run as part of `cargo test` in the main binary crate)
// ---------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_handles_padding_and_prefixes() {
        assert_eq!(compare_versions("0.1.1", "0.1.1"), Some(Ordering::Equal));
        assert_eq!(compare_versions("v0.1.1", "0.1.1.0"), Some(Ordering::Equal));
        assert_eq!(compare_versions("0.1.1", "0.1.2"), Some(Ordering::Less));
        assert_eq!(compare_versions("0.2", "0.1.9"), Some(Ordering::Greater));
        assert_eq!(compare_versions("1.0.0", "1.0.0.1"), Some(Ordering::Less));
        assert_eq!(
            compare_versions("0.1.1-beta", "0.1.1"),
            Some(Ordering::Equal)
        );
        assert_eq!(compare_versions("not-a-version", "0.1.1"), None);
    }

    #[test]
    fn env_expansion_is_case_insensitive_and_preserves_unknown() {
        let expanded = expand_env_vars("%localappdata%\\Programs\\OLauncher");
        let local = std::env::var("LOCALAPPDATA").unwrap();
        assert_eq!(expanded, format!("{local}\\Programs\\OLauncher"));
        assert_eq!(
            expand_env_vars("%NOT_A_REAL_VAR_XYZ%\\x"),
            "%NOT_A_REAL_VAR_XYZ%\\x"
        );
    }

    #[test]
    fn normalize_rejects_bad_paths_and_cleans_good_ones() {
        assert!(normalize_install_dir("   ").is_err());
        assert!(normalize_install_dir("relative\\folder").is_err());
        assert!(normalize_install_dir("C:\\").is_err());
        assert!(normalize_install_dir("C:\\bad<name>").is_err());
        assert!(normalize_install_dir("C:\\Games\\OLauncher.").is_err());
        assert!(normalize_install_dir("C:\\Games\\OLauncher \\Sub").is_err());
        let p = normalize_install_dir("  \"C:/Games/OLauncher/\"  ").unwrap();
        assert_eq!(clean_path_string(&p), r"C:\Games\OLauncher");
        let spaced = normalize_install_dir("C:\\Program Files\\OLauncher").unwrap();
        assert_eq!(clean_path_string(&spaced), r"C:\Program Files\OLauncher");
    }

    #[test]
    fn drive_root_detection() {
        assert!(is_drive_root(Path::new(r"C:\")));
        assert!(!is_drive_root(Path::new(r"C:\Games")));
    }

    #[test]
    fn clean_path_keeps_drive_root() {
        assert_eq!(
            clean_path_string(Path::new(r"C:\Games\OLauncher\")),
            r"C:\Games\OLauncher"
        );
        assert_eq!(clean_path_string(Path::new(r"C:\")), r"C:\");
    }
}
