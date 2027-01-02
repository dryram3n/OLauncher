use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::scanner::steam::is_noise_exe;
use crate::storage::{fnv1a_hex, now_epoch};
use std::collections::HashSet;
use std::path::PathBuf;

pub fn scan_ubisoft(drives: &[DriveInfo]) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen = HashSet::new();
    let now = now_epoch();

    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

        let roots = [
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs",
            ),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Ubisoft\Launcher\Installs"),
            (
                HKEY_CURRENT_USER,
                r"Software\Ubisoft\Ubisoft Game Launcher\Installs",
            ),
        ];

        for (hive, sub) in roots {
            let Ok(parent) = RegKey::predef(hive).open_subkey(sub) else {
                continue;
            };
            for install_id in parent.enum_keys().flatten() {
                let Ok(subkey) = parent.open_subkey(&install_id) else {
                    continue;
                };
                let dir_raw = subkey
                    .get_value::<String, _>("InstallDir")
                    .unwrap_or_default();
                let dir = dir_raw
                    .replace('/', "\\")
                    .trim_end_matches('\\')
                    .to_string();
                if dir.is_empty() {
                    continue;
                }
                let dir_path = PathBuf::from(&dir);
                if !dir_path.exists()
                    || install_id.is_empty()
                    || !install_id.chars().all(|c| c.is_ascii_digit())
                    || !seen.insert(install_id.clone())
                {
                    continue;
                }
                let title = dir_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Ubisoft Game")
                    .to_string();
                let exe = pick_ubisoft_exe(&dir_path);

                owned_dirs.push(dir_path.clone());
                games.push(GameEntry {
                    id: format!("ubi_{}", fnv1a_hex(&install_id)),
                    sort_title: GameEntry::normalized_sort_title(&title),
                    title,
                    source: GameSource::Ubisoft,
                    source_id: Some(install_id.clone()),
                    install_dir: Some(dir),
                    exe_path: exe,
                    drive: drive_letter_of(&dir_path),
                    launch: LaunchAction::Uri {
                        uri: format!("uplay://launch/{install_id}/0"),
                    },
                    added_epoch: now,
                    confidence: 96,
                    detection_reason: format!("Ubisoft Connect registry ({install_id})"),
                    ..Default::default()
                });
            }
        }
    }

    // Also probe Ubisoft Game Launcher/games on every drive in case registry was cleaned
    for drive in drives {
        for rel in [
            "Program Files (x86)\\Ubisoft\\Ubisoft Game Launcher\\games",
            "Program Files\\Ubisoft\\Ubisoft Game Launcher\\games",
            "Ubisoft Game Launcher\\games",
            "Games\\Ubisoft",
        ] {
            let root = PathBuf::from(&drive.root).join(rel);
            let Ok(rd) = std::fs::read_dir(&root) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_dir() {
                    continue;
                }
                let key = p.to_string_lossy().to_lowercase();
                if owned_dirs
                    .iter()
                    .any(|d| d.to_string_lossy().to_lowercase() == key)
                {
                    continue;
                }
                let Some(exe) = pick_ubisoft_exe(&p) else {
                    continue;
                };
                let title = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Ubisoft Game")
                    .to_string();
                owned_dirs.push(p.clone());
                games.push(GameEntry {
                    id: format!("ubi_dir_{}", fnv1a_hex(&key)),
                    sort_title: GameEntry::normalized_sort_title(&title),
                    title,
                    source: GameSource::Ubisoft,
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
                    detection_reason: "Ubisoft games directory".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    (games, owned_dirs)
}

fn pick_ubisoft_exe(dir: &PathBuf) -> Option<String> {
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
        if is_noise_exe(&stem) || stem.contains("uplay") || stem.contains("ubisoftconnect") {
            continue;
        }
        let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if best.as_ref().is_none_or(|b| sz > b.0) {
            best = Some((sz, p.to_path_buf()));
        }
    }
    best.map(|(_, p)| p.to_string_lossy().to_string())
}
