use crate::models::{GameEntry, GameSource, LaunchVariant};
use crate::scanner::steam::is_noise_exe;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

fn find_steam_roots_for_captures() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push_root = |p: PathBuf| {
        if p.is_dir() && seen.insert(p.to_string_lossy().to_lowercase()) {
            roots.push(p);
        }
    };
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::*;
        for (hive, sub, val) in [
            (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Valve\Steam",
                "InstallPath",
            ),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"),
        ] {
            if let Ok(key) = RegKey::predef(hive).open_subkey(sub)
                && let Ok(p) = key.get_value::<String, _>(val)
            {
                push_root(PathBuf::from(p.replace('/', "\\")));
            }
        }
    }
    for cand in [
        r"C:\Program Files (x86)\Steam",
        r"C:\Program Files\Steam",
        r"D:\Steam",
        r"E:\Steam",
    ] {
        push_root(PathBuf::from(cand));
    }
    roots
}

#[cfg(windows)]
fn resolve_known_user_folder(is_videos: bool) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Pictures, FOLDERID_Videos, SHGetKnownFolderPath};
    let fid = if is_videos {
        &FOLDERID_Videos
    } else {
        &FOLDERID_Pictures
    };
    let mut pwstr = std::ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(fid, 0, std::ptr::null_mut(), &mut pwstr) };
    if pwstr.is_null() {
        return None;
    }
    let result = if hr >= 0 {
        let mut len = 0usize;
        unsafe {
            while *pwstr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(pwstr, len);
            Some(PathBuf::from(OsString::from_wide(slice)))
        }
    } else {
        None
    };
    unsafe { CoTaskMemFree(pwstr as _) };
    result
}

#[cfg(not(windows))]
fn resolve_known_user_folder(_is_videos: bool) -> Option<PathBuf> {
    None
}

/// Discover local screenshots/captures for a game across Steam userdata, Xbox Game Bar,
/// Windows Screenshots, and NVIDIA App / ShadowPlay folders. Returns up to 24 newest image paths.
pub fn find_game_captures(game: &GameEntry) -> Vec<PathBuf> {
    let mut found: Vec<(u64, PathBuf)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // 1. Steam screenshots: <Steam>/userdata/<uid>/760/remote/<appid>/screenshots
    if game.source == GameSource::Steam
        && let Some(ref appid) = game.source_id
        && !appid.is_empty()
        && appid.chars().all(|c| c.is_ascii_digit())
    {
        for steam_root in find_steam_roots_for_captures() {
            let userdata = steam_root.join("userdata");
            let Ok(rd) = fs::read_dir(&userdata) else {
                continue;
            };
            for uid in rd.flatten() {
                let shot_dir = uid
                    .path()
                    .join("760")
                    .join("remote")
                    .join(appid)
                    .join("screenshots");
                collect_images_in_dir(&shot_dir, None, &mut seen, &mut found);
            }
        }
    }

    // 2. Xbox Game Bar (Videos\Captures), Pictures\Screenshots, and NVIDIA (Videos\<GameTitle>)
    let norm_title = normalize_capture_key(&game.title);
    let home_opt = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    let videos_opt = resolve_known_user_folder(true)
        .or_else(|| home_opt.as_ref().map(|h| h.join("Videos")));
    let pictures_opt = resolve_known_user_folder(false)
        .or_else(|| home_opt.as_ref().map(|h| h.join("Pictures")));

    if norm_title.len() >= 3 {
        if let Some(ref videos) = videos_opt {
            if let Ok(rd) = fs::read_dir(videos) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        let fname = entry.file_name().to_string_lossy().to_string();
                        let norm_dir = normalize_capture_key(&fname);
                        if !norm_dir.is_empty()
                            && (norm_dir == norm_title
                                || (norm_title.len() >= 5 && norm_dir.contains(&norm_title)))
                        {
                            collect_images_in_dir(&p, None, &mut seen, &mut found);
                        }
                    }
                }
            }
            collect_images_in_dir(
                &videos.join("Captures"),
                Some(&game.title),
                &mut seen,
                &mut found,
            );
        }
        if let Some(ref pictures) = pictures_opt {
            collect_images_in_dir(
                &pictures.join("Screenshots"),
                Some(&game.title),
                &mut seen,
                &mut found,
            );
        }
    }

    // Sort newest first and cap to 24
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found.into_iter().take(24).map(|(_, p)| p).collect()
}

fn collect_images_in_dir(
    dir: &Path,
    title_filter: Option<&str>,
    seen: &mut HashSet<String>,
    out: &mut Vec<(u64, PathBuf)>,
) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            continue;
        }
        if let Some(title) = title_filter {
            let fname = entry.file_name().to_string_lossy().to_string();
            let norm_title = normalize_capture_key(title);
            let norm = normalize_capture_key(&fname);
            if norm_title.len() < 5 {
                let title_tokens: Vec<String> = title
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .filter(|t| !t.is_empty())
                    .map(|t| t.to_ascii_lowercase())
                    .collect();
                let fname_tokens: Vec<String> = fname
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .filter(|t| !t.is_empty())
                    .map(|t| t.to_ascii_lowercase())
                    .collect();
                let matched_seq = !title_tokens.is_empty()
                    && fname_tokens
                        .windows(title_tokens.len())
                        .any(|w| w == title_tokens.as_slice());
                if !matched_seq {
                    continue;
                }
            } else if !norm.contains(&norm_title) {
                continue;
            }
        }
        let key = p.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push((mtime, p));
    }
}

fn normalize_capture_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Auto-detect secondary launch variants for a game (e.g. DX11/DX12/Vulkan/Direct Exe,
/// Mod Organizer, or ViceLauncher installed port runners).
pub fn detect_auto_variants(game: &GameEntry) -> Vec<LaunchVariant> {
    let mut variants = Vec::new();
    let mut seen_paths = HashSet::new();
    if let Some(ref primary) = game.exe_path {
        seen_paths.insert(primary.to_lowercase());
    }
    for v in &game.launch_variants {
        seen_paths.insert(v.exe_path.to_lowercase());
    }

    // 1. ViceLauncher installed port runners (<Drive>:\ViceLauncher\ports\<port>\app\*.exe)
    if game.platform_tag.as_deref() == Some("ViceLauncher") {
        let drive_root = if !game.drive.is_empty() {
            format!("{}\\", game.drive)
        } else {
            "C:\\".to_string()
        };
        let ports_dir = PathBuf::from(&drive_root)
            .join("ViceLauncher")
            .join("ports");
        if let Ok(rd) = fs::read_dir(&ports_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let port_name = entry.file_name().to_string_lossy().to_string();
                let app_dir = p.join("app");
                if let Ok(ard) = fs::read_dir(&app_dir) {
                    for ae in ard.flatten() {
                        let ap = ae.path();
                        if ap.is_file()
                            && ap
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                        {
                            let s = ap.to_string_lossy().to_string();
                            if seen_paths.insert(s.to_lowercase()) {
                                variants.push(LaunchVariant {
                                    name: format!("Port: {port_name}"),
                                    exe_path: s,
                                    args: String::new(),
                                    cwd: app_dir.to_string_lossy().to_string(),
                                });
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Secondary executables in install directory (up to depth 2, skipping noise/crash handlers)
    if let Some(ref dir_str) = game.install_dir {
        let dir = Path::new(dir_str);
        if dir.is_dir() {
            for entry in walkdir::WalkDir::new(dir)
                .max_depth(2)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                if !p
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                {
                    continue;
                }
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                let low = stem.to_ascii_lowercase();
                if is_noise_exe(&low) || low.contains("redist") || low.contains("setup") {
                    continue;
                }
                let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                if sz < 200 * 1024 {
                    continue;
                }
                let s = p.to_string_lossy().to_string();
                if !seen_paths.insert(s.to_lowercase()) {
                    continue;
                }
                let label = if low.contains("dx12") {
                    "DX12 Exe".to_string()
                } else if low.contains("dx11") {
                    "DX11 Exe".to_string()
                } else if low.contains("vulkan") || low.contains("_vk") {
                    "Vulkan Exe".to_string()
                } else if low.contains("shipping") {
                    "Direct Shipping".to_string()
                } else if low.contains("mod") {
                    format!("Mod: {stem}")
                } else {
                    stem.to_string()
                };
                variants.push(LaunchVariant {
                    name: label,
                    exe_path: s,
                    args: String::new(),
                    cwd: p
                        .parent()
                        .map(|d| d.to_string_lossy().to_string())
                        .unwrap_or_else(|| dir_str.clone()),
                });
                if variants.len() >= 5 {
                    break;
                }
            }
        }
    }

    variants
}
