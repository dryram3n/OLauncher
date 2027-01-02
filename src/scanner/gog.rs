use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::storage::{fnv1a_hex, now_epoch};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

pub fn scan_gog(drives: &[DriveInfo]) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen = HashSet::new();
    let now = now_epoch();

    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

        let roots = [
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\GOG.com\Games"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\GOG.com\Games"),
            (HKEY_CURRENT_USER, r"Software\GOG.com\Games"),
        ];

        for (hive, sub) in roots {
            let Ok(parent) = RegKey::predef(hive).open_subkey(sub) else {
                continue;
            };
            for key_name in parent.enum_keys().flatten() {
                let Ok(subkey) = parent.open_subkey(&key_name) else {
                    continue;
                };
                let title = subkey
                    .get_value::<String, _>("gameName")
                    .or_else(|_| subkey.get_value::<String, _>("GAMENAME"))
                    .unwrap_or_default();
                let dir = subkey
                    .get_value::<String, _>("path")
                    .or_else(|_| subkey.get_value::<String, _>("PATH"))
                    .unwrap_or_default();
                if title.is_empty() || dir.is_empty() {
                    continue;
                }
                let dir_path = PathBuf::from(&dir);
                if !dir_path.exists() {
                    continue;
                }
                let game_id = subkey
                    .get_value::<String, _>("gameID")
                    .unwrap_or_else(|_| key_name.clone());
                let dir_norm = dir.trim_end_matches('\\').to_lowercase();
                if seen.contains(&game_id) || seen.contains(&dir_norm) {
                    continue;
                }
                seen.insert(game_id.clone());
                seen.insert(dir_norm);
                let exe = subkey
                    .get_value::<String, _>("exe")
                    .ok()
                    .map(PathBuf::from)
                    .filter(|p| p.exists());
                let launch_param = subkey
                    .get_value::<String, _>("launchParam")
                    .unwrap_or_default();
                let args = crate::launcher::split_args(&launch_param);

                owned_dirs.push(dir_path.clone());
                let launch = if let Some(ref exe_p) = exe {
                    LaunchAction::Executable {
                        path: exe_p.to_string_lossy().to_string(),
                        args,
                        cwd: Some(dir.clone()),
                    }
                } else {
                    LaunchAction::Uri {
                        uri: format!("goggalaxy://openGameView/{game_id}"),
                    }
                };
                games.push(GameEntry {
                    id: format!("gog_{}", fnv1a_hex(&game_id)),
                    title: title.clone(),
                    sort_title: GameEntry::normalized_sort_title(&title),
                    source: GameSource::Gog,
                    source_id: Some(game_id),
                    install_dir: Some(dir),
                    exe_path: exe.map(|p| p.to_string_lossy().to_string()),
                    drive: drive_letter_of(&dir_path),
                    launch,
                    added_epoch: now,
                    confidence: 97,
                    detection_reason: "GOG registry".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    // Also inspect goggame-*.info manifests inside common GOG folders across all drives
    for drive in drives {
        for rel in ["GOG Games", "Games\\GOG Games", "Games", "PC Games"] {
            let root = PathBuf::from(&drive.root).join(rel);
            let Ok(rd) = fs::read_dir(&root) else {
                continue;
            };
            for folder in rd.flatten() {
                let fpath = folder.path();
                if !fpath.is_dir() {
                    continue;
                }
                let Ok(inner) = fs::read_dir(&fpath) else {
                    continue;
                };
                // Collect all goggame-*.info files and prefer the root manifest (rootGameId == gameId)
                // over DLC manifests that live in the same folder.
                type GogManifestCandidate = (bool, String, String, Option<PathBuf>, Vec<String>);
                let mut candidates: Vec<GogManifestCandidate> = Vec::new();
                for file in inner.flatten() {
                    let ip = file.path();
                    let name = ip.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if !name.starts_with("goggame-") || !name.ends_with(".info") {
                        continue;
                    }
                    let Ok(raw) = fs::read_to_string(&ip) else {
                        continue;
                    };
                    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                        continue;
                    };
                    let title = val
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let game_id = val
                        .get("gameId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if title.is_empty() || game_id.is_empty() {
                        continue;
                    }
                    let root_id = val
                        .get("rootGameId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    let is_root = root_id.is_empty() || root_id == game_id;
                    let primary_task =
                        val.get("playTasks")
                            .and_then(|v| v.as_array())
                            .and_then(|arr| {
                                let file_tasks: Vec<_> = arr
                                    .iter()
                                    .filter(|t| {
                                        t.get("type")
                                            .and_then(|s| s.as_str())
                                            .is_none_or(|ty| !ty.eq_ignore_ascii_case("URLTask"))
                                    })
                                    .collect();
                                file_tasks
                                    .iter()
                                    .copied()
                                    .find(|t| {
                                        t.get("isPrimary")
                                            .and_then(|b| b.as_bool())
                                            .unwrap_or(false)
                                    })
                                    .or_else(|| file_tasks.first().copied())
                            });
                    let exe = primary_task
                        .and_then(|t| t.get("path").and_then(|p| p.as_str()))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|rel_exe| fpath.join(rel_exe))
                        .filter(|p| p.is_file());
                    let task_args = primary_task
                        .and_then(|t| t.get("arguments").and_then(|p| p.as_str()))
                        .map(crate::launcher::split_args)
                        .unwrap_or_default();
                    candidates.push((is_root, game_id, title, exe, task_args));
                }
                candidates.sort_by_key(|c| std::cmp::Reverse((c.0, c.3.is_some())));
                if let Some((_, game_id, title, exe, task_args)) = candidates.into_iter().next() {
                    let dir_norm = fpath
                        .to_string_lossy()
                        .replace('/', "\\")
                        .trim_end_matches('\\')
                        .to_lowercase();
                    if seen.contains(&game_id) || seen.contains(&dir_norm) {
                        continue;
                    }
                    seen.insert(game_id.clone());
                    seen.insert(dir_norm);
                    owned_dirs.push(fpath.clone());

                    let launch = if let Some(ref exe_p) = exe {
                        LaunchAction::Executable {
                            path: exe_p.to_string_lossy().to_string(),
                            args: task_args,
                            cwd: Some(fpath.to_string_lossy().to_string()),
                        }
                    } else {
                        LaunchAction::Uri {
                            uri: format!(
                                "goggalaxy://openGameView/{}",
                                crate::launcher::url_encode_segment(&game_id)
                            ),
                        }
                    };

                    games.push(GameEntry {
                        id: format!("gog_{}", fnv1a_hex(&game_id)),
                        title: title.clone(),
                        sort_title: GameEntry::normalized_sort_title(&title),
                        source: GameSource::Gog,
                        source_id: Some(game_id),
                        install_dir: Some(fpath.to_string_lossy().to_string()),
                        exe_path: exe.map(|p| p.to_string_lossy().to_string()),
                        drive: drive_letter_of(&fpath),
                        launch,
                        added_epoch: now,
                        confidence: 95,
                        detection_reason: "GOG manifest (.info)".to_string(),
                        ..Default::default()
                    });
                }
            }
        }
    }

    (games, owned_dirs)
}
