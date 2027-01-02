use crate::launcher::url_encode_segment;
use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::{drive_letter_of, is_excluded_drive};
use crate::storage::{fnv1a_hex, now_epoch};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn scan_epic(
    drives: &[DriveInfo],
    excluded_drives: &[String],
) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen = HashSet::new();
    let now = now_epoch();

    // 1. Primary source: rich ProgramData .item manifests (accurate DisplayName, size, category, URI)
    if let Ok(pd) = std::env::var("ProgramData") {
        let manifest_dir = PathBuf::from(&pd)
            .join("Epic")
            .join("EpicGamesLauncher")
            .join("Data")
            .join("Manifests");
        if let Ok(rd) = fs::read_dir(&manifest_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("item") {
                    continue;
                }
                let Ok(raw) = fs::read_to_string(&p) else {
                    continue;
                };
                let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                if val
                    .get("bIsIncompleteInstall")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    continue;
                }
                let is_app = val
                    .get("bIsApplication")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let categories = val
                    .get("AppCategories")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let is_game_cat = categories.is_empty()
                    || categories.iter().any(|c| {
                        c.as_str().is_some_and(|s| {
                            s.eq_ignore_ascii_case("games")
                                || s.eq_ignore_ascii_case("applications")
                        })
                    });
                if !is_app || !is_game_cat {
                    continue;
                }
                let title = val
                    .get("DisplayName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let install_loc = val
                    .get("InstallLocation")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if title.is_empty() || install_loc.is_empty() {
                    continue;
                }
                let install_path = PathBuf::from(install_loc);
                if !install_path.exists()
                    || is_excluded_drive(&drive_letter_of(&install_path), excluded_drives)
                {
                    continue;
                }
                let app_name = val.get("AppName").and_then(|v| v.as_str()).unwrap_or("");
                let namespace = val
                    .get("CatalogNamespace")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let item_id = val
                    .get("CatalogItemId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let dir_key = install_loc.trim_end_matches('\\').to_lowercase();
                let dedup_key = if !app_name.is_empty() {
                    app_name.to_string()
                } else {
                    dir_key.clone()
                };
                if !seen.insert(dedup_key.clone()) {
                    continue;
                }
                seen.insert(dir_key);

                let launch_exe = val
                    .get("LaunchExecutable")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| install_path.join(s))
                    .filter(|p| p.is_file());
                let size_bytes = val.get("InstallSize").and_then(|v| v.as_u64()).unwrap_or(0);
                let uri = if !namespace.is_empty() && !item_id.is_empty() && !app_name.is_empty() {
                    format!(
                        "com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true",
                        url_encode_segment(namespace),
                        url_encode_segment(item_id),
                        url_encode_segment(app_name)
                    )
                } else if !app_name.is_empty() {
                    format!(
                        "com.epicgames.launcher://apps/{}?action=launch&silent=true",
                        url_encode_segment(app_name)
                    )
                } else {
                    String::new()
                };
                let launch = if !uri.is_empty() {
                    LaunchAction::Uri { uri }
                } else if let Some(ref exe) = launch_exe {
                    LaunchAction::Executable {
                        path: exe.to_string_lossy().to_string(),
                        args: Vec::new(),
                        cwd: Some(install_loc.to_string()),
                    }
                } else {
                    continue;
                };

                owned_dirs.push(install_path.clone());
                games.push(GameEntry {
                    id: format!("epic_{}", fnv1a_hex(&dedup_key)),
                    title: title.to_string(),
                    sort_title: GameEntry::normalized_sort_title(title),
                    source: GameSource::Epic,
                    source_id: (!app_name.is_empty()).then(|| app_name.to_string()),
                    install_dir: Some(install_path.to_string_lossy().to_string()),
                    exe_path: launch_exe.map(|p| p.to_string_lossy().to_string()),
                    drive: drive_letter_of(&install_path),
                    size_bytes,
                    launch,
                    added_epoch: now,
                    confidence: 98,
                    detection_reason: "Epic Games manifest".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    // 2. Heroic Games Launcher (legendary installed.json)
    if let Ok(appdata) = std::env::var("APPDATA") {
        let heroic_leg = PathBuf::from(&appdata)
            .join("heroic")
            .join("legendaryConfig")
            .join("legendary")
            .join("installed.json");
        if let Ok(raw) = fs::read_to_string(&heroic_leg)
            && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw)
        {
            for (app_name, val) in map {
                let title = val.get("title").and_then(|v| v.as_str()).unwrap_or("");
                let install_path_str = val
                    .get("install_path")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if title.is_empty() || install_path_str.is_empty() {
                    continue;
                }
                let install_path = PathBuf::from(install_path_str);
                if !install_path.exists()
                    || is_excluded_drive(&drive_letter_of(&install_path), excluded_drives)
                {
                    continue;
                }
                let dir_key = install_path_str.trim_end_matches('\\').to_lowercase();
                if seen.contains(&app_name) || seen.contains(&dir_key) {
                    continue;
                }
                seen.insert(app_name.clone());
                seen.insert(dir_key);
                let exe = val
                    .get("executable")
                    .and_then(|v| v.as_str())
                    .map(|e| install_path.join(e))
                    .filter(|p| p.exists());
                let size_bytes = val
                    .get("install_size")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                owned_dirs.push(install_path.clone());
                games.push(GameEntry {
                    id: format!("epic_heroic_{}", fnv1a_hex(&app_name)),
                    title: title.to_string(),
                    sort_title: GameEntry::normalized_sort_title(title),
                    source: GameSource::Epic,
                    source_id: Some(app_name.clone()),
                    install_dir: Some(install_path_str.to_string()),
                    exe_path: exe.as_ref().map(|p| p.to_string_lossy().to_string()),
                    drive: drive_letter_of(&install_path),
                    size_bytes,
                    launch: if let Some(e) = exe {
                        LaunchAction::Executable {
                            path: e.to_string_lossy().to_string(),
                            args: Vec::new(),
                            cwd: Some(install_path_str.to_string()),
                        }
                    } else {
                        LaunchAction::Uri {
                            uri: format!("heroic://launch/{}", url_encode_segment(&app_name)),
                        }
                    },
                    added_epoch: now,
                    confidence: 95,
                    detection_reason: "Heroic / Legendary manifest".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    // 3. Fallback: LauncherInstalled.dat (only entries not already discovered via .item or Heroic)
    if let Ok(pd) = std::env::var("ProgramData") {
        let installed_dat = PathBuf::from(&pd)
            .join("Epic")
            .join("UnrealEngineLauncher")
            .join("LauncherInstalled.dat");
        if let Ok(raw) = fs::read_to_string(&installed_dat)
            && let Ok(val) = serde_json::from_str::<Value>(&raw)
            && let Some(list) = val.get("InstallationList").and_then(|v| v.as_array())
        {
            for item in list {
                let loc = item
                    .get("InstallLocation")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let app_name = item
                    .get("AppName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let namespace_id = item
                    .get("NamespaceId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if loc.is_empty()
                    || app_name.is_empty()
                    || app_name.starts_with("UE_")
                    || namespace_id.eq_ignore_ascii_case("ue")
                {
                    continue;
                }
                let p = PathBuf::from(loc);
                if !p.is_dir() || is_excluded_drive(&drive_letter_of(&p), excluded_drives) {
                    continue;
                }
                let dir_key = loc.trim_end_matches('\\').to_lowercase();
                if seen.contains(app_name) || seen.contains(&dir_key) {
                    continue;
                }
                let Some(exe) = find_best_epic_exe(&p) else {
                    continue;
                };
                seen.insert(app_name.to_string());
                seen.insert(dir_key);
                let title = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Epic Game")
                    .to_string();
                owned_dirs.push(p.clone());
                games.push(GameEntry {
                    id: format!("epic_{}", fnv1a_hex(app_name)),
                    sort_title: GameEntry::normalized_sort_title(&title),
                    title,
                    source: GameSource::Epic,
                    source_id: Some(app_name.to_string()),
                    install_dir: Some(loc.to_string()),
                    exe_path: Some(exe),
                    drive: drive_letter_of(&p),
                    launch: LaunchAction::Uri {
                        uri: format!(
                            "com.epicgames.launcher://apps/{}?action=launch&silent=true",
                            url_encode_segment(app_name)
                        ),
                    },
                    added_epoch: now,
                    confidence: 90,
                    detection_reason: "Epic LauncherInstalled.dat".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    // 4. Last fallback: .egstore folders (modern per-user Epic installs without ProgramData manifests)
    let mut uninstall_titles: Option<std::collections::HashMap<String, String>> = None;
    for drive in drives {
        for rel in ["Epic", "Epic Games", "Games\\Epic", "Games"] {
            let root = PathBuf::from(&drive.root).join(rel);
            let Ok(rd) = fs::read_dir(&root) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_dir() || !p.join(".egstore").is_dir() {
                    continue;
                }
                let p_lower = p.to_string_lossy().trim_end_matches('\\').to_lowercase();
                if seen.contains(&p_lower)
                    || owned_dirs.iter().any(|o| {
                        o.to_string_lossy().trim_end_matches('\\').to_lowercase() == p_lower
                    })
                {
                    continue;
                }
                let Some(exe) = find_best_epic_exe(&p) else {
                    continue;
                };
                let titles_map = uninstall_titles.get_or_insert_with(load_uninstall_titles_by_dir);
                let title = titles_map.get(&p_lower).cloned().unwrap_or_else(|| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Epic Game")
                        .to_string()
                });
                let app_id = read_egstore_app_name(&p.join(".egstore"));
                if let Some(ref id) = app_id
                    && seen.contains(id)
                {
                    continue;
                }
                seen.insert(p_lower.clone());
                if let Some(ref id) = app_id {
                    seen.insert(id.clone());
                }
                owned_dirs.push(p.clone());
                games.push(GameEntry {
                    id: format!("epic_eg_{}", fnv1a_hex(&p_lower)),
                    sort_title: GameEntry::normalized_sort_title(&title),
                    title,
                    source: GameSource::Epic,
                    source_id: app_id,
                    install_dir: Some(p.to_string_lossy().to_string()),
                    exe_path: Some(exe.clone()),
                    drive: drive_letter_of(&p),
                    launch: LaunchAction::Executable {
                        path: exe.clone(),
                        args: Vec::new(),
                        cwd: PathBuf::from(&exe)
                            .parent()
                            .map(|d| d.to_string_lossy().to_string()),
                    },
                    added_epoch: now,
                    confidence: 92,
                    detection_reason: "Epic .egstore folder".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    (games, owned_dirs)
}

pub(crate) fn is_hoyo_noise_exe(stem_lower: &str) -> bool {
    matches!(
        stem_lower,
        "7z" | "hpatchz" | "hyphelper" | "hypworker" | "hyupdater"
    ) || stem_lower.contains("crashreport")
}

fn find_best_epic_exe(dir: &Path) -> Option<String> {
    let mut best: Option<(i32, u64, PathBuf)> = None;
    for entry in walkdir::WalkDir::new(dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let p = entry.path();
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
        if crate::scanner::steam::is_noise_exe(&stem) || is_hoyo_noise_exe(&stem) {
            continue;
        }
        let mut score = 0i32;
        if stem == "launcher_epic" {
            score += 40;
        } else if stem == "hyp" {
            score += 32;
        } else if stem.ends_with("-win64-shipping") {
            score += 50;
        }
        if entry.depth() == 1 {
            score += 12;
        }
        let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let cand = (score, sz, p.to_path_buf());
        if best.as_ref().is_none_or(|b| (cand.0, cand.1) > (b.0, b.1)) {
            best = Some(cand);
        }
    }
    best.map(|(_, _, p)| p.to_string_lossy().to_string())
}

fn read_egstore_app_name(egstore: &Path) -> Option<String> {
    let rd = fs::read_dir(egstore).ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) == Some("mancpn")
            && let Ok(raw) = fs::read_to_string(&p)
            && let Ok(val) = serde_json::from_str::<Value>(&raw)
            && let Some(app) = val.get("AppName").and_then(|v| v.as_str())
        {
            return Some(app.to_string());
        }
    }
    None
}

fn load_uninstall_titles_by_dir() -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

        for (hive, sub) in [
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
        ] {
            let Ok(parent) = RegKey::predef(hive).open_subkey(sub) else {
                continue;
            };
            for key_name in parent.enum_keys().flatten() {
                let Ok(sk) = parent.open_subkey(&key_name) else {
                    continue;
                };
                let name = sk.get_value::<String, _>("DisplayName").unwrap_or_default();
                let loc = sk
                    .get_value::<String, _>("InstallLocation")
                    .unwrap_or_default();
                let norm = loc
                    .trim()
                    .trim_matches('"')
                    .trim_end_matches('\\')
                    .to_lowercase();
                if !name.is_empty() && !norm.is_empty() {
                    map.entry(norm).or_insert(name);
                }
            }
        }
    }
    map
}
