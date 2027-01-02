use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::scanner::steam::is_noise_exe;
use crate::storage::{fnv1a_hex, now_epoch};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn scan_other_launchers(drives: &[DriveInfo]) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen = HashSet::new();
    let now = now_epoch();

    // 1. itch.io apps
    let mut itch_roots = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        itch_roots.push(PathBuf::from(&appdata).join("itch").join("apps"));
    }
    for drive in drives {
        for rel in ["itch", "itch.io", "Games\\itch", "Games\\itch.io"] {
            itch_roots.push(PathBuf::from(&drive.root).join(rel));
        }
    }
    for root in itch_roots {
        if !root.is_dir() {
            continue;
        }
        let Ok(rd) = fs::read_dir(&root) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let Some(exe) = find_first_exe(&p) else {
                continue;
            };
            let norm = p.to_string_lossy().to_lowercase();
            if !seen.insert(norm.clone()) {
                continue;
            }
            let title = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("itch Game")
                .replace(['-', '_'], " ");
            owned_dirs.push(p.clone());
            games.push(GameEntry {
                id: format!("itch_{}", fnv1a_hex(&norm)),
                sort_title: GameEntry::normalized_sort_title(&title),
                title,
                source: GameSource::Itch,
                install_dir: Some(p.to_string_lossy().to_string()),
                exe_path: Some(exe.clone()),
                drive: drive_letter_of(&p),
                launch: LaunchAction::Executable {
                    path: exe,
                    args: Vec::new(),
                    cwd: Some(p.to_string_lossy().to_string()),
                },
                added_epoch: now,
                confidence: 86,
                detection_reason: "itch.io apps folder".to_string(),
                ..Default::default()
            });
        }
    }

    // 2. Amazon Games library folders
    for drive in drives {
        for rel in ["Amazon Games\\Library", "Games\\Amazon Games"] {
            let root = PathBuf::from(&drive.root).join(rel);
            let Ok(rd) = fs::read_dir(&root) else {
                continue;
            };
            owned_dirs.push(root.clone());
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let Some(exe) = find_first_exe(&p) else {
                    continue;
                };
                let norm = p.to_string_lossy().to_lowercase();
                if !seen.insert(norm.clone()) {
                    continue;
                }
                let title = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Amazon Game")
                    .to_string();
                owned_dirs.push(p.clone());
                games.push(GameEntry {
                    id: format!("amzn_{}", fnv1a_hex(&norm)),
                    sort_title: GameEntry::normalized_sort_title(&title),
                    title,
                    source: GameSource::Amazon,
                    install_dir: Some(p.to_string_lossy().to_string()),
                    exe_path: Some(exe.clone()),
                    drive: drive_letter_of(&p),
                    launch: LaunchAction::Executable {
                        path: exe,
                        args: Vec::new(),
                        cwd: Some(p.to_string_lossy().to_string()),
                    },
                    added_epoch: now,
                    confidence: 86,
                    detection_reason: "Amazon Games library".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    // 3. Minecraft / Prism Launcher / Modrinth
    if let Ok(appdata) = std::env::var("APPDATA") {
        let appdata_p = PathBuf::from(&appdata);

        // Prism Launcher instances
        let prism_exe = find_exe_candidates(&[
            appdata_p.join("PrismLauncher").join("prismlauncher.exe"),
            PathBuf::from(r"C:\Program Files\PrismLauncher\prismlauncher.exe"),
            std::env::var("LOCALAPPDATA")
                .map(|l| {
                    PathBuf::from(l)
                        .join("Programs")
                        .join("PrismLauncher")
                        .join("prismlauncher.exe")
                })
                .unwrap_or_default(),
        ]);
        let prism_instances = appdata_p.join("PrismLauncher").join("instances");
        if prism_instances.is_dir()
            && let Ok(rd) = fs::read_dir(&prism_instances)
        {
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let inst_name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if inst_name.is_empty() || inst_name.starts_with('_') || inst_name.starts_with('.')
                {
                    continue;
                }
                let cfg = p.join("instance.cfg");
                if !cfg.exists() {
                    continue;
                }
                let title = fs::read_to_string(&cfg)
                    .ok()
                    .and_then(|raw| {
                        raw.lines()
                            .find_map(|l| l.strip_prefix("name=").map(|v| v.trim().to_string()))
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| inst_name.to_string());
                let full_title = format!("Minecraft: {title}");
                let norm = p.to_string_lossy().to_lowercase();
                if !seen.insert(norm.clone()) {
                    continue;
                }
                let launch = if let Some(ref pe) = prism_exe {
                    LaunchAction::Executable {
                        path: pe.to_string_lossy().to_string(),
                        args: vec!["--launch".to_string(), inst_name.to_string()],
                        cwd: pe.parent().map(|d| d.to_string_lossy().to_string()),
                    }
                } else {
                    continue;
                };
                games.push(GameEntry {
                    id: format!("mc_prism_{}", fnv1a_hex(&norm)),
                    sort_title: GameEntry::normalized_sort_title(&full_title),
                    title: full_title,
                    source: GameSource::Minecraft,
                    install_dir: Some(p.to_string_lossy().to_string()),
                    exe_path: prism_exe.as_ref().map(|e| e.to_string_lossy().to_string()),
                    drive: drive_letter_of(&p),
                    launch,
                    added_epoch: now,
                    confidence: 92,
                    detection_reason: "Prism Launcher instance".to_string(),
                    ..Default::default()
                });
            }
        }

        // Official Minecraft Launcher
        let mc_dir = appdata_p.join(".minecraft");
        if mc_dir.is_dir() && mc_dir.join("launcher_profiles.json").exists() {
            let launcher = find_exe_candidates(&[
                PathBuf::from(r"C:\XboxGames\Minecraft Launcher\Content\Minecraft.exe"),
                PathBuf::from(r"C:\Program Files (x86)\Minecraft Launcher\MinecraftLauncher.exe"),
                PathBuf::from(r"C:\Program Files\Minecraft Launcher\MinecraftLauncher.exe"),
            ]);
            if let Some(exe) = launcher {
                let norm = mc_dir.to_string_lossy().to_lowercase();
                if seen.insert(norm.clone()) {
                    games.push(GameEntry {
                        id: format!("mc_official_{}", fnv1a_hex(&norm)),
                        title: "Minecraft".to_string(),
                        sort_title: "minecraft".to_string(),
                        source: GameSource::Minecraft,
                        install_dir: Some(mc_dir.to_string_lossy().to_string()),
                        exe_path: Some(exe.to_string_lossy().to_string()),
                        drive: drive_letter_of(&exe),
                        launch: LaunchAction::Executable {
                            path: exe.to_string_lossy().to_string(),
                            args: Vec::new(),
                            cwd: exe.parent().map(|d| d.to_string_lossy().to_string()),
                        },
                        added_epoch: now,
                        confidence: 93,
                        detection_reason: "Minecraft Launcher".to_string(),
                        ..Default::default()
                    });
                }
            }
        }
    }

    // 4. HoYoverse / HoYoPlay launcher games (Genshin, Honkai Star Rail, ZZZ, Petit Planet, etc.)
    for drive in drives {
        for rel in [
            "HoYoPlay",
            "Hoyo",
            "HoYoverse",
            "Games\\HoYoPlay",
            "Program Files\\HoYoPlay",
        ] {
            let root = PathBuf::from(&drive.root).join(rel);
            let games_sub = root.join("games");
            if !games_sub.is_dir() {
                continue;
            }
            let Ok(rd) = fs::read_dir(&games_sub) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let has_game_marker = p.join("pkg_version").exists()
                    || fs::read_dir(&p).ok().is_some_and(|r| {
                        r.flatten().any(|f| {
                            f.file_name()
                                .to_string_lossy()
                                .to_lowercase()
                                .ends_with("_data")
                        })
                    });
                if !has_game_marker {
                    continue;
                }
                let Some(exe) = find_first_exe(&p) else {
                    continue;
                };
                let norm = p.to_string_lossy().to_lowercase();
                if !seen.insert(norm.clone()) {
                    continue;
                }
                let title = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("HoYoverse Game")
                    .to_string();
                owned_dirs.push(p.clone());
                games.push(GameEntry {
                    id: format!("hoyo_{}", fnv1a_hex(&norm)),
                    sort_title: GameEntry::normalized_sort_title(&title),
                    title,
                    source: GameSource::Standalone,
                    install_dir: Some(p.to_string_lossy().to_string()),
                    exe_path: Some(exe.clone()),
                    drive: drive_letter_of(&p),
                    launch: LaunchAction::Executable {
                        path: exe,
                        args: Vec::new(),
                        cwd: Some(p.to_string_lossy().to_string()),
                    },
                    added_epoch: now,
                    confidence: 90,
                    detection_reason: "HoYoPlay game folder".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    // 5. ViceLauncher (GTA VI ports & community runners) across all drives
    scan_vicelauncher(drives, &mut games, &mut owned_dirs, &mut seen, now);

    // 6. Rockstar Games Launcher installs (registry)
    scan_rockstar_games(&mut games, &mut owned_dirs, &mut seen, now);

    // 7. Popular community & standalone clients (FiveM, RedM, Wuthering Waves, Escape from Tarkov, Star Citizen)
    scan_community_clients(drives, &mut games, &mut owned_dirs, &mut seen, now);

    (games, owned_dirs)
}

/// Inspect a directory to see if it is a ViceLauncher installation (GTA VI port launcher).
pub(crate) fn detect_vicelauncher_dir(dir: &Path) -> Option<GameEntry> {
    let exe = dir.join("ViceLauncher.exe");
    if !exe.is_file() {
        return None;
    }
    let has_marker = dir.join("runners.json").is_file()
        || dir.join("game-builds.json").is_file()
        || dir.join("Recipes").is_dir()
        || dir.join("Game").is_dir();
    if !has_marker {
        return None;
    }

    // Infer the game title from Game/<Title> subfolder if present, else default to Grand Theft Auto VI
    let mut title = String::new();
    let game_sub = dir.join("Game");
    if game_sub.is_dir()
        && let Ok(rd) = fs::read_dir(&game_sub)
    {
        for e in rd.flatten() {
            if e.path().is_dir()
                && let Some(name) = e.file_name().to_str()
                && !name.starts_with('.')
                && !name.eq_ignore_ascii_case("saves")
            {
                title = name.trim().to_string();
                break;
            }
        }
    }
    if title.is_empty() {
        let folder = dir.file_name().and_then(|n| n.to_str()).unwrap_or("GTA VI");
        if folder.to_ascii_lowercase().contains("gta")
            || folder.to_ascii_lowercase().contains("vice")
        {
            title = "Grand Theft Auto VI".to_string();
        } else {
            title = folder.to_string();
        }
    }

    let logo = dir
        .join("logo.png")
        .is_file()
        .then(|| dir.join("logo.png").to_string_lossy().to_string());
    let norm = dir.to_string_lossy().to_lowercase();
    let dir_str = dir.to_string_lossy().to_string();
    let exe_str = exe.to_string_lossy().to_string();
    let size_bytes = quick_dir_size_limited(dir);

    Some(GameEntry {
        id: format!("vice_{}", fnv1a_hex(&norm)),
        sort_title: GameEntry::normalized_sort_title(&title),
        title,
        source: GameSource::Standalone,
        platform_tag: Some("ViceLauncher".to_string()),
        install_dir: Some(dir_str.clone()),
        exe_path: Some(exe_str.clone()),
        drive: drive_letter_of(dir),
        size_bytes,
        icon_path: logo,
        launch: LaunchAction::Executable {
            path: exe_str,
            args: Vec::new(),
            cwd: Some(dir_str),
        },
        added_epoch: now_epoch(),
        confidence: 95,
        detection_reason: "ViceLauncher (GTA VI port)".to_string(),
        ..Default::default()
    })
}

fn scan_vicelauncher(
    drives: &[DriveInfo],
    games: &mut Vec<GameEntry>,
    owned_dirs: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    now: u64,
) {
    let mut probe_dirs: Vec<PathBuf> = Vec::new();

    for drive in drives {
        let root = PathBuf::from(&drive.root);
        // Mark <Drive>:\ViceLauncher\ports as owned so standalone scan doesn't create duplicate port-runner entries
        let ports_root = root.join("ViceLauncher");
        if ports_root.join("ports").is_dir() {
            owned_dirs.push(ports_root.clone());
        }
        // Check top-level folders on every drive (fast: only reads root entries)
        if let Ok(rd) = fs::read_dir(&root) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    probe_dirs.push(p.clone());
                    // Also check 1 level inside common game roots
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if matches!(
                        name.as_str(),
                        "games" | "pc games" | "ports" | "launchers" | "gaming" | "vicelauncher"
                    ) && let Ok(rd2) = fs::read_dir(&p)
                    {
                        for e2 in rd2.flatten() {
                            if e2.path().is_dir() {
                                probe_dirs.push(e2.path());
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(home) = std::env::var("USERPROFILE") {
        for sub in ["Games", "Desktop", "Downloads"] {
            let base = PathBuf::from(&home).join(sub);
            if let Ok(rd) = fs::read_dir(&base) {
                for entry in rd.flatten() {
                    if entry.path().is_dir() {
                        probe_dirs.push(entry.path());
                    }
                }
            }
        }
    }

    let mut probed: HashSet<String> = HashSet::new();
    let mut candidates: Vec<(bool, bool, u64, PathBuf, GameEntry)> = Vec::new();
    for dir in probe_dirs {
        let norm = dir.to_string_lossy().to_lowercase();
        if !probed.insert(norm.clone()) || seen.contains(&norm) {
            continue;
        }
        if let Some(mut entry) = detect_vicelauncher_dir(&dir) {
            seen.insert(norm);
            entry.added_epoch = now;
            // Mark every ViceLauncher directory as owned so standalone scan never duplicates spare archives
            owned_dirs.push(dir.clone());
            let has_game_dir = dir.join("Game").is_dir();
            let not_in_downloads = !dir
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains("\\downloads\\");
            candidates.push((has_game_dir, not_in_downloads, entry.size_bytes, dir, entry));
        }
    }

    // Prefer the primary install per title (has Game\ folder > outside Downloads > largest size)
    candidates.sort_by_key(|a| std::cmp::Reverse((a.0, a.1, a.2)));
    let mut kept_titles: HashSet<String> = HashSet::new();
    for (_, _, _, _, entry) in candidates {
        if kept_titles.insert(entry.sort_title.clone()) {
            games.push(entry);
        }
    }
}

fn scan_rockstar_games(
    games: &mut Vec<GameEntry>,
    owned_dirs: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    now: u64,
) {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_LOCAL_MACHINE;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        for base in [
            r"SOFTWARE\WOW6432Node\Rockstar Games",
            r"SOFTWARE\Rockstar Games",
        ] {
            let Ok(parent) = hklm.open_subkey(base) else {
                continue;
            };
            for sub_name in parent.enum_keys().flatten() {
                let low = sub_name.to_ascii_lowercase();
                if low.contains("launcher") || low.contains("social club") {
                    continue;
                }
                let Ok(sub) = parent.open_subkey(&sub_name) else {
                    continue;
                };
                let folder: String = sub
                    .get_value("InstallFolder")
                    .or_else(|_| sub.get_value("InstallFolderSteam"))
                    .unwrap_or_default();
                if folder.trim().is_empty() {
                    continue;
                }
                let dir = PathBuf::from(folder.trim());
                if !dir.is_dir() {
                    continue;
                }
                // Skip if inside SteamLibrary (Steam scanner owns it)
                if dir
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("steamapps")
                {
                    continue;
                }
                let Some(exe) = find_first_exe(&dir) else {
                    continue;
                };
                let norm = dir.to_string_lossy().to_lowercase();
                if !seen.insert(norm.clone()) {
                    continue;
                }
                owned_dirs.push(dir.clone());
                games.push(GameEntry {
                    id: format!("rstar_{}", fnv1a_hex(&norm)),
                    sort_title: GameEntry::normalized_sort_title(&sub_name),
                    title: sub_name,
                    source: GameSource::Standalone,
                    platform_tag: Some("Rockstar".to_string()),
                    install_dir: Some(dir.to_string_lossy().to_string()),
                    exe_path: Some(exe.clone()),
                    drive: drive_letter_of(&dir),
                    launch: LaunchAction::Executable {
                        path: exe,
                        args: Vec::new(),
                        cwd: Some(dir.to_string_lossy().to_string()),
                    },
                    added_epoch: now,
                    confidence: 92,
                    detection_reason: "Rockstar Games registry".to_string(),
                    ..Default::default()
                });
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (games, owned_dirs, seen, now);
    }
}

fn scan_community_clients(
    drives: &[DriveInfo],
    games: &mut Vec<GameEntry>,
    owned_dirs: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    now: u64,
) {
    // FiveM & RedM in %LOCALAPPDATA%
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let local_p = PathBuf::from(&local);
        for (folder, exe_name, title, tag) in [
            ("FiveM", "FiveM.exe", "FiveM (GTA V RP)", "FiveM"),
            ("RedM", "RedM.exe", "RedM (RDR2 RP)", "RedM"),
        ] {
            let dir = local_p.join(folder);
            let exe = dir.join(exe_name);
            if exe.is_file() {
                let norm = dir.to_string_lossy().to_lowercase();
                if seen.insert(norm.clone()) {
                    owned_dirs.push(dir.clone());
                    games.push(GameEntry {
                        id: format!("comm_{}", fnv1a_hex(&norm)),
                        sort_title: GameEntry::normalized_sort_title(title),
                        title: title.to_string(),
                        source: GameSource::Standalone,
                        platform_tag: Some(tag.to_string()),
                        install_dir: Some(dir.to_string_lossy().to_string()),
                        exe_path: Some(exe.to_string_lossy().to_string()),
                        drive: drive_letter_of(&dir),
                        launch: LaunchAction::Executable {
                            path: exe.to_string_lossy().to_string(),
                            args: Vec::new(),
                            cwd: Some(dir.to_string_lossy().to_string()),
                        },
                        added_epoch: now,
                        confidence: 92,
                        detection_reason: format!("{tag} client"),
                        ..Default::default()
                    });
                }
            }
        }
    }

    // Wuthering Waves, Escape from Tarkov, Star Citizen across drives
    for drive in drives {
        let root = PathBuf::from(&drive.root);
        let probes: &[(&str, &str, &str, &str)] = &[
            (
                "Wuthering Waves\\Wuthering Waves Game",
                "Wuthering Waves.exe",
                "Wuthering Waves",
                "Kuro",
            ),
            (
                "Games\\Wuthering Waves\\Wuthering Waves Game",
                "Wuthering Waves.exe",
                "Wuthering Waves",
                "Kuro",
            ),
            (
                "Battlestate Games\\EFT",
                "EscapeFromTarkov.exe",
                "Escape from Tarkov",
                "BSG",
            ),
            (
                "Games\\Escape from Tarkov",
                "EscapeFromTarkov.exe",
                "Escape from Tarkov",
                "BSG",
            ),
            (
                "Roberts Space Industries\\StarCitizen\\LIVE",
                "Bin64\\StarCitizen.exe",
                "Star Citizen",
                "RSI",
            ),
        ];
        for (rel_dir, rel_exe, title, tag) in probes {
            let dir = root.join(rel_dir);
            let exe = dir.join(rel_exe);
            if exe.is_file() {
                let norm = dir.to_string_lossy().to_lowercase();
                if seen.insert(norm.clone()) {
                    owned_dirs.push(dir.clone());
                    games.push(GameEntry {
                        id: format!("comm_{}", fnv1a_hex(&norm)),
                        sort_title: GameEntry::normalized_sort_title(title),
                        title: title.to_string(),
                        source: GameSource::Standalone,
                        platform_tag: Some((*tag).to_string()),
                        install_dir: Some(dir.to_string_lossy().to_string()),
                        exe_path: Some(exe.to_string_lossy().to_string()),
                        drive: drive_letter_of(&dir),
                        launch: LaunchAction::Executable {
                            path: exe.to_string_lossy().to_string(),
                            args: Vec::new(),
                            cwd: Some(dir.to_string_lossy().to_string()),
                        },
                        added_epoch: now,
                        confidence: 92,
                        detection_reason: format!("{tag} standalone game"),
                        ..Default::default()
                    });
                }
            }
        }
    }
}

fn quick_dir_size_limited(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut visited = 0usize;
    for entry in walkdir::WalkDir::new(dir)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_file() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
            visited += 1;
            if visited >= 6000 {
                break;
            }
        }
    }
    total
}

fn find_exe_candidates(paths: &[PathBuf]) -> Option<PathBuf> {
    paths
        .iter()
        .find(|p| !p.as_os_str().is_empty() && p.exists())
        .cloned()
}

fn find_first_exe(dir: &Path) -> Option<String> {
    let mut best: Option<(u64, PathBuf)> = None;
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
        if is_noise_exe(&stem) || crate::scanner::epic::is_hoyo_noise_exe(&stem) {
            continue;
        }
        let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if best.as_ref().is_none_or(|b| sz > b.0) {
            best = Some((sz, p.to_path_buf()));
        }
    }
    best.map(|(_, p)| p.to_string_lossy().to_string())
}
