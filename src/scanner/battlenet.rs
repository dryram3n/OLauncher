use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::storage::{fnv1a_hex, now_epoch};
use std::collections::HashSet;
use std::path::PathBuf;

const KNOWN_BLIZZARD: &[(&str, &str, &str)] = &[
    ("World of Warcraft", "WoW", "_retail_\\Wow.exe"),
    ("Overwatch", "Pro", "Overwatch.exe"),
    ("Overwatch 2", "Pro", "Overwatch.exe"),
    ("Diablo IV", "Fen", "Diablo IV.exe"),
    ("Diablo III", "D3", "x64\\Diablo III64.exe"),
    ("Diablo II Resurrected", "OSI", "D2R.exe"),
    ("Hearthstone", "WTCG", "Hearthstone.exe"),
    ("StarCraft II", "S2", "Versions\\Base\\SC2_x64.exe"),
    ("StarCraft", "S1", "x86_64\\StarCraft.exe"),
    (
        "Heroes of the Storm",
        "Hero",
        "Support64\\HeroesSwitcher_x64.exe",
    ),
    ("Warcraft III", "W3", "_retail_\\x86_64\\Warcraft III.exe"),
    ("Call of Duty", "AUKS", "cod.exe"),
    ("Crash Bandicoot 4", "WLBY", "CrashBandicoot4.exe"),
];

pub fn scan_battlenet(drives: &[DriveInfo]) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen = HashSet::new();
    let now = now_epoch();

    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_LOCAL_MACHINE;

        for sub in [
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            let Ok(parent) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(sub) else {
                continue;
            };
            for key_name in parent.enum_keys().flatten() {
                let Ok(subkey) = parent.open_subkey(&key_name) else {
                    continue;
                };
                let publisher = subkey
                    .get_value::<String, _>("Publisher")
                    .unwrap_or_default();
                let uninstall_str = subkey
                    .get_value::<String, _>("UninstallString")
                    .unwrap_or_default();
                let is_bnet = publisher.to_lowercase().contains("blizzard")
                    || uninstall_str.to_lowercase().contains("battle.net");
                if !is_bnet {
                    continue;
                }
                let display = subkey
                    .get_value::<String, _>("DisplayName")
                    .unwrap_or_default();
                let lower = display.to_lowercase();
                if display.is_empty() || lower == "battle.net" || lower.contains("blizzard app") {
                    continue;
                }
                let loc = subkey
                    .get_value::<String, _>("InstallLocation")
                    .unwrap_or_default();
                if loc.is_empty() {
                    continue;
                }
                let loc_path = PathBuf::from(&loc);
                if !loc_path.exists() {
                    continue;
                }
                let norm = loc.to_lowercase();
                if !seen.insert(norm.clone()) {
                    continue;
                }
                let code = KNOWN_BLIZZARD
                    .iter()
                    .find(|(n, _, _)| lower.contains(&n.to_lowercase()))
                    .map(|(_, c, _)| *c)
                    .unwrap_or("");
                let exe = subkey
                    .get_value::<String, _>("DisplayIcon")
                    .ok()
                    .map(|s| {
                        s.split(',')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_matches('"')
                            .to_string()
                    })
                    .filter(|s| !s.is_empty() && PathBuf::from(s).is_file());

                let launch = if !code.is_empty() {
                    LaunchAction::Uri {
                        uri: format!("battlenet://{code}"),
                    }
                } else if let Some(ref e) = exe {
                    LaunchAction::Executable {
                        path: e.clone(),
                        args: Vec::new(),
                        cwd: Some(loc.clone()),
                    }
                } else {
                    LaunchAction::Uri {
                        uri: "battlenet://".to_string(),
                    }
                };
                owned_dirs.push(loc_path.clone());
                games.push(GameEntry {
                    id: format!("bnet_{}", fnv1a_hex(&norm)),
                    sort_title: GameEntry::normalized_sort_title(&display),
                    title: display,
                    source: GameSource::BattleNet,
                    source_id: if code.is_empty() {
                        None
                    } else {
                        Some(code.to_string())
                    },
                    install_dir: Some(loc),
                    exe_path: exe,
                    drive: drive_letter_of(&loc_path),
                    launch,
                    added_epoch: now,
                    confidence: 95,
                    detection_reason: "Battle.net uninstall registry".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    // Fallback scan for known Blizzard folders across all drives
    for drive in drives {
        for base in [
            "Program Files (x86)",
            "Program Files",
            "Games",
            "Battle.net",
            "Battlenet",
            "",
        ] {
            let root = if base.is_empty() {
                PathBuf::from(&drive.root)
            } else {
                PathBuf::from(&drive.root).join(base)
            };
            for (name, code, rel_exe) in KNOWN_BLIZZARD {
                let dir = root.join(name);
                if !dir.is_dir() {
                    continue;
                }
                let norm = dir.to_string_lossy().to_lowercase();
                if seen.contains(&norm) {
                    continue;
                }
                let exe = dir.join(rel_exe);
                if !exe.exists() && !dir.join(".build.info").exists() {
                    continue;
                }
                seen.insert(norm.clone());
                owned_dirs.push(dir.clone());
                games.push(GameEntry {
                    id: format!("bnet_{}", fnv1a_hex(&norm)),
                    sort_title: GameEntry::normalized_sort_title(name),
                    title: (*name).to_string(),
                    source: GameSource::BattleNet,
                    source_id: Some((*code).to_string()),
                    install_dir: Some(dir.to_string_lossy().to_string()),
                    exe_path: exe.exists().then(|| exe.to_string_lossy().to_string()),
                    drive: drive_letter_of(&dir),
                    launch: LaunchAction::Uri {
                        uri: format!("battlenet://{code}"),
                    },
                    added_epoch: now,
                    confidence: 90,
                    detection_reason: "Battle.net folder fingerprint".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    (games, owned_dirs)
}
