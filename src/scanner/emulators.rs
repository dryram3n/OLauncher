use crate::models::{DriveInfo, EmulatorKind, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::storage::{fnv1a_hex, now_epoch};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
struct FoundEmulator {
    exe: PathBuf,
    root: PathBuf,
}

fn match_emulator_exe(file_name_lower: &str) -> Option<EmulatorKind> {
    match file_name_lower {
        "retroarch.exe" => Some(EmulatorKind::RetroArch),
        "dolphin.exe" => Some(EmulatorKind::Dolphin),
        "pcsx2-qt.exe" | "pcsx2.exe" | "pcsx2x64.exe" => Some(EmulatorKind::Pcsx2),
        "rpcs3.exe" => Some(EmulatorKind::Rpcs3),
        "duckstation-qt-x64-releaseltcg.exe" | "duckstation.exe" | "duckstation-qt.exe" => {
            Some(EmulatorKind::DuckStation)
        }
        "ppssppwindows64.exe" | "ppssppwindows.exe" | "ppsspp.exe" => Some(EmulatorKind::Ppsspp),
        "cemu.exe" => Some(EmulatorKind::Cemu),
        "ryujinx.exe" | "yuzu.exe" | "eden.exe" | "sudachi.exe" | "citron.exe" => {
            Some(EmulatorKind::Switch)
        }
        "azahar.exe" | "lime3ds.exe" | "citra-qt.exe" | "citra.exe" => Some(EmulatorKind::ThreeDs),
        "xenia.exe" | "xenia_canary.exe" => Some(EmulatorKind::Xenia),
        "mgba.exe" => Some(EmulatorKind::Mgba),
        "melonds.exe" => Some(EmulatorKind::MelonDs),
        "scummvm.exe" => Some(EmulatorKind::ScummVm),
        _ => None,
    }
}

fn emulator_for_ext(ext: &str) -> Vec<(EmulatorKind, &'static str)> {
    match ext {
        "rvz" | "gcz" | "wbfs" | "wad" | "gcm" => vec![(EmulatorKind::Dolphin, "GC / Wii")],
        "nsp" | "xci" => vec![(EmulatorKind::Switch, "Switch")],
        "3ds" | "cia" | "cci" => vec![(EmulatorKind::ThreeDs, "3DS")],
        "wua" | "wux" | "rpx" => vec![(EmulatorKind::Cemu, "Wii U")],
        "cso" => vec![(EmulatorKind::Ppsspp, "PSP")],
        "gba" => vec![
            (EmulatorKind::Mgba, "GBA"),
            (EmulatorKind::RetroArch, "GBA"),
        ],
        "gbc" => vec![
            (EmulatorKind::Mgba, "GBC"),
            (EmulatorKind::RetroArch, "GBC"),
        ],
        "gb" => vec![(EmulatorKind::Mgba, "GB"), (EmulatorKind::RetroArch, "GB")],
        "nds" => vec![
            (EmulatorKind::MelonDs, "NDS"),
            (EmulatorKind::RetroArch, "NDS"),
        ],
        "nes" | "fds" => vec![(EmulatorKind::RetroArch, "NES")],
        "sfc" | "smc" => vec![(EmulatorKind::RetroArch, "SNES")],
        "n64" | "z64" | "v64" => vec![(EmulatorKind::RetroArch, "N64")],
        "md" | "gen" | "smd" => vec![(EmulatorKind::RetroArch, "Genesis")],
        "chd" => vec![
            (EmulatorKind::DuckStation, "PS1"),
            (EmulatorKind::Pcsx2, "PS2"),
            (EmulatorKind::RetroArch, "Retro"),
        ],
        "pbp" | "cue" => vec![
            (EmulatorKind::DuckStation, "PS1"),
            (EmulatorKind::Ppsspp, "PSP"),
            (EmulatorKind::RetroArch, "PS1"),
        ],
        "iso" => vec![
            (EmulatorKind::Pcsx2, "PS2"),
            (EmulatorKind::Dolphin, "GC / Wii"),
            (EmulatorKind::Ppsspp, "PSP"),
            (EmulatorKind::Xenia, "Xbox 360"),
        ],
        "pkg" => vec![(EmulatorKind::Rpcs3, "PS3")],
        _ => Vec::new(),
    }
}

fn infer_platform_from_path(path: &Path, default_tag: &str) -> String {
    for comp in path.components() {
        let seg = comp.as_os_str().to_string_lossy().to_lowercase();
        let matched = match seg.as_str() {
            "ps2" | "playstation 2" | "playstation2" => Some("PS2"),
            "ps1" | "psx" | "playstation" => Some("PS1"),
            "ps3" | "playstation 3" => Some("PS3"),
            "psp" => Some("PSP"),
            "gamecube" | "gc" => Some("GameCube"),
            "wiiu" | "wii u" => Some("Wii U"),
            "wii" => Some("Wii"),
            "switch" | "ns" => Some("Switch"),
            "3ds" | "n3ds" => Some("3DS"),
            "nds" | "ds" => Some("NDS"),
            "gba" => Some("GBA"),
            "gbc" => Some("GBC"),
            "gb" => Some("GB"),
            "snes" | "sfc" => Some("SNES"),
            "nes" => Some("NES"),
            "n64" => Some("N64"),
            "dreamcast" | "dc" => Some("Dreamcast"),
            "saturn" => Some("Saturn"),
            "genesis" | "megadrive" => Some("Genesis"),
            "xbox360" | "xbox 360" => Some("Xbox 360"),
            _ => None,
        };
        if let Some(tag) = matched {
            return tag.to_string();
        }
    }
    default_tag.to_string()
}

fn find_emulators(drives: &[DriveInfo]) -> HashMap<EmulatorKind, FoundEmulator> {
    let mut found: HashMap<EmulatorKind, FoundEmulator> = HashMap::new();
    let mut search_roots = Vec::new();

    for drive in drives {
        for rel in [
            "Emulators",
            "Emu",
            "Emulation",
            "RetroArch",
            "RetroArch-Win64",
            "Games\\Emulators",
            "Games\\Emulation",
            "Program Files",
            "Program Files (x86)",
        ] {
            let p = PathBuf::from(&drive.root).join(rel);
            if p.is_dir() {
                search_roots.push(p);
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        search_roots.push(PathBuf::from(&local).join("Programs"));
    }
    if let Ok(app) = std::env::var("APPDATA") {
        search_roots.push(PathBuf::from(&app).join("RetroArch"));
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        search_roots.push(PathBuf::from(&home).join("Emulators"));
        search_roots.push(PathBuf::from(&home).join("RetroArch"));
    }

    for root in search_roots {
        if !root.is_dir() {
            continue;
        }
        let max_depth = if root
            .to_string_lossy()
            .to_lowercase()
            .contains("program files")
        {
            2
        } else {
            3
        };
        for entry in walkdir::WalkDir::new(&root)
            .max_depth(max_depth)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let fname = entry.file_name().to_string_lossy().to_lowercase();
            if !fname.ends_with(".exe") {
                continue;
            }
            if let Some(kind) = match_emulator_exe(&fname) {
                found.entry(kind).or_insert_with(|| {
                    let exe = entry.path().to_path_buf();
                    let eroot = exe.parent().unwrap_or(&root).to_path_buf();
                    FoundEmulator { exe, root: eroot }
                });
            }
        }
    }

    found
}

fn find_retroarch_core_dll(ra_root: &Path, ext: &str) -> Option<PathBuf> {
    let candidates: &[&str] = match ext {
        "nes" | "fds" => &["mesen_libretro.dll", "fceumm_libretro.dll", "nestopia_libretro.dll"],
        "sfc" | "smc" => &["bsnes_libretro.dll", "snes9x_libretro.dll"],
        "n64" | "z64" | "v64" => &["mupen64plus_next_libretro.dll", "parallel_n64_libretro.dll"],
        "gba" => &["mgba_libretro.dll", "vba_next_libretro.dll"],
        "gbc" | "gb" => &["gambatte_libretro.dll", "sameboy_libretro.dll", "mgba_libretro.dll"],
        "nds" => &["melonds_libretro.dll", "desmume_libretro.dll"],
        "md" | "gen" | "smd" => &["genesis_plus_gx_libretro.dll", "picodrive_libretro.dll"],
        "chd" | "pbp" | "cue" => &["swanstation_libretro.dll", "beetle_psx_hw_libretro.dll", "pcsx_rearmed_libretro.dll"],
        _ => return None,
    };
    let mut core_dirs = vec![ra_root.join("cores")];
    if let Ok(app) = std::env::var("APPDATA") {
        core_dirs.push(PathBuf::from(app).join("RetroArch").join("cores"));
    }
    for dir in core_dirs {
        for name in candidates {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn build_emu_args(kind: EmulatorKind, rom_path: &str, emu_root: &Path, ext: &str) -> Vec<String> {
    match kind {
        EmulatorKind::Dolphin => vec!["-b".to_string(), "-e".to_string(), rom_path.to_string()],
        EmulatorKind::Pcsx2 => vec![
            "-batch".to_string(),
            "-fullscreen".to_string(),
            "--".to_string(),
            rom_path.to_string(),
        ],
        EmulatorKind::DuckStation => vec![
            "-batch".to_string(),
            "-fullscreen".to_string(),
            "--".to_string(),
            rom_path.to_string(),
        ],
        EmulatorKind::Ppsspp => vec!["--fullscreen".to_string(), rom_path.to_string()],
        EmulatorKind::Cemu => vec!["-f".to_string(), "-g".to_string(), rom_path.to_string()],
        EmulatorKind::Rpcs3 => vec!["--no-gui".to_string(), rom_path.to_string()],
        EmulatorKind::RetroArch => {
            if let Some(core) = find_retroarch_core_dll(emu_root, ext) {
                vec!["-L".to_string(), core.to_string_lossy().to_string(), rom_path.to_string()]
            } else {
                vec![rom_path.to_string()]
            }
        }
        _ => vec![rom_path.to_string()],
    }
}

pub fn clean_rom_title(stem: &str) -> String {
    // Strip trailing/inline (USA), [v1.2], [!], {rev}, etc.
    let mut out = String::with_capacity(stem.len());
    let mut depth_paren = 0usize;
    let mut depth_brack = 0usize;
    for ch in stem.chars() {
        match ch {
            '(' => depth_paren += 1,
            ')' => depth_paren = depth_paren.saturating_sub(1),
            '[' => depth_brack += 1,
            ']' => depth_brack = depth_brack.saturating_sub(1),
            _ if depth_paren == 0 && depth_brack == 0 => out.push(ch),
            _ => {}
        }
    }
    let cleaned = out
        .replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(['-', ':', ' '])
        .trim()
        .to_string();
    if cleaned.is_empty() {
        stem.trim().to_string()
    } else {
        cleaned
    }
}

pub fn scan_emulators(
    drives: &[DriveInfo],
    custom_roots: &[String],
) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let emus = find_emulators(drives);
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen_roms = HashSet::new();
    let now = now_epoch();

    for emu in emus.values() {
        owned_dirs.push(emu.root.clone());
    }

    // 1. Parse RetroArch playlists (.lpl) when RetroArch is present
    if let Some(ra) = emus.get(&EmulatorKind::RetroArch) {
        let mut playlist_dirs = vec![ra.root.join("playlists")];
        if let Ok(app) = std::env::var("APPDATA") {
            playlist_dirs.push(PathBuf::from(&app).join("RetroArch").join("playlists"));
        }
        for pdir in playlist_dirs {
            let Ok(rd) = fs::read_dir(&pdir) else {
                continue;
            };
            for entry in rd.flatten() {
                let lp = entry.path();
                if lp.extension().and_then(|e| e.to_str()) != Some("lpl") {
                    continue;
                }
                let platform = lp
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("RetroArch")
                    .to_string();
                let Ok(raw) = fs::read_to_string(&lp) else {
                    continue;
                };
                let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                let Some(items) = val.get("items").and_then(|v| v.as_array()) else {
                    continue;
                };
                for item in items {
                    let Some(rom_path) = item.get("path").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    // RetroArch stores zipped ROMs as `archive.zip#inner.gba`; check the archive file itself.
                    let archive_part = rom_path.split('#').next().unwrap_or(rom_path);
                    let rom_pb = PathBuf::from(archive_part);
                    if !rom_pb.exists() || !seen_roms.insert(rom_path.to_lowercase()) {
                        continue;
                    }
                    let raw_label = item
                        .get("label")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty());
                    let label = raw_label.map(clean_rom_title).unwrap_or_else(|| {
                        clean_rom_title(
                            rom_pb.file_stem().and_then(|s| s.to_str()).unwrap_or("ROM"),
                        )
                    });
                    // Check local RetroArch Named_Boxarts thumbnail (sanitizing forbidden chars to '_')
                    let cover_path = raw_label.and_then(|lbl| {
                        let base_dir = pdir.parent()?;
                        let safe_lbl: String = lbl
                            .chars()
                            .map(|c| {
                                if matches!(c, '&' | '*' | '/' | ':' | '`' | '<' | '>' | '?' | '\\' | '|' | '"') {
                                    '_'
                                } else {
                                    c
                                }
                            })
                            .collect();
                        let thumb = base_dir
                            .join("thumbnails")
                            .join(&platform)
                            .join("Named_Boxarts")
                            .join(format!("{safe_lbl}.png"));
                        thumb.exists().then(|| thumb.to_string_lossy().to_string())
                    });
                    let core = item
                        .get("core_path")
                        .and_then(|v| v.as_str())
                        .filter(|c| !c.is_empty() && *c != "DETECT" && Path::new(c).exists());
                    let mut args = Vec::new();
                    if let Some(core_p) = core {
                        args.push("-L".to_string());
                        args.push(core_p.to_string());
                    }
                    args.push(rom_path.to_string());
                    let size_bytes = fs::metadata(&rom_pb).map(|m| m.len()).unwrap_or(0);
                    games.push(GameEntry {
                        id: format!("ra_{}", fnv1a_hex(&rom_path.to_lowercase())),
                        sort_title: GameEntry::normalized_sort_title(&label),
                        title: label,
                        source: GameSource::Emulator,
                        emulator: Some(EmulatorKind::RetroArch),
                        platform_tag: Some(platform.clone()),
                        install_dir: rom_pb.parent().map(|p| p.to_string_lossy().to_string()),
                        exe_path: Some(ra.exe.to_string_lossy().to_string()),
                        drive: drive_letter_of(&rom_pb),
                        size_bytes,
                        cover_path,
                        launch: LaunchAction::EmulatorRom {
                            emulator_exe: ra.exe.to_string_lossy().to_string(),
                            rom_path: rom_path.to_string(),
                            args,
                            cwd: Some(ra.root.to_string_lossy().to_string()),
                        },
                        added_epoch: now,
                        confidence: 92,
                        detection_reason: format!("RetroArch playlist ({platform})"),
                        ..Default::default()
                    });
                }
            }
        }
    }

    // 2. Scan common ROM folders across all drives if at least one emulator was found
    if !emus.is_empty() {
        let mut rom_roots = Vec::new();
        let mut seen_roots = HashSet::new();
        for drive in drives {
            for rel in [
                "ROMs",
                "ISOs",
                "Emulation\\roms",
                "Emulators\\ROMs",
                "Games\\ROMs",
                "Games\\ISOs",
            ] {
                let p = PathBuf::from(&drive.root).join(rel);
                if p.is_dir() && seen_roots.insert(p.to_string_lossy().to_lowercase()) {
                    rom_roots.push(p);
                }
            }
        }
        for custom in custom_roots {
            let p = PathBuf::from(custom);
            if p.is_dir() && seen_roots.insert(p.to_string_lossy().to_lowercase()) {
                rom_roots.push(p);
            }
        }

        for rroot in rom_roots {
            // Do NOT push broad rom_roots or user custom_scan_dirs into owned_dirs,
            // otherwise standalone games inside those folders are silently hidden!
            for entry in walkdir::WalkDir::new(&rroot)
                .max_depth(4)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let p = entry.path();
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if ext.is_empty() {
                    continue;
                }
                let candidates = emulator_for_ext(&ext);
                if candidates.is_empty() {
                    continue;
                }
                // Match best emulator by exact path component (avoids "magic" matching "gc" etc.)
                let inferred = infer_platform_from_path(p, "");
                let chosen = candidates
                    .iter()
                    .find(|(kind, _)| {
                        emus.contains_key(kind)
                            && ((*kind == EmulatorKind::Pcsx2 && inferred == "PS2")
                                || (*kind == EmulatorKind::Dolphin
                                    && matches!(inferred.as_str(), "GameCube" | "Wii"))
                                || (*kind == EmulatorKind::DuckStation && inferred == "PS1")
                                || (*kind == EmulatorKind::Ppsspp && inferred == "PSP")
                                || (*kind == EmulatorKind::Xenia && inferred == "Xbox 360"))
                    })
                    .or_else(|| candidates.iter().find(|(kind, _)| emus.contains_key(kind)));

                let Some((kind, default_tag)) = chosen else {
                    continue;
                };
                let emu = &emus[kind];
                let rom_str = p.to_string_lossy().to_string();
                if !seen_roms.insert(rom_str.to_lowercase()) {
                    continue;
                }
                let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                // Ignore tiny non-ROM files for disc formats
                if matches!(
                    ext.as_str(),
                    "iso" | "chd" | "rvz" | "cso" | "wbfs" | "nsp" | "xci"
                ) && size_bytes < 5 * 1024 * 1024
                {
                    continue;
                }
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("Game");
                let title = clean_rom_title(stem);
                let platform = infer_platform_from_path(p, default_tag);
                let args = build_emu_args(*kind, &rom_str, &emu.root, &ext);

                games.push(GameEntry {
                    id: format!("emu_{}", fnv1a_hex(&rom_str.to_lowercase())),
                    sort_title: GameEntry::normalized_sort_title(&title),
                    title,
                    source: GameSource::Emulator,
                    emulator: Some(*kind),
                    platform_tag: Some(platform.clone()),
                    install_dir: p.parent().map(|d| d.to_string_lossy().to_string()),
                    exe_path: Some(emu.exe.to_string_lossy().to_string()),
                    drive: drive_letter_of(p),
                    size_bytes,
                    launch: LaunchAction::EmulatorRom {
                        emulator_exe: emu.exe.to_string_lossy().to_string(),
                        rom_path: rom_str,
                        args,
                        cwd: Some(emu.root.to_string_lossy().to_string()),
                    },
                    added_epoch: now,
                    confidence: 86,
                    detection_reason: format!("{} ROM ({platform})", kind.label()),
                    ..Default::default()
                });
            }
        }
    }

    (games, owned_dirs)
}
