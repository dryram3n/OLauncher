use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::storage::{fnv1a_hex, now_epoch};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub(crate) enum VdfValue {
    Str(String),
    Obj(BTreeMap<String, VdfValue>),
}

impl VdfValue {
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            VdfValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub(crate) fn as_obj(&self) -> Option<&BTreeMap<String, VdfValue>> {
        match self {
            VdfValue::Obj(m) => Some(m),
            _ => None,
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&VdfValue> {
        let map = self.as_obj()?;
        map.get(&key.to_lowercase()).or_else(|| {
            map.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v)
        })
    }
}

const MAX_VDF_DEPTH: usize = 32;

pub(crate) fn parse_vdf(input: &str) -> VdfValue {
    let mut chars = input.chars().peekable();
    let map = parse_vdf_object(&mut chars, 0);
    VdfValue::Obj(map)
}

fn skip_ws_and_comments(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    loop {
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() || c == '\u{feff}' {
                chars.next();
            } else {
                break;
            }
        }
        if chars.peek() == Some(&'/') {
            let mut look = chars.clone();
            look.next();
            if look.peek() == Some(&'/') {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
        }
        break;
    }
}

fn parse_vdf_token(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<String> {
    skip_ws_and_comments(chars);
    let &first = chars.peek()?;
    if first == '{' || first == '}' {
        return None;
    }
    let mut out = String::new();
    if first == '"' {
        chars.next();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(esc) = chars.next() {
                    match esc {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        '\\' => out.push('\\'),
                        '"' => out.push('"'),
                        other => out.push(other),
                    }
                }
            } else if c == '"' {
                break;
            } else {
                out.push(c);
            }
        }
    } else {
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                break;
            }
            out.push(c);
            chars.next();
        }
    }
    Some(out)
}

fn parse_vdf_object(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    depth: usize,
) -> BTreeMap<String, VdfValue> {
    let mut map = BTreeMap::new();
    if depth >= MAX_VDF_DEPTH {
        return map;
    }
    loop {
        skip_ws_and_comments(chars);
        match chars.peek() {
            None => break,
            Some(&'}') => {
                chars.next();
                break;
            }
            Some(&'{') => {
                chars.next();
                let nested = parse_vdf_object(chars, depth + 1);
                map.insert("_".to_string(), VdfValue::Obj(nested));
            }
            _ => {
                let Some(key) = parse_vdf_token(chars) else {
                    break;
                };
                skip_ws_and_comments(chars);
                if chars.peek() == Some(&'{') {
                    chars.next();
                    let obj = parse_vdf_object(chars, depth + 1);
                    map.insert(key.to_lowercase(), VdfValue::Obj(obj));
                } else if let Some(val) = parse_vdf_token(chars) {
                    map.insert(key.to_lowercase(), VdfValue::Str(val));
                }
            }
        }
    }
    map
}

fn find_steam_roots(drives: &[DriveInfo]) -> Vec<PathBuf> {
    let mut roots = HashSet::new();

    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam")
            && let Ok(p) = key.get_value::<String, _>("SteamPath")
        {
            let pb = PathBuf::from(p.replace('/', "\\"));
            if pb.exists() {
                roots.insert(pb);
            }
        }
        for sub in [r"SOFTWARE\WOW6432Node\Valve\Steam", r"SOFTWARE\Valve\Steam"] {
            if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(sub)
                && let Ok(p) = key.get_value::<String, _>("InstallPath")
            {
                let pb = PathBuf::from(p);
                if pb.exists() {
                    roots.insert(pb);
                }
            }
        }
    }

    for drive in drives {
        for rel in [
            "Program Files (x86)\\Steam",
            "Program Files\\Steam",
            "Steam",
            "Games\\Steam",
        ] {
            let p = PathBuf::from(&drive.root).join(rel);
            if p.join("steamapps").exists() {
                roots.insert(p);
            }
        }
    }

    roots.into_iter().collect()
}

fn find_steam_libraries(
    steam_roots: &[PathBuf],
    drives: &[DriveInfo],
) -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut seen = HashSet::new();
    let mut libs = Vec::new();

    for root in steam_roots {
        let sa = root.join("steamapps");
        if sa.exists() && seen.insert(sa.to_string_lossy().to_lowercase()) {
            libs.push((sa, Some(root.clone())));
        }

        let vdf_path = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(raw) = fs::read_to_string(&vdf_path) {
            let parsed = parse_vdf(&raw);
            let table = parsed
                .get("libraryfolders")
                .or_else(|| parsed.get("LibraryFolders"))
                .and_then(|v| v.as_obj())
                .or_else(|| parsed.as_obj());
            if let Some(entries) = table {
                for (k, v) in entries {
                    if !k.chars().all(|c| c.is_ascii_digit()) {
                        continue;
                    }
                    let path_str = v
                        .get("path")
                        .and_then(|p| p.as_str())
                        .or_else(|| v.as_str());
                    if let Some(p) = path_str {
                        let lib_sa = PathBuf::from(p).join("steamapps");
                        if lib_sa.exists() && seen.insert(lib_sa.to_string_lossy().to_lowercase()) {
                            libs.push((lib_sa, Some(root.clone())));
                        }
                    }
                }
            }
        }
    }

    // Fallback: detect unlinked SteamLibrary folders on every drive
    let primary_root = steam_roots.first().cloned();
    for drive in drives {
        for rel in [
            "SteamLibrary\\steamapps",
            "Games\\SteamLibrary\\steamapps",
            "Steam\\steamapps",
            "PC Games\\SteamLibrary\\steamapps",
        ] {
            let lib_sa = PathBuf::from(&drive.root).join(rel);
            if lib_sa.exists() && seen.insert(lib_sa.to_string_lossy().to_lowercase()) {
                libs.push((lib_sa, primary_root.clone()));
            }
        }
    }

    libs
}

fn should_skip_appid(appid: &str, name: &str) -> bool {
    const SKIP_IDS: &[&str] = &[
        "228980",  // Steamworks Common Redistributables
        "1070560", // Steam Linux Runtime
        "1391110", "1628350", "1493710", // Proton Experimental
        "2180100", "250820", // SteamVR
    ];
    if SKIP_IDS.contains(&appid) {
        return true;
    }
    let lower = name.to_lowercase();
    lower.contains("steamworks common redistributables")
        || lower.starts_with("proton ")
        || lower.starts_with("steam linux runtime")
        || lower.contains("dedicated server")
        || lower.ends_with(" sdk")
        || lower.contains("soundtrack")
}

fn find_steam_art(
    steam_root: Option<&Path>,
    appid: &str,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let Some(root) = steam_root else {
        return (None, None, None, None);
    };
    let cache = root.join("appcache").join("librarycache");
    if !cache.exists() {
        return (None, None, None, None);
    }

    let mut cover = None;
    let mut hero = None;
    let mut logo = None;
    let mut icon = None;

    let try_pick = |path: &Path, slot: &mut Option<String>| {
        if slot.is_none() && path.exists() {
            *slot = Some(path.to_string_lossy().to_string());
        }
    };

    // Classic flat filenames
    for ext in ["jpg", "png"] {
        try_pick(
            &cache.join(format!("{appid}_library_600x900.{ext}")),
            &mut cover,
        );
        try_pick(
            &cache.join(format!("{appid}_library_hero.{ext}")),
            &mut hero,
        );
        try_pick(&cache.join(format!("{appid}_logo.{ext}")), &mut logo);
        try_pick(&cache.join(format!("{appid}_header.{ext}")), &mut cover);
        try_pick(&cache.join(format!("{appid}_icon.{ext}")), &mut icon);
    }

    // Modern nested folder layout (appcache/librarycache/<appid>/<hash>/library_600x900.jpg)
    let app_dir = cache.join(appid);
    if app_dir.is_dir() {
        let mut stack = vec![(app_dir, 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            if depth > 2 {
                continue;
            }
            let Ok(rd) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push((p, depth + 1));
                    continue;
                }
                let fname = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if fname == "library_600x900.jpg"
                    || fname == "library_600x900.png"
                    || fname == "library_capsule.jpg"
                    || fname == "library_capsule.png"
                {
                    if cover.as_ref().is_none_or(|c| {
                        let cl = c.to_lowercase();
                        cl.contains("header.")
                    }) {
                        cover = Some(p.to_string_lossy().to_string());
                    }
                } else if (fname.starts_with("library_hero") && !fname.contains("blur"))
                    && hero.is_none()
                {
                    hero = Some(p.to_string_lossy().to_string());
                } else if (fname == "logo.png" || fname.starts_with("logo.")) && logo.is_none() {
                    logo = Some(p.to_string_lossy().to_string());
                } else if (fname == "header.jpg" || fname == "header.png") && cover.is_none() {
                    cover = Some(p.to_string_lossy().to_string());
                } else if fname.contains("icon")
                    && matches!(
                        p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "ico" | "webp"
                    )
                    && icon.is_none()
                {
                    icon = Some(p.to_string_lossy().to_string());
                }
            }
        }
    }

    (cover, hero, logo, icon)
}

fn find_primary_exe_in_dir(dir: &Path, title: &str) -> Option<String> {
    if !dir.is_dir() {
        return None;
    }
    let mut best: Option<(i32, u64, PathBuf)> = None;
    let title_norm: String = title
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase();

    for entry in walkdir::WalkDir::new(dir)
        .max_depth(3)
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
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        if is_noise_exe(&stem) {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let stem_norm: String = stem.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let mut score = 0i32;
        if stem.ends_with("-win64-shipping") {
            score += 45;
        }
        if !title_norm.is_empty()
            && !stem_norm.is_empty()
            && (stem_norm.contains(&title_norm) || title_norm.contains(&stem_norm))
        {
            score += 35;
        }
        if entry.depth() == 1 {
            score += 20;
        }
        if stem.contains("launcher") {
            score -= 10;
        }
        let candidate = (score, size, p.to_path_buf());
        if best
            .as_ref()
            .is_none_or(|b| (candidate.0, candidate.1) > (b.0, b.1))
        {
            best = Some(candidate);
        }
    }
    best.map(|(_, _, p)| p.to_string_lossy().to_string())
}

pub fn is_noise_exe(stem_lower: &str) -> bool {
    const NOISE: &[&str] = &[
        "unins",
        "uninstall",
        "setup",
        "install",
        "vcredist",
        "vc_redist",
        "dxsetup",
        "directx",
        "dotnet",
        "ue4prereq",
        "ueprereq",
        "crashhandler",
        "crashreporter",
        "unitycrashhandler",
        "crashpad",
        "bugsplat",
        "sendrpt",
        "easyanticheat",
        "battleye",
        "beclient",
        "beservice",
        "updater",
        "patcher",
        "activation",
        "7z",
        "winrar",
        "register",
        "cleanup",
        "touchup",
        "redist",
        "quicksfv",
        "md5",
        "configurator",
        "benchmark",
        "editor",
        "dedicatedserver",
    ];
    NOISE.iter().any(|n| stem_lower.contains(n))
}

pub fn scan_steam(
    drives: &[DriveInfo],
    excluded_drives: &[String],
) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let steam_roots = find_steam_roots(drives);
    let libraries = find_steam_libraries(&steam_roots, drives);
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen_appids = HashSet::new();
    let now = now_epoch();

    for (steamapps, steam_root) in libraries {
        let lib_drive = drive_letter_of(&steamapps);
        if crate::scanner::drives::is_excluded_drive(&lib_drive, excluded_drives) {
            continue;
        }
        owned_dirs.push(steamapps.clone());
        let common_dir = steamapps.join("common");
        if common_dir.exists() {
            owned_dirs.push(common_dir.clone());
        }
        let Ok(rd) = fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&p) else {
                continue;
            };
            let parsed = parse_vdf(&raw);
            let Some(state) = parsed.get("appstate").or_else(|| parsed.get("AppState")) else {
                continue;
            };
            let Some(appid) = state.get("appid").and_then(|v| v.as_str()) else {
                continue;
            };
            if appid.is_empty()
                || !appid.chars().all(|c| c.is_ascii_digit())
                || seen_appids.contains(appid)
            {
                continue;
            }
            let Some(name) = state.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            if should_skip_appid(appid, name) {
                continue;
            }
            // Check StateFlags bit 4 (Fully Installed) when present so queued/uninstalled games are skipped
            if let Some(flags_str) = state.get("stateflags").and_then(|v| v.as_str())
                && let Ok(flags) = flags_str.parse::<u32>()
                && (flags & 4) == 0
            {
                continue;
            }
            let installdir = state
                .get("installdir")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if installdir.is_empty()
                || installdir.contains("..")
                || std::path::Path::new(installdir).is_absolute()
                || installdir.contains(':')
            {
                continue;
            }
            let full_dir = common_dir.join(installdir);
            if !full_dir.is_dir() {
                continue;
            }
            seen_appids.insert(appid.to_string());
            let size_bytes = state
                .get("sizeondisk")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let last_played = state
                .get("lastplayed")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);

            let (cover_path, hero_path, logo_path, icon_path) =
                find_steam_art(steam_root.as_deref(), appid);
            let exe_path = if full_dir.exists() {
                find_primary_exe_in_dir(&full_dir, name)
            } else {
                None
            };
            let drive = drive_letter_of(&full_dir);

            games.push(GameEntry {
                id: format!("steam_{appid}_{}", fnv1a_hex(appid)),
                title: name.to_string(),
                sort_title: GameEntry::normalized_sort_title(name),
                source: GameSource::Steam,
                source_id: Some(appid.to_string()),
                install_dir: Some(full_dir.to_string_lossy().to_string()),
                exe_path,
                drive,
                size_bytes,
                launch: LaunchAction::Uri {
                    uri: format!("steam://rungameid/{appid}"),
                },
                cover_path,
                hero_path,
                icon_path,
                logo_path,
                last_played_epoch: last_played,
                added_epoch: now,
                confidence: 100,
                detection_reason: format!("Steam manifest ({appid})"),
                ..Default::default()
            });
        }
    }

    (games, owned_dirs)
}
