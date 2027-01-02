use crate::models::{GameEntry, GameSource};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupTargetKind {
    InstallDir,
    AppDataRoaming,
    AppDataLocal,
    AppDataLocalLow,
    SavedGames,
    DocumentsMyGames,
    ProgramData,
    Temp,
    ArtworkCache,
    RegistryHkcu,
    RegistryHklm,
}

impl CleanupTargetKind {
    pub fn label(self) -> &'static str {
        match self {
            CleanupTargetKind::InstallDir => "Install Folder",
            CleanupTargetKind::AppDataRoaming => "AppData Roaming",
            CleanupTargetKind::AppDataLocal => "AppData Local",
            CleanupTargetKind::AppDataLocalLow => "AppData LocalLow",
            CleanupTargetKind::SavedGames => "Saved Games",
            CleanupTargetKind::DocumentsMyGames => "Documents / My Games",
            CleanupTargetKind::ProgramData => "ProgramData",
            CleanupTargetKind::Temp => "Temp Cache",
            CleanupTargetKind::ArtworkCache => "OLauncher Art Cache",
            CleanupTargetKind::RegistryHkcu => "Registry (HKCU)",
            CleanupTargetKind::RegistryHklm => "Registry (HKLM)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupRisk {
    Safe,
    Review,
    AdminOnly,
}

#[derive(Debug, Clone)]
pub struct CleanupTarget {
    pub kind: CleanupTargetKind,
    pub display_path: String,
    pub path: Option<PathBuf>,
    pub registry_subkey: Option<String>,
    pub size_bytes: u64,
    pub file_count: u64,
    pub risk: CleanupRisk,
    pub selected: bool,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct UninstallerInfo {
    pub display_name: String,
    pub command: String,
    pub is_steam_uri: bool,
}

#[derive(Debug, Clone)]
pub struct CleanupScanResult {
    pub game_title: String,
    pub uninstaller: Option<UninstallerInfo>,
    pub targets: Vec<CleanupTarget>,
    pub total_bytes_found: u64,
}

#[derive(Debug, Clone, Default)]
pub struct CleanupExecResult {
    pub items_deleted: usize,
    pub items_failed: usize,
    pub bytes_reclaimed: u64,
    pub errors: Vec<String>,
    pub used_recycle_bin: bool,
}

const PROTECTED_CONTAINERS: &[&str] = &[
    "windows",
    "system32",
    "syswow64",
    "program files",
    "program files (x86)",
    "programdata",
    "users",
    "desktop",
    "documents",
    "downloads",
    "music",
    "videos",
    "pictures",
    "appdata",
    "roaming",
    "local",
    "locallow",
    "temp",
    "saved games",
    "my games",
    "steam",
    "steamlibrary",
    "steamapps",
    "common",
    "epic",
    "epic games",
    "games",
    "xboxgames",
    "xbox games",
    "gog galaxy",
    "ubisoft game launcher",
    "ea games",
    "battlenet",
    "battle.net",
    "riot games",
    "hoyo",
    "hoyoplay",
    "olauncher",
    "microsoft",
    "packages",
    "google",
    "nvidia",
    "amd",
    "intel",
    "discord",
    "mozilla",
    "adobe",
    "docker",
    "jetbrains",
    "python",
    "apple",
    "spotify",
    "valve",
];

fn strip_verbatim_prefix(s: &str) -> &str {
    if let Some(rest) = s.strip_prefix(r"\\?\unc\") {
        return rest;
    }
    s.strip_prefix(r"\\?\").unwrap_or(s)
}

fn is_under_boundary(norm_path: &str, norm_base: &str) -> bool {
    if norm_base.is_empty() {
        return false;
    }
    if norm_path == norm_base {
        return true;
    }
    norm_path
        .strip_prefix(norm_base)
        .is_some_and(|rest| rest.starts_with('\\'))
}

fn is_strictly_inside(norm_path: &str, norm_base: &str) -> bool {
    if norm_base.is_empty() {
        return false;
    }
    norm_path
        .strip_prefix(norm_base)
        .is_some_and(|rest| rest.starts_with('\\') && rest.len() > 1)
}

/// Strict path validator: refuses OS roots, drive roots, user roots, launcher container roots,
/// relative paths, traversal, symlinks pointing to protected targets, and OLauncher's own config directory.
pub fn is_safe_to_delete(path: &Path, olauncher_root: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    // Reject parent traversal components
    let mut has_disk_prefix = false;
    let mut normals = Vec::new();
    for c in path.components() {
        match c {
            Component::Prefix(p) => match p.kind() {
                std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_) => {
                    has_disk_prefix = true;
                }
                _ => return false,
            },
            Component::ParentDir => return false,
            Component::Normal(seg) => {
                let s = seg.to_string_lossy().to_ascii_lowercase();
                if s.contains(':') {
                    return false;
                }
                normals.push(s);
            }
            _ => {}
        }
    }
    if !has_disk_prefix || normals.len() < 2 {
        return false;
    }

    let norm_p = normalize_cmp(path);
    let norm_ol = normalize_cmp(olauncher_root);
    if norm_p.is_empty() {
        return false;
    }

    // Never delete the OLauncher config directory itself (artwork files strictly inside artwork\ are allowed)
    if !norm_ol.is_empty() {
        if norm_p == norm_ol {
            return false;
        }
        let art_dir = normalize_cmp(&olauncher_root.join("artwork"));
        if is_under_boundary(&norm_p, &norm_ol) && !is_strictly_inside(&norm_p, &art_dir) {
            return false;
        }
    }

    let last = normals.last().map(|s| s.as_str()).unwrap_or("");
    if PROTECTED_CONTAINERS.contains(&last) {
        return false;
    }

    // Refuse Windows / Program Files root levels or direct children of Users/<name>
    if normals[0] == "windows"
        || normals[0] == "system volume information"
        || normals[0] == "$recycle.bin"
    {
        return false;
    }
    if (normals[0] == "program files" || normals[0] == "program files (x86)") && normals.len() < 3 {
        return false;
    }
    if normals[0] == "users" && normals.len() <= 3 {
        // C:\Users\Alice or C:\Users\Alice\Documents
        return false;
    }

    // Check against known env profile roots
    for env_key in [
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "WINDIR",
        "TEMP",
    ] {
        if let Ok(val) = std::env::var(env_key) {
            let norm_e = normalize_cmp(Path::new(&val));
            if !norm_e.is_empty() && norm_p == norm_e {
                return false;
            }
        }
    }

    // If the path already exists on disk and is a symlink/junction, validate its resolved target as well
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return false;
    }
    #[cfg(windows)]
    if let Ok(meta) = fs::symlink_metadata(path) {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }

    true
}

fn normalize_cmp(path: &Path) -> String {
    let raw = path
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    strip_verbatim_prefix(&raw).to_string()
}

pub fn normalize_token(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn candidate_match_tokens(game: &GameEntry) -> Vec<String> {
    let mut set = HashSet::new();
    let t = normalize_token(&game.title);
    if t.len() >= 5 {
        set.insert(t);
    }
    if let Some(ref dir) = game.install_dir
        && let Some(fname) = Path::new(dir).file_name().and_then(|n| n.to_str())
    {
        let fn_norm = normalize_token(fname);
        if fn_norm.len() >= 5
            && !PROTECTED_CONTAINERS.contains(&fname.to_ascii_lowercase().as_str())
        {
            set.insert(fn_norm);
        }
    }
    set.into_iter().collect()
}

fn dir_name_matches_game(dir_name: &str, game_tokens: &[String]) -> Option<(String, bool)> {
    let norm = normalize_token(dir_name);
    if norm.len() < 4 || PROTECTED_CONTAINERS.contains(&dir_name.to_ascii_lowercase().as_str()) {
        return None;
    }
    for tok in game_tokens {
        if norm == *tok {
            return Some((format!("Exact folder match for '{tok}'"), true));
        }
        // Only allow forward match where the directory name contains a long unambiguous game token.
        // Never allow reverse substring (tok.contains(&norm)), which matches unrelated apps like Google/Discord.
        if tok.len() >= 10 && norm.len() >= 10 && norm.contains(tok) {
            return Some((format!("Partial name match ('{dir_name}')"), false));
        }
    }
    None
}

pub fn scan_game_leftovers(game: &GameEntry, olauncher_root: &Path) -> CleanupScanResult {
    let mut targets = Vec::new();
    let mut seen_paths = HashSet::new();
    let tokens = candidate_match_tokens(game);

    // 1. Official uninstaller discovery
    let mut uninstaller = if game.source == GameSource::Steam
        && let Some(ref sid) = game.source_id
        && !sid.is_empty()
        && sid.chars().all(|c| c.is_ascii_digit())
    {
        Some(UninstallerInfo {
            display_name: format!("Steam Uninstall ({})", game.title),
            command: format!("steam://uninstall/{sid}"),
            is_steam_uri: true,
        })
    } else {
        None
    };

    // 2. Install directory
    if let Some(ref dir) = game.install_dir {
        let p = PathBuf::from(dir);
        if p.exists() && is_safe_to_delete(&p, olauncher_root) {
            let (sz, cnt) = compute_dir_size_capped(&p, 250_000);
            let norm = normalize_cmp(&p);
            if seen_paths.insert(norm) {
                targets.push(CleanupTarget {
                    kind: CleanupTargetKind::InstallDir,
                    display_path: p.to_string_lossy().to_string(),
                    path: Some(p),
                    registry_subkey: None,
                    size_bytes: sz,
                    file_count: cnt,
                    risk: CleanupRisk::Safe,
                    selected: true,
                    reason: "Primary game install directory".to_string(),
                });
            }
        }
    }

    // 3. Leftover user data / cache folders
    let mut roots: Vec<(CleanupTargetKind, PathBuf, CleanupRisk)> = Vec::new();
    if let Ok(v) = std::env::var("APPDATA") {
        roots.push((
            CleanupTargetKind::AppDataRoaming,
            PathBuf::from(v),
            CleanupRisk::Review,
        ));
    }
    if let Ok(v) = std::env::var("LOCALAPPDATA") {
        let pb = PathBuf::from(&v);
        roots.push((
            CleanupTargetKind::AppDataLocal,
            pb.clone(),
            CleanupRisk::Review,
        ));
        if let Some(parent) = pb.parent() {
            roots.push((
                CleanupTargetKind::AppDataLocalLow,
                parent.join("LocalLow"),
                CleanupRisk::Review,
            ));
        }
    }
    if let Ok(v) = std::env::var("USERPROFILE") {
        let up = PathBuf::from(v);
        roots.push((
            CleanupTargetKind::SavedGames,
            up.join("Saved Games"),
            CleanupRisk::Review,
        ));
        roots.push((
            CleanupTargetKind::DocumentsMyGames,
            up.join("Documents").join("My Games"),
            CleanupRisk::Review,
        ));
    }
    if let Ok(v) = std::env::var("PROGRAMDATA") {
        roots.push((
            CleanupTargetKind::ProgramData,
            PathBuf::from(v),
            CleanupRisk::Review,
        ));
    }
    if let Ok(v) = std::env::var("TEMP") {
        roots.push((CleanupTargetKind::Temp, PathBuf::from(v), CleanupRisk::Safe));
    }

    if !tokens.is_empty() {
        for (kind, root, risk) in roots {
            if !root.is_dir() {
                continue;
            }
            let Ok(entries) = fs::read_dir(&root) else {
                continue;
            };
            for entry in entries.flatten().take(2000) {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if let Some((reason, is_exact)) = dir_name_matches_game(fname, &tokens)
                    && is_safe_to_delete(&p, olauncher_root)
                {
                    let norm = normalize_cmp(&p);
                    if seen_paths.insert(norm) {
                        let (sz, cnt) = compute_dir_size_capped(&p, 50_000);
                        let effective_risk = if is_exact { risk } else { CleanupRisk::Review };
                        targets.push(CleanupTarget {
                            kind,
                            display_path: p.to_string_lossy().to_string(),
                            path: Some(p),
                            registry_subkey: None,
                            size_bytes: sz,
                            file_count: cnt,
                            risk: effective_risk,
                            // Only exact Safe matches auto-select; Review and partial matches start unchecked.
                            selected: is_exact && effective_risk == CleanupRisk::Safe,
                            reason,
                        });
                    }
                }
            }
        }
    }

    // 4. Cached artwork inside OLauncher's own art cache
    let art_dir = olauncher_root.join("artwork");
    for p_str in [
        &game.cover_path,
        &game.hero_path,
        &game.icon_path,
        &game.logo_path,
    ]
    .into_iter()
    .flatten()
    {
        let p = PathBuf::from(p_str);
        if p.is_file() && is_strictly_inside(&normalize_cmp(&p), &normalize_cmp(&art_dir)) {
            let norm = normalize_cmp(&p);
            if seen_paths.insert(norm) {
                let sz = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                targets.push(CleanupTarget {
                    kind: CleanupTargetKind::ArtworkCache,
                    display_path: p.to_string_lossy().to_string(),
                    path: Some(p),
                    registry_subkey: None,
                    size_bytes: sz,
                    file_count: 1,
                    risk: CleanupRisk::Safe,
                    selected: true,
                    reason: "Cached cover/hero artwork in OLauncher".to_string(),
                });
            }
        }
    }

    // 5. Uninstall registry keys (Windows)
    #[cfg(windows)]
    scan_uninstall_registry(game, &tokens, olauncher_root, &mut uninstaller, &mut targets);

    let total_bytes_found = targets.iter().map(|t| t.size_bytes).sum();

    CleanupScanResult {
        game_title: game.title.clone(),
        uninstaller,
        targets,
        total_bytes_found,
    }
}

#[cfg(windows)]
fn scan_uninstall_registry(
    game: &GameEntry,
    tokens: &[String],
    olauncher_root: &Path,
    uninstaller: &mut Option<UninstallerInfo>,
    targets: &mut Vec<CleanupTarget>,
) {
    use winreg::RegKey;
    use winreg::enums::*;

    let title_norm = normalize_token(&game.title);
    let game_dir_norm = game
        .install_dir
        .as_deref()
        .map(|d| normalize_cmp(Path::new(d)));

    let hives = [
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            true,
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            false,
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            false,
        ),
    ];

    for (hive, sub_path, is_hkcu) in hives {
        let root = RegKey::predef(hive);
        let Ok(uninst_key) = root.open_subkey(sub_path) else {
            continue;
        };
        for name in uninst_key.enum_keys().flatten() {
            let Ok(k) = uninst_key.open_subkey(&name) else {
                continue;
            };
            let display_name: String = k.get_value("DisplayName").unwrap_or_default();
            let install_loc: String = k.get_value("InstallLocation").unwrap_or_default();
            // Prefer interactive UninstallString over silent QuietUninstallString so users see prompts
            let uninstall_str: String = k
                .get_value::<String, _>("UninstallString")
                .or_else(|_| k.get_value::<String, _>("QuietUninstallString"))
                .unwrap_or_default();

            let loc_match = game_dir_norm.as_deref().is_some_and(|gd| {
                !install_loc.trim().is_empty()
                    && is_safe_to_delete(Path::new(&install_loc), olauncher_root)
                    && normalize_cmp(Path::new(&install_loc)) == gd
            });
            let name_norm = normalize_token(&display_name);
            let name_match = !name_norm.is_empty()
                && ((title_norm.len() >= 4 && name_norm == title_norm)
                    || tokens.iter().any(|t| t == &name_norm));

            if loc_match || name_match {
                if uninstaller.is_none() && !uninstall_str.trim().is_empty() {
                    *uninstaller = Some(UninstallerInfo {
                        display_name: if display_name.is_empty() {
                            game.title.clone()
                        } else {
                            display_name.clone()
                        },
                        command: uninstall_str,
                        is_steam_uri: false,
                    });
                }
                let full_sub = format!(r"{sub_path}\{name}");
                targets.push(CleanupTarget {
                    kind: if is_hkcu {
                        CleanupTargetKind::RegistryHkcu
                    } else {
                        CleanupTargetKind::RegistryHklm
                    },
                    display_path: format!("{}\\{full_sub}", if is_hkcu { "HKCU" } else { "HKLM" }),
                    path: None,
                    registry_subkey: Some(full_sub),
                    size_bytes: 0,
                    file_count: 1,
                    risk: if is_hkcu {
                        CleanupRisk::Review
                    } else {
                        CleanupRisk::AdminOnly
                    },
                    selected: false,
                    reason: format!("Uninstall entry: '{display_name}'"),
                });
            }
        }
    }
}

pub fn compute_dir_size_capped(dir: &Path, max_files: usize) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut count = 0u64;
    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if entry.file_type().is_file() {
            if let Ok(m) = entry.metadata() {
                bytes = bytes.saturating_add(m.len());
            }
            count += 1;
            if count as usize >= max_files {
                break;
            }
        }
    }
    (bytes, count)
}

pub fn parse_uninstaller_command(raw: &str) -> Option<(String, Vec<String>)> {
    let expanded = crate::install_core::expand_env_vars(raw);
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(after) = trimmed.strip_prefix('"') {
        let (exe, rest) = after.split_once('"')?;
        let exe = exe.trim();
        if exe.is_empty() {
            return None;
        }
        return Some((exe.to_string(), crate::launcher::split_args(rest)));
    }
    // Unquoted command line: test progressively longer prefixes ending in .exe that exist on disk
    // so paths with spaces (e.g. C:\Program Files\Game\unins000.exe /S) are never hijacked as C:\Program.
    let lower = trimmed.to_ascii_lowercase();
    let mut search = 0usize;
    while let Some(rel) = lower[search..].find(".exe") {
        let end = search + rel + 4;
        let next_ok = end == trimmed.len()
            || trimmed[end..].starts_with(|c: char| c.is_ascii_whitespace());
        if next_ok {
            let candidate = trimmed[..end].trim();
            if Path::new(candidate).is_file() {
                return Some((
                    candidate.to_string(),
                    crate::launcher::split_args(&trimmed[end..]),
                ));
            }
        }
        search = end;
    }
    let parts = crate::launcher::split_args(trimmed);
    let (exe, rest) = parts.split_first()?;
    if Path::new(exe).is_file() {
        Some((exe.clone(), rest.to_vec()))
    } else {
        None
    }
}

pub fn is_valid_hkcu_uninstall_subkey(sub: &str) -> bool {
    const PREFIX: &str = r"software\microsoft\windows\currentversion\uninstall\";
    let norm = sub.replace('/', "\\");
    let lower = norm.to_ascii_lowercase();
    let Some(child) = lower.strip_prefix(PREFIX) else {
        return false;
    };
    !child.is_empty() && !child.contains('\\') && child != "." && child != ".."
}

pub fn run_official_uninstaller(info: &UninstallerInfo) -> Result<(), String> {
    if info.is_steam_uri {
        if !crate::launcher::is_allowed_uri(&info.command) {
            return Err("Blocked invalid uninstall URI.".to_string());
        }
        return open::that(&info.command)
            .map_err(|e| format!("Failed opening Steam uninstaller: {e}"));
    }
    #[cfg(windows)]
    {
        use std::process::Command;
        if let Some((exe, rest)) = parse_uninstaller_command(&info.command) {
            Command::new(&exe)
                .args(&rest)
                .spawn()
                .map_err(|e| format!("Failed launching uninstaller '{exe}': {e}"))?;
            return Ok(());
        }
        Err("Could not safely locate the uninstaller executable on disk.".to_string())
    }
    #[cfg(not(windows))]
    Err("Uninstaller execution is only supported on Windows.".to_string())
}

pub fn execute_cleanup(
    targets: &[CleanupTarget],
    permanent: bool,
    olauncher_root: &Path,
) -> CleanupExecResult {
    let mut res = CleanupExecResult {
        used_recycle_bin: cfg!(windows) && !permanent,
        ..Default::default()
    };

    for t in targets {
        if !t.selected {
            continue;
        }
        match t.kind {
            CleanupTargetKind::RegistryHklm => {
                // Admin-protected hive: skip safely without forcing elevation
                continue;
            }
            CleanupTargetKind::RegistryHkcu =>
            {
                #[cfg(windows)]
                if let Some(ref sub) = t.registry_subkey {
                    if !is_valid_hkcu_uninstall_subkey(sub) {
                        res.items_failed += 1;
                        res.errors
                            .push(format!("Blocked invalid registry key: {}", t.display_path));
                        continue;
                    }
                    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
                    match hkcu.delete_subkey_all(sub) {
                        Ok(()) => res.items_deleted += 1,
                        Err(e) => {
                            res.items_failed += 1;
                            res.errors.push(format!("{}: {e}", t.display_path));
                        }
                    }
                }
            }
            _ => {
                let Some(ref p) = t.path else { continue };
                let Ok(meta) = fs::symlink_metadata(p) else {
                    continue;
                };
                if !is_safe_to_delete(p, olauncher_root) {
                    res.items_failed += 1;
                    res.errors
                        .push(format!("Blocked protected path: {}", p.display()));
                    continue;
                }
                let ok = if permanent {
                    if meta.file_type().is_dir() {
                        fs::remove_dir_all(p)
                    } else {
                        fs::remove_file(p)
                    }
                    .map_err(|e| e.to_string())
                } else {
                    move_to_recycle_bin(p)
                };
                match ok {
                    Ok(()) => {
                        res.items_deleted += 1;
                        res.bytes_reclaimed = res.bytes_reclaimed.saturating_add(t.size_bytes);
                    }
                    Err(e) => {
                        res.items_failed += 1;
                        res.errors.push(format!("{}: {e}", p.display()));
                    }
                }
            }
        }
    }
    res
}

#[cfg(windows)]
struct ComGuard(bool);

#[cfg(windows)]
impl ComGuard {
    fn init_sta() -> Self {
        use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
        Self(hr >= 0)
    }
}

#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows_sys::Win32::System::Com::CoUninitialize() };
        }
    }
}

#[cfg(windows)]
fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };

    if !path.is_absolute() {
        return Err("Refused relative path for Recycle Bin.".to_string());
    }
    let clean_str = path.to_string_lossy();
    let stripped = strip_verbatim_prefix(&clean_str);
    if stripped.contains('\0') {
        return Err("Invalid NUL character in path.".to_string());
    }
    let _com = ComGuard::init_sta();

    // Double-null-terminated UTF-16 string required by SHFileOperationW
    let mut wide: Vec<u16> = OsStr::new(stripped).encode_wide().collect();
    wide.push(0);
    wide.push(0);

    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: wide.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc == 0 && op.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(format!("Recycle Bin operation returned code {rc}"))
    }
}

#[cfg(not(windows))]
fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
    .map_err(|e| e.to_string())
}
