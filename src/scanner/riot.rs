use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::storage::{fnv1a_hex, now_epoch};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

fn riot_display_name(product_id: &str) -> (&'static str, &'static str) {
    match product_id {
        "league_of_legends" => ("League of Legends", "league_of_legends"),
        "valorant" => ("VALORANT", "valorant"),
        "bacon" => ("Legends of Runeterra", "bacon"),
        "lion" => ("2XKO", "lion"),
        _ => ("Riot Game", "live"),
    }
}

pub fn scan_riot(drives: &[DriveInfo]) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen = HashSet::new();
    let now = now_epoch();

    let mut riot_client_exe: Option<PathBuf> = None;
    if let Ok(pd) = std::env::var("ProgramData") {
        let pd_riot = PathBuf::from(&pd).join("Riot Games");
        let installs_json = pd_riot.join("RiotClientInstalls.json");
        if let Ok(raw) = fs::read_to_string(&installs_json)
            && let Ok(val) = serde_json::from_str::<Value>(&raw)
        {
            for key in ["rc_default", "rc_live", "rc_beta"] {
                if let Some(p) = val.get(key).and_then(|v| v.as_str()) {
                    let pb = PathBuf::from(p);
                    if pb.exists() {
                        riot_client_exe = Some(pb);
                        break;
                    }
                }
            }
        }

        let meta_dir = pd_riot.join("Metadata");
        if let Ok(rd) = fs::read_dir(&meta_dir) {
            for entry in rd.flatten() {
                let prod_dir = entry.path();
                if !prod_dir.is_dir() {
                    continue;
                }
                let prod_name = prod_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                let base_id = prod_name.split('.').next().unwrap_or(&prod_name);
                if base_id.is_empty() || base_id == "riot_client" {
                    continue;
                }
                let Ok(inner) = fs::read_dir(&prod_dir) else {
                    continue;
                };
                for file in inner.flatten() {
                    let p = file.path();
                    if !p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.ends_with(".product_settings.yaml"))
                    {
                        continue;
                    }
                    let Ok(yaml) = fs::read_to_string(&p) else {
                        continue;
                    };
                    let install_path = yaml
                        .lines()
                        .find_map(|line| {
                            let t = line.trim();
                            t.strip_prefix("product_install_full_path:")
                                .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_string())
                        })
                        .filter(|s| !s.is_empty());
                    let Some(dir_str) = install_path else {
                        continue;
                    };
                    let dir_path = PathBuf::from(&dir_str);
                    if !dir_path.exists() || !seen.insert(base_id.to_string()) {
                        continue;
                    }
                    let (title, launch_id) = match base_id {
                        "league_of_legends" | "valorant" | "bacon" | "lion" => {
                            riot_display_name(base_id)
                        }
                        _ => continue,
                    };
                    let launch = if let Some(ref rc) = riot_client_exe {
                        LaunchAction::Executable {
                            path: rc.to_string_lossy().to_string(),
                            args: vec![
                                format!("--launch-product={launch_id}"),
                                "--launch-patchline=live".to_string(),
                            ],
                            cwd: rc.parent().map(|d| d.to_string_lossy().to_string()),
                        }
                    } else {
                        LaunchAction::Uri {
                            uri: format!(
                                "riotclient://launch-product={launch_id}&launch-patchline=live"
                            ),
                        }
                    };
                    owned_dirs.push(dir_path.clone());
                    games.push(GameEntry {
                        id: format!("riot_{}", fnv1a_hex(base_id)),
                        sort_title: GameEntry::normalized_sort_title(title),
                        title: title.to_string(),
                        source: GameSource::Riot,
                        source_id: Some(base_id.to_string()),
                        install_dir: Some(dir_str),
                        exe_path: riot_client_exe
                            .as_ref()
                            .map(|p| p.to_string_lossy().to_string()),
                        drive: drive_letter_of(&dir_path),
                        launch,
                        added_epoch: now,
                        confidence: 96,
                        detection_reason: "Riot product settings".to_string(),
                        ..Default::default()
                    });
                }
            }
        }
    }

    // Fallback check for <drive>:\Riot Games\*
    for drive in drives {
        let riot_root = PathBuf::from(&drive.root).join("Riot Games");
        if !riot_root.is_dir() {
            continue;
        }
        for (folder, id, title) in [
            ("VALORANT", "valorant", "VALORANT"),
            (
                "League of Legends",
                "league_of_legends",
                "League of Legends",
            ),
            ("LoR", "bacon", "Legends of Runeterra"),
            ("2XKO", "lion", "2XKO"),
        ] {
            let p = riot_root.join(folder);
            if p.is_dir() && seen.insert(id.to_string()) {
                owned_dirs.push(p.clone());
                let rc = riot_client_exe.clone().unwrap_or_else(|| {
                    riot_root.join("Riot Client").join("RiotClientServices.exe")
                });
                let launch = if rc.exists() {
                    LaunchAction::Executable {
                        path: rc.to_string_lossy().to_string(),
                        args: vec![
                            format!("--launch-product={id}"),
                            "--launch-patchline=live".to_string(),
                        ],
                        cwd: rc.parent().map(|d| d.to_string_lossy().to_string()),
                    }
                } else {
                    LaunchAction::Uri {
                        uri: format!("riotclient://launch-product={id}&launch-patchline=live"),
                    }
                };
                games.push(GameEntry {
                    id: format!("riot_{}", fnv1a_hex(id)),
                    sort_title: GameEntry::normalized_sort_title(title),
                    title: title.to_string(),
                    source: GameSource::Riot,
                    source_id: Some(id.to_string()),
                    install_dir: Some(p.to_string_lossy().to_string()),
                    drive: drive_letter_of(&p),
                    launch,
                    added_epoch: now,
                    confidence: 92,
                    detection_reason: "Riot Games folder".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    (games, owned_dirs)
}
