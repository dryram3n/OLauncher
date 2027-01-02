use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction, ScannerConfig};
use crate::scanner::drives::drive_letter_of;
use crate::scanner::steam::is_noise_exe;
use crate::storage::{fnv1a_hex, now_epoch};
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const SKIP_DIR_NAMES: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "windows",
    "winnt",
    "perflogs",
    "recovery",
    "msocache",
    "intel",
    "amd",
    "nvidia",
    "nvidia corporation",
    "programdata",
    "appdata",
    "node_modules",
    ".git",
    ".hg",
    ".svn",
    ".cargo",
    ".rustup",
    ".gradle",
    ".m2",
    ".venv",
    "venv",
    "__pycache__",
    "target",
    "build",
    "dist",
    "cache",
    "temp",
    "tmp",
    "logs",
    "crashdumps",
    "backups",
    "backup",
    "downloads_temp",
    "drivers",
    "sdk",
    "toolchain",
    "compilers",
    "ide",
    "android",
    "flutter",
    "python",
    "nodejs",
    "docker",
    "wsl",
    "virtualbox",
    "vmware",
    "steamapps",
    "epic games",
    "ubisoft game launcher",
    "gog galaxy",
    "battle.net",
    "riot client",
    "ea desktop",
    "origin",
    "xboxgames",
    "windowsapps",
    "modifiablewindowsapps",
    "wpsystem",
    "common files",
    "internet explorer",
    "windows defender",
    "windows mail",
    "windows media player",
    "windows nt",
    "windows powershell",
    "microsoft",
    "microsoft office",
    "microsoft visual studio",
    "microsoft sdk",
    "google",
    "mozilla firefox",
    "bravesoftware",
    "discord",
    "slack",
    "spotify",
    "obs-studio",
    "blender foundation",
    "adobe",
    "autodesk",
    "jetbrains",
    "cursor",
    "vscode",
    "git",
    "ffmpeg",
    "vlc",
    "7-zip",
    "winrar",
    "logitech",
    "razer",
    "corsair",
    "steelseries",
    "nzxt",
    "asus",
    "msi",
    "gigabyte",
    "realtek",
    "python310",
    "python311",
    "python312",
    "python313",
    "projects",
    "models",
    "apps",
    "qwen",
    "claude",
    "railway",
    "vortex",
    "vortex mods",
    "pirated media",
    "temp nvidia",
    "wudownloadcache",
    "blue sherpa",
    "godot",
    "users",
    "program files",
    "program files (x86)",
    "vicelauncher",
];

const COMMON_GAME_ROOTS: &[&str] = &[
    "Epic",
    "Games",
    "PC Games",
    "My Games",
    "Portable Games",
    "Indie",
    "Indie Games",
    "Installed Games",
    "Gaming",
    "Play",
    "Repacks",
    "Game Library",
    "Games Library",
    "Free Games",
    "Standalone",
    "Standalone Games",
    "Ports",
    "Game Ports",
    "Mods",
    "Visual Novels",
];

const NON_GAME_EXE_WORDS: &[&str] = &[
    "chrome",
    "firefox",
    "msedge",
    "opera",
    "brave",
    "code",
    "cursor",
    "devenv",
    "node",
    "python",
    "java",
    "javaw",
    "dotnet",
    "ffmpeg",
    "ffprobe",
    "blender",
    "unity",
    "unityhub",
    "unrealeditor",
    "godot",
    "obs64",
    "obs32",
    "discord",
    "slack",
    "teams",
    "spotify",
    "vlc",
    "mpv",
    "notepad",
    "git",
    "cargo",
    "rustc",
    "cmake",
    "ninja",
    "powershell",
    "pwsh",
    "cmd",
    "explorer",
    "steam",
    "steamwebhelper",
    "epicgameslauncher",
    "upc",
    "ubisoftconnect",
    "eadesktop",
    "origin",
    "battle.net",
    "riotclientservices",
    "galaxyclient",
    "playnite",
    "heroic",
    "qbittorrent",
    "utorrent",
    "winscp",
    "putty",
    "filezilla",
    "wireshark",
    "postman",
    "docker",
    "ollama",
    "handbrake",
    "audacity",
    "gimp",
    "inkscape",
    "krita",
    "aseprite",
    "sharex",
    "everything",
    "olauncher",
    "installer",
    "uninstaller",
    "helper",
    "daemon",
    "service",
    "broker",
    "webview",
    "cefsharp",
    "crashreport",
    "senddump",
    "dxwebsetup",
    "vc_redist",
    "vcredist",
    "sysinternals",
    "rufus",
    "balenaetcher",
    "cpuz",
    "gpuz",
    "hwinfo",
    "afterburner",
    "rtss",
];

pub(crate) fn is_under_any(path: &Path, owned: &[PathBuf]) -> bool {
    let p_lower = path.to_string_lossy().to_lowercase();
    let p_trim = p_lower.trim_end_matches('\\');
    owned.iter().any(|o| {
        let o_lower = o.to_string_lossy().to_lowercase();
        let o_trim = o_lower.trim_end_matches('\\');
        !o_trim.is_empty() && (p_trim == o_trim || p_trim.starts_with(&format!("{o_trim}\\")))
    })
}

pub(crate) fn should_skip_dir(path: &Path, excluded: &[String]) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();
    if name.starts_with('.') || name.starts_with('$') {
        return true;
    }
    if SKIP_DIR_NAMES.iter().any(|s| name == *s) {
        return true;
    }
    let excluded_paths: Vec<PathBuf> = excluded
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    is_under_any(path, &excluded_paths)
}

#[derive(Debug)]
pub(crate) struct DirScore {
    pub(crate) score: u8,
    pub(crate) exe: PathBuf,
    pub(crate) reason: String,
}

pub(crate) fn analyze_candidate_dir(dir: &Path, in_known_game_root: bool) -> Option<DirScore> {
    let Ok(rd) = fs::read_dir(dir) else {
        return None;
    };

    let mut score: i32 = if in_known_game_root { 26 } else { 0 };
    let mut reasons = Vec::new();
    let mut exes: Vec<(PathBuf, u64, i32)> = Vec::new();
    let mut has_unity_data = false;
    let mut has_unity_player = false;
    let mut has_godot_pck = false;
    let mut has_unreal = false;
    let mut has_rpgmaker = false;
    let mut has_renpy = false;
    let mut has_gamemaker = false;
    let mut has_steam_api = false;
    let mut has_eos = false;
    let mut has_game_dll = false;
    let mut has_asset_pack = false;
    let mut subdir_count = 0usize;
    let mut top_level_exe_names = HashSet::new();

    for entry in rd.flatten() {
        let p = entry.path();
        let fname = entry.file_name().to_string_lossy().to_lowercase();
        let Ok(ft) = entry.file_type() else {
            continue;
        };

        if ft.is_dir() {
            subdir_count += 1;
            if fname.ends_with("_data") {
                if p.join("globalgamemanagers").exists()
                    || p.join("data.unity3d").exists()
                    || p.join("level0").exists()
                    || p.join("Managed").is_dir()
                {
                    has_unity_data = true;
                }
            } else if fname == "engine" && p.join("Binaries").is_dir() {
                has_unreal = true;
            } else if fname == "renpy" {
                has_renpy = true;
            } else if fname == "binaries" {
                // Unreal Win64 shipping binaries
                if let Some(ship) = find_shipping_exe(&p.join("Win64")) {
                    let sz = fs::metadata(&ship).map(|m| m.len()).unwrap_or(0);
                    exes.push((ship, sz, 60));
                    has_unreal = true;
                }
            } else if fname == "www" && p.join("js").join("rpg_core.js").exists() {
                has_rpgmaker = true;
            } else if fname == "game" && p.is_dir() {
                if let Ok(gr) = fs::read_dir(&p)
                    && gr.flatten().any(|f| {
                        f.file_name()
                            .to_string_lossy()
                            .to_lowercase()
                            .ends_with(".rpa")
                    })
                {
                    has_renpy = true;
                }
            } else if (fname == "js" && p.join("rmmz_core.js").exists())
                || (fname == "data"
                    && (p.join("Actors.rvdata2").exists()
                        || p.join("Actors.rvdata").exists()
                        || p.join("Actors.rxdata").exists()))
            {
                has_rpgmaker = true;
            } else if fname == "content" && p.join("Paks").is_dir() {
                has_unreal = true;
            }
            continue;
        }

        if !ft.is_file() {
            continue;
        }

        if fname.ends_with(".exe") {
            let stem = fname.trim_end_matches(".exe");
            if is_noise_exe(stem)
                || NON_GAME_EXE_WORDS.iter().any(|w| {
                    stem == *w
                        || stem.starts_with(&format!("{w}-"))
                        || stem.starts_with(&format!("{w}_"))
                })
            {
                continue;
            }
            let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
            // Ignore tiny stub executables unless paired with engine markers later
            let mut exe_bonus = 20;
            if stem.ends_with("-win64-shipping") {
                exe_bonus += 45;
                has_unreal = true;
            }
            top_level_exe_names.insert(stem.to_string());
            exes.push((p, sz, exe_bonus));
        } else if fname == "unityplayer.dll" {
            has_unity_player = true;
        } else if fname.ends_with(".pck") && is_godot_pck_file(&p) {
            has_godot_pck = true;
        } else if fname == "data.win" {
            has_gamemaker = true;
        } else if fname == "steam_api64.dll" || fname == "steam_api.dll" || fname == "steam_emu.ini"
        {
            has_steam_api = true;
        } else if fname.starts_with("eossdk") && fname.ends_with(".dll") {
            has_eos = true;
        } else if fname.starts_with("galaxy64")
            || fname.starts_with("bink2")
            || fname.starts_with("fmod")
            || fname.starts_with("wwise")
            || fname.starts_with("oo2core_")
            || fname.starts_with("physx")
            || fname.starts_with("nvngx_dlss")
            || fname.starts_with("amd_fidelityfx")
            || fname.starts_with("amd_ags_")
            || fname == "sl.interposer.dll"
            || fname == "libxess.dll"
            || fname == "xess.dll"
            || fname == "dstorage.dll"
            || fname == "dstoragecore.dll"
            || fname == "openal32.dll"
            || fname == "xinput1_3.dll"
            || fname == "xinput1_4.dll"
            || fname == "sdl2.dll"
            || fname == "love.dll"
            || fname == "gameassembly.dll"
            || fname == "microsoftgame.config"
        {
            has_game_dll = true;
        } else if matches!(
            Path::new(&fname).extension().and_then(|e| e.to_str()),
            Some(
                "pak"
                    | "wad"
                    | "bsa"
                    | "ba2"
                    | "vpk"
                    | "cpk"
                    | "forge"
                    | "rpf"
                    | "big"
                    | "mpq"
                    | "cas"
                    | "bank"
                    | "fsb"
            )
        ) {
            has_asset_pack = true;
        } else if fname.ends_with(".uproject") {
            // Skip dev Unreal source project folders
            return None;
        } else if fname == "cargo.toml" || fname == "package.json" || fname == "pyproject.toml" {
            // Skip source repositories
            return None;
        }
    }

    // Check 1 level deeper for Unreal <ProjectName>/Binaries/Win64/*-Win64-Shipping.exe
    // and common nested binary folders (Bin/Win64, Bin64, x64, Win64, Game)
    if subdir_count <= 16
        && let Ok(rd2) = fs::read_dir(dir)
    {
        for entry in rd2.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            // Always search <ProjectName>/Binaries/Win64/*-Win64-Shipping.exe even if Engine/Binaries
            // already set has_unreal above (standard UE4/UE5 packaged layout).
            let ship_dir = p.join("Binaries").join("Win64");
            if let Some(ship) = find_shipping_exe(&ship_dir) {
                let sz = fs::metadata(&ship).map(|m| m.len()).unwrap_or(0);
                exes.push((ship, sz, 65));
                has_unreal = true;
            }
            if p.join("Content").join("Paks").is_dir() {
                has_unreal = true;
            }
            let sub_low = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if matches!(sub_low.as_str(), "bin" | "bin64" | "x64" | "win64" | "game") {
                let nested_bins = [p.join("Win64"), p.join("x64"), p.clone()];
                for nb in nested_bins {
                    if !nb.is_dir() {
                        continue;
                    }
                    if let Ok(nrd) = fs::read_dir(&nb) {
                        for ne in nrd.flatten() {
                            let np = ne.path();
                            if !np.is_file() {
                                continue;
                            }
                            let nname = ne.file_name().to_string_lossy().to_ascii_lowercase();
                            if nname.ends_with(".exe") {
                                let stem = nname.trim_end_matches(".exe");
                                if !is_noise_exe(stem)
                                    && !NON_GAME_EXE_WORDS.iter().any(|w| {
                                        stem == *w
                                            || stem.starts_with(&format!("{w}-"))
                                            || stem.starts_with(&format!("{w}_"))
                                    })
                                {
                                    let sz = ne.metadata().map(|m| m.len()).unwrap_or(0);
                                    if sz >= 256 * 1024 {
                                        exes.push((np, sz, 26));
                                    }
                                }
                            } else if nname == "steam_api64.dll" || nname == "steam_api.dll" {
                                has_steam_api = true;
                            } else if nname == "unityplayer.dll" {
                                has_unity_player = true;
                            } else if nname.starts_with("bink2")
                                || nname.starts_with("fmod")
                                || nname.starts_with("oo2core_")
                                || nname == "dstorage.dll"
                                || nname == "sdl2.dll"
                            {
                                has_game_dll = true;
                            }
                        }
                    }
                }
            }
        }
    }

    if exes.is_empty() {
        return None;
    }

    if has_unity_data || (has_unity_player && subdir_count > 0) {
        score += 62;
        reasons.push("Unity");
    }
    if has_unreal {
        score += 65;
        reasons.push("Unreal");
    }
    if has_godot_pck {
        score += 58;
        reasons.push("Godot");
    }
    if has_rpgmaker {
        score += 58;
        reasons.push("RPG Maker");
    }
    if has_renpy {
        score += 58;
        reasons.push("Ren'Py");
    }
    if has_gamemaker {
        score += 54;
        reasons.push("GameMaker");
    }
    if has_steam_api {
        score += 36;
        reasons.push("steam_api");
    }
    if has_eos {
        score += 32;
        reasons.push("EOS SDK");
    }
    if has_game_dll {
        score += 22;
        reasons.push("Game runtime DLL");
    }
    if has_asset_pack {
        score += 24;
        reasons.push("Asset packs");
    }

    // Penalize temporary/incomplete staging folders with zero real game executables
    if subdir_count > 0 && exes.is_empty() {
        return None;
    }

    // Require at least one real engine/game signal unless directly inside a known game root
    let has_engine_signal = has_unity_data
        || has_unity_player
        || has_unreal
        || has_godot_pck
        || has_rpgmaker
        || has_renpy
        || has_gamemaker
        || has_steam_api
        || has_eos
        || has_game_dll
        || has_asset_pack;

    if !has_engine_signal && !in_known_game_root {
        return None;
    }

    // Pick best executable
    let dir_name_norm: String = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase();

    exes.sort_by(|a, b| {
        let bonus_a = exe_name_score(&a.0, &dir_name_norm, a.2);
        let bonus_b = exe_name_score(&b.0, &dir_name_norm, b.2);
        (bonus_b, b.1).cmp(&(bonus_a, a.1))
    });

    let (best_exe, best_sz, _) = exes.remove(0);

    // Filter out tiny standalone tools with no engine signal
    if !has_engine_signal && best_sz < 512 * 1024 {
        return None;
    }
    if best_sz > 8 * 1024 * 1024 && has_engine_signal {
        score += 10;
    }

    // If a known game root holds a folder with a real exe, boost modestly (require explicit opt-in below 55)
    if in_known_game_root && !has_engine_signal && best_sz >= 2 * 1024 * 1024 {
        score += 24;
        reasons.push("Game root + exe");
    }

    let final_score = score.clamp(0, 100) as u8;
    let reason = if reasons.is_empty() {
        "Heuristic game folder".to_string()
    } else {
        reasons.join(", ")
    };

    Some(DirScore {
        score: final_score,
        exe: best_exe,
        reason,
    })
}

fn exe_name_score(path: &Path, dir_name_norm: &str, base: i32) -> i32 {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    let stem_norm: String = stem.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let mut s = base;
    if !dir_name_norm.is_empty()
        && !stem_norm.is_empty()
        && (dir_name_norm.contains(&stem_norm) || stem_norm.contains(dir_name_norm))
    {
        s += 32;
    }
    if stem == "game" || stem == "start" || stem == "play" {
        s += 8;
    }
    if stem.contains("launcher") {
        s -= 14;
    }
    if stem.contains("unity") || stem.contains("crash") {
        s -= 40;
    }
    s
}

fn find_shipping_exe(win64_dir: &Path) -> Option<PathBuf> {
    let rd = fs::read_dir(win64_dir).ok()?;
    rd.flatten().map(|e| e.path()).find(|p| {
        p.is_file()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_lowercase().ends_with("-win64-shipping.exe"))
    })
}

fn is_godot_pck_file(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && &magic == b"GDPC"
}

pub fn clean_folder_title(raw: &str) -> String {
    let mut s = raw.replace(['_', '.'], " ");
    // Trim common release/version suffixes using ASCII-safe byte scanning
    // (avoids panicking when Unicode lowercasing changes UTF-8 byte lengths)
    for marker in [
        " repack",
        " fitgirl",
        " dodi",
        " codex",
        " plaza",
        " razor1911",
        " elamigos",
        " gog",
        " portable",
        " build ",
        " v0 ",
        " v1 ",
        " v2 ",
        " v3 ",
        " v4 ",
        " v5 ",
        " x64",
        " win64",
        " goty",
    ] {
        let lower_ascii: String = s.chars().map(|c| c.to_ascii_lowercase()).collect();
        if let Some(idx) = lower_ascii.find(marker)
            && idx >= 3
            && s.is_char_boundary(idx)
        {
            s.truncate(idx);
        }
    }
    // Strip trailing bracketed tags like [v1.2] or (2024)
    let mut out = String::with_capacity(s.len());
    let mut p_depth = 0usize;
    let mut b_depth = 0usize;
    for ch in s.chars() {
        match ch {
            '(' => p_depth += 1,
            ')' => p_depth = p_depth.saturating_sub(1),
            '[' => b_depth += 1,
            ']' => b_depth = b_depth.saturating_sub(1),
            _ if p_depth == 0 && b_depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let clean = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        raw.trim().to_string()
    } else {
        clean
    }
}

fn quick_dir_size(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut visited = 0usize;
    const MAX_FILES: usize = 6000;
    for entry in walkdir::WalkDir::new(dir)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_file() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
            visited += 1;
            if visited >= MAX_FILES {
                break;
            }
        }
    }
    total
}

pub fn scan_standalone(
    drives: &[DriveInfo],
    owned_dirs: &[PathBuf],
    cfg: &ScannerConfig,
) -> Vec<GameEntry> {
    let mut candidate_roots: Vec<(PathBuf, bool, usize)> = Vec::new();
    let max_depth = cfg.max_standalone_depth.clamp(1, 5);

    // 1. Common game root folders across ALL drives (high priority)
    for drive in drives {
        let root = PathBuf::from(&drive.root);
        for rel in COMMON_GAME_ROOTS {
            let p = root.join(rel);
            if p.is_dir() && !is_under_any(&p, owned_dirs) {
                candidate_roots.push((p, true, max_depth.min(3)));
            }
        }
    }

    // 2. User-configured custom scan folders
    for custom in &cfg.custom_scan_dirs {
        let p = PathBuf::from(custom.trim());
        if p.is_dir() {
            candidate_roots.push((p, true, max_depth));
        }
    }

    // 3. Fast smart non-launcher scan across drives (even when deep_drive_scan is off,
    // check top-level folders of non-OS drives + user Games/Desktop/Downloads at bounded depth)
    let non_os_depth = if cfg.deep_drive_scan {
        max_depth.min(3)
    } else {
        2
    };
    for drive in drives {
        let is_os = drive.letter.eq_ignore_ascii_case("C:");
        let root = PathBuf::from(&drive.root);
        if is_os {
            if let Ok(home) = std::env::var("USERPROFILE") {
                for sub in ["Games", "Desktop", "Downloads"] {
                    let p = PathBuf::from(&home).join(sub);
                    if p.is_dir() {
                        candidate_roots.push((p, sub == "Games", 2));
                    }
                }
            }
        } else {
            // Non-OS drives (D:, E:, F:, etc.) get a fast bounded scan of top-level non-launcher folders
            candidate_roots.push((root, false, non_os_depth));
        }
    }

    // Collect candidate directories without walking inside already-matched game folders
    let mut dirs_to_score: Vec<(PathBuf, bool)> = Vec::new();
    let mut visited_dirs = HashSet::new();

    for (root, in_known_root, depth_limit) in candidate_roots {
        collect_candidate_dirs(
            &root,
            in_known_root,
            0,
            depth_limit,
            owned_dirs,
            &cfg.excluded_dirs,
            &mut visited_dirs,
            &mut dirs_to_score,
        );
    }

    // 4. Instant Windows Uninstall Registry InstallLocations (zero disk crawl; still scored by game heuristics)
    let active_drive_letters: HashSet<String> = drives
        .iter()
        .map(|d| d.letter.to_ascii_uppercase())
        .collect();
    for reg_dir in collect_uninstall_registry_dirs(&active_drive_letters) {
        let norm = reg_dir.to_string_lossy().to_lowercase();
        if !should_skip_dir(&reg_dir, &cfg.excluded_dirs)
            && !is_under_any(&reg_dir, owned_dirs)
            && visited_dirs.insert(norm)
        {
            dirs_to_score.push((reg_dir, false));
        }
    }

    let min_conf = cfg.min_confidence;
    let now = now_epoch();

    // Score candidate directories in parallel with rayon
    let mut scored: Vec<(PathBuf, DirScore)> = dirs_to_score
        .par_iter()
        .filter_map(|(dir, in_known_root)| {
            let ds = analyze_candidate_dir(dir, *in_known_root)?;
            if ds.score >= min_conf {
                Some((dir.clone(), ds))
            } else {
                None
            }
        })
        .collect();

    // 5. Instant Windows GameConfigStore + DirectX UserGpuPreferences discovery
    // Catches games in ANY arbitrary folder on any drive without full-disk crawling
    let reg_game_candidates =
        collect_windows_known_game_exes(&active_drive_letters, owned_dirs, &cfg.excluded_dirs);
    for (game_dir, exe_path, reason) in reg_game_candidates {
        scored.push((
            game_dir,
            DirScore {
                score: 88,
                exe: exe_path,
                reason,
            },
        ));
    }

    // Sort shortest path first so parent game folder beats nested subfolder (e.g. Game/Binaries)
    scored.sort_by_key(|a| a.0.components().count());

    let mut accepted_dirs: Vec<PathBuf> = owned_dirs.to_vec();
    let mut accepted_candidates: Vec<(PathBuf, DirScore)> = Vec::new();

    for (dir, ds) in scored {
        if is_under_any(&dir, &accepted_dirs) {
            continue;
        }
        let raw_name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Unknown Game");
        let title = clean_folder_title(raw_name);
        if title.len() < 2 {
            continue;
        }
        accepted_dirs.push(dir.clone());
        accepted_candidates.push((dir, ds));
    }

    // Parallelize directory size computation across accepted standalone games
    let games: Vec<GameEntry> = accepted_candidates
        .into_par_iter()
        .map(|(dir, ds)| {
            let raw_name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Unknown Game");
            let title = clean_folder_title(raw_name);
            let size_bytes = quick_dir_size(&dir);
            let dir_str = dir.to_string_lossy().to_string();
            let exe_str = ds.exe.to_string_lossy().to_string();

            GameEntry {
                id: format!("std_{}", fnv1a_hex(&dir_str.to_lowercase())),
                sort_title: GameEntry::normalized_sort_title(&title),
                title,
                source: GameSource::Standalone,
                install_dir: Some(dir_str.clone()),
                exe_path: Some(exe_str.clone()),
                drive: drive_letter_of(&dir),
                size_bytes,
                launch: LaunchAction::Executable {
                    path: exe_str,
                    args: Vec::new(),
                    cwd: Some(dir_str),
                },
                added_epoch: now,
                confidence: ds.score,
                detection_reason: ds.reason,
                ..Default::default()
            }
        })
        .collect();

    games
}

#[allow(clippy::too_many_arguments)]
fn collect_candidate_dirs(
    dir: &Path,
    in_known_root: bool,
    depth: usize,
    max_depth: usize,
    owned_dirs: &[PathBuf],
    excluded: &[String],
    visited: &mut HashSet<String>,
    out: &mut Vec<(PathBuf, bool)>,
) {
    if depth > max_depth {
        return;
    }
    let norm = dir.to_string_lossy().to_lowercase();
    if !visited.insert(norm) {
        return;
    }
    if depth > 0 && (should_skip_dir(dir, excluded) || is_under_any(dir, owned_dirs)) {
        return;
    }
    // Skip dev repositories cleanly (don't recurse into nested build/out folders)
    if depth > 0
        && (dir.join(".git").exists() || dir.join(".hg").exists() || dir.join(".svn").exists())
    {
        return;
    }
    if depth > 0 {
        out.push((dir.to_path_buf(), in_known_root));
    }
    if depth == max_depth {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let child = entry.path();
        if should_skip_dir(&child, excluded) || is_under_any(&child, owned_dirs) {
            continue;
        }
        let child_known = in_known_root && depth == 0;
        collect_candidate_dirs(
            &child,
            child_known || in_known_root,
            depth + 1,
            max_depth,
            owned_dirs,
            excluded,
            visited,
            out,
        );
    }
}

/// Walk up from standard nested game binary folders (`Bin\Win64`, `Binaries\Win64`, `Bin64`, `x64`, etc.)
/// to find the true game root directory.
pub(crate) fn resolve_game_root_from_exe(exe: &Path) -> Option<PathBuf> {
    let mut cur = exe.parent()?.to_path_buf();
    for _ in 0..4 {
        let name = cur
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_nested_bin = matches!(
            name.as_str(),
            "win64"
                | "win32"
                | "x64"
                | "x86"
                | "bin"
                | "bin64"
                | "bin32"
                | "binaries"
                | "shipping"
                | "release"
                | "client"
                | "base"
                | "engine"
                | "game"
                | "retail"
        );
        if is_nested_bin
            && let Some(parent) = cur.parent()
            && parent.parent().is_some()
        {
            cur = parent.to_path_buf();
            continue;
        }
        // Unreal Engine layout: <GameRoot>/<ProjectName>/Binaries/Win64/Exe
        // After stepping out of Binaries/Win64 we might be in <ProjectName>; if parent has Engine/ or another exe, step up once more.
        if let Some(parent) = cur.parent()
            && parent.parent().is_some()
            && parent.join("Engine").is_dir()
        {
            cur = parent.to_path_buf();
        }
        break;
    }
    // Never accept a bare drive root like "E:\" or a common container root like "D:\Games"
    let fname = cur
        .file_name()
        .and_then(|n| n.to_str())?
        .to_ascii_lowercase();
    if matches!(
        fname.as_str(),
        "games"
            | "pc games"
            | "steamlibrary"
            | "steamapps"
            | "common"
            | "program files"
            | "program files (x86)"
            | "desktop"
            | "downloads"
            | "documents"
            | "users"
    ) {
        return None;
    }
    if let Ok(home) = std::env::var("USERPROFILE")
        && cur
            .to_string_lossy()
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(home.trim_end_matches('\\'))
    {
        return None;
    }
    Some(cur)
}

fn is_non_game_system_path(path: &Path) -> bool {
    let low = path.to_string_lossy().to_ascii_lowercase();
    low.contains("\\windows\\")
        || low.contains("\\programdata\\")
        || low.contains("\\appdata\\local\\temp\\")
        || low.contains("\\appdata\\local\\programs\\")
        || low.contains("\\appdata\\local\\microsoft\\")
        || low.contains("\\appdata\\roaming\\")
        || low.contains("\\steamapps\\")
        || low.contains("\\epic games\\")
        || low.contains("\\gog galaxy\\")
        || low.contains("\\ubisoft game launcher\\")
        || low.contains("\\ea desktop\\")
        || low.contains("\\origin\\")
        || low.contains("\\battle.net\\")
        || low.contains("\\riot client\\")
        || low.contains("\\xboxgames\\")
        || low.contains("\\xbox games\\")
        || low.contains("\\windowsapps\\")
        || low.contains("\\vicelauncher\\")
}

#[cfg(windows)]
fn collect_uninstall_registry_dirs(active_drives: &HashSet<String>) -> Vec<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let mut dirs = Vec::new();
    let roots = [
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];
    for (hive, sub) in roots {
        let Ok(parent) = RegKey::predef(hive).open_subkey(sub) else {
            continue;
        };
        for key_name in parent.enum_keys().flatten() {
            let Ok(k) = parent.open_subkey(&key_name) else {
                continue;
            };
            let loc: String = k.get_value("InstallLocation").unwrap_or_default();
            let trimmed = loc.trim().trim_matches('"');
            if trimmed.is_empty() {
                continue;
            }
            let p = PathBuf::from(trimmed);
            if !p.is_dir() || is_non_game_system_path(&p) {
                continue;
            }
            let drive = drive_letter_of(&p).to_ascii_uppercase();
            if !active_drives.contains(&drive) {
                continue;
            }
            // Skip dev repos
            if p.join(".git").exists()
                || p.join("Cargo.toml").exists()
                || p.join("package.json").exists()
            {
                continue;
            }
            dirs.push(p);
        }
    }
    dirs
}

#[cfg(not(windows))]
fn collect_uninstall_registry_dirs(_active_drives: &HashSet<String>) -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(windows)]
fn collect_windows_known_game_exes(
    active_drives: &HashSet<String>,
    owned_dirs: &[PathBuf],
    excluded_dirs: &[String],
) -> Vec<(PathBuf, PathBuf, String)> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let mut results = Vec::new();
    let mut seen_dirs = HashSet::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    // 1. Windows GameConfigStore (Game Bar / Game Mode records every game exe launched on Windows 10/11)
    if let Ok(children) = hkcu.open_subkey(r"System\GameConfigStore\Children") {
        for sub_name in children.enum_keys().flatten() {
            let Ok(k) = children.open_subkey(&sub_name) else {
                continue;
            };
            let exe_raw: String = k.get_value("MatchedExeFullPath").unwrap_or_default();
            if exe_raw.trim().is_empty() {
                continue;
            }
            let exe_path = PathBuf::from(exe_raw.trim());
            if !exe_path.is_file() || is_non_game_system_path(&exe_path) {
                continue;
            }
            let drive = drive_letter_of(&exe_path).to_ascii_uppercase();
            if !active_drives.contains(&drive) {
                continue;
            }
            let stem = exe_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if stem.is_empty()
                || is_noise_exe(&stem)
                || NON_GAME_EXE_WORDS.iter().any(|w| {
                    stem == *w
                        || stem.starts_with(&format!("{w}-"))
                        || stem.starts_with(&format!("{w}_"))
                })
            {
                continue;
            }
            let Some(game_dir) = resolve_game_root_from_exe(&exe_path) else {
                continue;
            };
            if is_non_game_system_path(&game_dir)
                || should_skip_dir(&game_dir, excluded_dirs)
                || is_under_any(&game_dir, owned_dirs)
                || game_dir.join(".git").exists()
                || game_dir.join("Cargo.toml").exists()
                || game_dir.join("package.json").exists()
            {
                continue;
            }
            let norm = game_dir.to_string_lossy().to_lowercase();
            if seen_dirs.insert(norm) {
                results.push((game_dir, exe_path, "Windows GameConfigStore".to_string()));
            }
        }
    }

    // 2. DirectX UserGpuPreferences (validate via analyze_candidate_dir so non-game apps are never added)
    if let Ok(gpu_prefs) = hkcu.open_subkey(r"Software\Microsoft\DirectX\UserGpuPreferences") {
        for (val_name, _) in gpu_prefs.enum_values().flatten() {
            if !val_name.to_ascii_lowercase().ends_with(".exe") {
                continue;
            }
            let exe_path = PathBuf::from(&val_name);
            if !exe_path.is_file() || is_non_game_system_path(&exe_path) {
                continue;
            }
            let drive = drive_letter_of(&exe_path).to_ascii_uppercase();
            if !active_drives.contains(&drive) {
                continue;
            }
            let Some(game_dir) = resolve_game_root_from_exe(&exe_path) else {
                continue;
            };
            if is_non_game_system_path(&game_dir)
                || should_skip_dir(&game_dir, excluded_dirs)
                || is_under_any(&game_dir, owned_dirs)
            {
                continue;
            }
            let norm = game_dir.to_string_lossy().to_lowercase();
            if !seen_dirs.contains(&norm)
                && let Some(ds) = analyze_candidate_dir(&game_dir, false)
                && ds.score >= 55
            {
                seen_dirs.insert(norm);
                results.push((game_dir, ds.exe, format!("GPU Prefs · {}", ds.reason)));
            }
        }
    }

    results
}

#[cfg(not(windows))]
fn collect_windows_known_game_exes(
    _active_drives: &HashSet<String>,
    _owned_dirs: &[PathBuf],
    _excluded_dirs: &[String],
) -> Vec<(PathBuf, PathBuf, String)> {
    Vec::new()
}
