use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::storage::{fnv1a_hex, now_epoch};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn scan_ea(drives: &[DriveInfo], excluded_drives: &[String]) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen = HashSet::new();
    let now = now_epoch();

    let mut candidate_dirs = Vec::new();

    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_LOCAL_MACHINE;

        for sub in [
            r"SOFTWARE\EA Games",
            r"SOFTWARE\WOW6432Node\EA Games",
            r"SOFTWARE\Origin Games",
            r"SOFTWARE\WOW6432Node\Origin Games",
        ] {
            let Ok(parent) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(sub) else {
                continue;
            };
            for key_name in parent.enum_keys().flatten() {
                let Ok(subkey) = parent.open_subkey(&key_name) else {
                    continue;
                };
                if let Ok(dir) = subkey.get_value::<String, _>("Install Dir") {
                    candidate_dirs.push(PathBuf::from(dir));
                }
            }
        }
    }

    for drive in drives {
        for rel in ["EA Games", "Origin Games", "Games\\EA Games", "Games\\EA"] {
            let root = PathBuf::from(&drive.root).join(rel);
            let Ok(rd) = fs::read_dir(&root) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    candidate_dirs.push(p);
                }
            }
        }
    }

    for dir in candidate_dirs {
        let norm = dir.to_string_lossy().trim_end_matches('\\').to_lowercase();
        if !dir.exists()
            || crate::scanner::drives::is_excluded_drive(&drive_letter_of(&dir), excluded_drives)
            || !seen.insert(norm.clone())
        {
            continue;
        }
        let xml_path = dir.join("__Installer").join("installerdata.xml");
        let (title, exe_rel, content_id) = if xml_path.exists() {
            parse_ea_installer_xml(&xml_path)
        } else {
            (None, None, None)
        };
        let title = title.unwrap_or_else(|| {
            dir.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("EA Game")
                .to_string()
        });
        let exe_path = exe_rel
            .map(|rel| resolve_ea_exe(&dir, &rel))
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().to_string());

        let launch = if let Some(ref cid) = content_id {
            LaunchAction::Uri {
                uri: format!("origin2://game/launch?offerIds={cid}"),
            }
        } else if let Some(ref exe) = exe_path {
            LaunchAction::Executable {
                path: exe.clone(),
                args: Vec::new(),
                cwd: Some(dir.to_string_lossy().to_string()),
            }
        } else {
            continue;
        };

        owned_dirs.push(dir.clone());
        games.push(GameEntry {
            id: format!("ea_{}", fnv1a_hex(&norm)),
            sort_title: GameEntry::normalized_sort_title(&title),
            title,
            source: GameSource::Ea,
            source_id: content_id,
            install_dir: Some(dir.to_string_lossy().to_string()),
            exe_path,
            drive: drive_letter_of(&dir),
            launch,
            added_epoch: now,
            confidence: 92,
            detection_reason: "EA App / installerdata.xml".to_string(),
            ..Default::default()
        });
    }

    (games, owned_dirs)
}

fn resolve_ea_exe(dir: &Path, raw: &str) -> PathBuf {
    let cleaned = raw
        .trim()
        .replace("[HKEY_LOCAL_MACHINE\\SOFTWARE\\EA Games\\", "")
        .replace('/', "\\");
    if let Some(idx) = cleaned.find(']') {
        let after = cleaned[idx + 1..].trim_start_matches('\\');
        return dir.join(after);
    }
    dir.join(cleaned.trim_start_matches('\\'))
}

fn parse_ea_installer_xml(path: &Path) -> (Option<String>, Option<String>, Option<String>) {
    let Ok(raw) = fs::read_to_string(path) else {
        return (None, None, None);
    };
    let title = extract_xml_tag(&raw, "gameTitle")
        .or_else(|| extract_xml_tag(&raw, "gameTitle locale=\"en_US\""))
        .or_else(|| extract_xml_tag(&raw, "gameTitle locale=\"en_GB\""));
    let exe = extract_xml_tag(&raw, "filePath");
    let content_id = extract_xml_tag(&raw, "contentID");
    (title, exe, content_id)
}

pub fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let tag_name = tag.split_whitespace().next().unwrap_or(tag);
    let close = format!("</{tag_name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    let val = xml[start..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(
            val.replace("&amp;", "&")
                .replace("&apos;", "'")
                .replace("&#39;", "'")
                .replace("&#x27;", "'")
                .replace("&quot;", "\"")
                .replace("&lt;", "<")
                .replace("&gt;", ">"),
        )
    }
}
