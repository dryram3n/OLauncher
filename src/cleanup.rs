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
];

/// Strict path validator: refuses OS roots, drive roots, user roots, launcher container roots,
/// and OLauncher's own config directory so Cleanup can never wipe unrelated files.
pub fn is_safe_to_delete(path: &Path, olauncher_root: &Path) -> bool {
    let norm_p = normalize_cmp(path);
    let norm_ol = normalize_cmp(olauncher_root);
    if norm_p.is_empty() || norm_p == norm_ol {
        return false;
    }
    // Never delete the OLauncher config directory itself (artwork files inside artwork\ are handled separately)
    let art_dir = normalize_cmp(&olauncher_root.join("artwork"));
    if norm_p.starts_with(&norm_ol) && !norm_p.starts_with(&art_dir) {
        return false;
    }

    // Must have at least Prefix + RootDir + 2 normal components (e.g. E:\Games\MyGame)
    let mut normals = Vec::new();
    for c in path.components() {
        if let Component::Normal(seg) = c {
            normals.push(seg.to_string_lossy().to_ascii_lowercase());
        }
    }
    if normals.len() < 2 {
        return false;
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
    if normals[0] == "users" && normals.len() == 4 && PROTECTED_CONTAINERS.contains(&last) {
        return false;
    }
    if norm_p.contains("..") {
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

    true
}

fn normalize_cmp(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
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

fn dir_name_matches_game(dir_name: &str, game_tokens: &[String]) -> Option<String> {
    let norm = normalize_token(dir_name);
    if norm.len() < 4 || PROTECTED_CONTAINERS.contains(&dir_name.to_ascii_lowercase().as_str()) {
        return None;
    }
    for tok in game_tokens {
        if norm == *tok {
            return Some(format!("Exact folder match for '{tok}'"));
        }
        // Only allow substring match for long, unambiguous titles (>= 8 chars)
        if tok.len() >= 8 && norm.len() >= 6 && (norm.contains(tok) || tok.contains(&norm)) {
            return Some(format!("Partial name match ('{dir_name}')"));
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
            for entry in entries.flatten().take(400) {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if let Some(reason) = dir_name_matches_game(fname, &tokens)
                    && is_safe_to_delete(&p, olauncher_root)
                {
                    let norm = normalize_cmp(&p);
                    if seen_paths.insert(norm) {
                        let (sz, cnt) = compute_dir_size_capped(&p, 50_000);
                        targets.push(CleanupTarget {
                            kind,
                            display_path: p.to_string_lossy().to_string(),
                            path: Some(p),
                            registry_subkey: None,
                            size_bytes: sz,
                            file_count: cnt,
                            risk,
                            // Review items start unchecked so users verify saves/configs intentionally!
                            selected: risk == CleanupRisk::Safe,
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
        if p.is_file() && normalize_cmp(&p).starts_with(&normalize_cmp(&art_dir)) {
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
    scan_uninstall_registry(game, &tokens, &mut uninstaller, &mut targets);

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
            let uninstall_str: String = k
                .get_value::<String, _>("QuietUninstallString")
                .or_else(|_| k.get_value::<String, _>("UninstallString"))
                .unwrap_or_default();

            let loc_match = game_dir_norm.as_deref().is_some_and(|gd| {
                !install_loc.trim().is_empty() && normalize_cmp(Path::new(&install_loc)) == gd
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
        let parts = crate::launcher::split_args(&info.command);
        if let Some((exe, rest)) = parts.split_first() {
            Command::new(exe)
                .args(rest)
                .spawn()
                .map_err(|e| format!("Failed launching uninstaller '{exe}': {e}"))?;
            return Ok(());
        }
    }
    Err("Uninstaller command is empty.".to_string())
}

pub fn execute_cleanup(
    targets: &[CleanupTarget],
    permanent: bool,
    olauncher_root: &Path,
) -> CleanupExecResult {
    let mut res = CleanupExecResult {
        used_recycle_bin: !permanent,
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
                if !p.exists() {
                    continue;
                }
                if !is_safe_to_delete(p, olauncher_root) {
                    res.items_failed += 1;
                    res.errors
                        .push(format!("Blocked protected path: {}", p.display()));
                    continue;
                }
                let ok = if permanent {
                    if p.is_dir() {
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
fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };

    // Double-null-terminated UTF-16 string required by SHFileOperationW
    let mut wide: Vec<u16> = OsStr::new(path).encode_wide().collect();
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
