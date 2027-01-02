use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::storage::{fnv1a_hex, now_epoch};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn parse_gaming_root(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() < 10 {
        return None;
    }
    // RGBX header followed by UTF-16LE relative path
    let start = if &bytes[0..4] == b"RGBX" { 8 } else { 0 };
    let u16s: Vec<u16> = bytes[start..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&v| v != 0)
        .collect();
    let rel = String::from_utf16_lossy(&u16s).trim().to_string();
    if rel.is_empty() {
        None
    } else {
        Some(rel.trim_matches('\\').to_string())
    }
}

pub(crate) fn attr_value(xml: &str, tag_start_needle: &str, attr_name: &str) -> Option<String> {
    // Strip XML comments so commented-out tags never match
    let mut cleaned = String::with_capacity(xml.len());
    let mut rest_xml = xml;
    while let Some(cstart) = rest_xml.find("<!--") {
        cleaned.push_str(&rest_xml[..cstart]);
        if let Some(cend) = rest_xml[cstart + 4..].find("-->") {
            rest_xml = &rest_xml[cstart + 4 + cend + 3..];
        } else {
            rest_xml = "";
            break;
        }
    }
    cleaned.push_str(rest_xml);

    // Search with strict tag-name boundary so "<Executable" never matches "<ExecutableList>"
    let mut search_from = 0usize;
    let dq = format!("{attr_name}=\"");
    let sq = format!("{attr_name}='");
    while let Some(rel) = cleaned[search_from..].find(tag_start_needle) {
        let tag_pos = search_from + rel;
        let after_tag = tag_pos + tag_start_needle.len();
        let next_b = cleaned.as_bytes().get(after_tag).copied();
        let is_boundary = matches!(
            next_b,
            Some(b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>')
        );
        if !is_boundary {
            search_from = after_tag;
            continue;
        }
        let rest = &cleaned[tag_pos..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        let tag_text = &rest[..tag_end];
        let find_attr = |needle: &str| -> Option<usize> {
            let mut off = 0usize;
            while let Some(ar) = tag_text[off..].find(needle) {
                let p = off + ar;
                let prev = p.checked_sub(1).and_then(|idx| tag_text.as_bytes().get(idx)).copied();
                if matches!(prev, Some(b' ' | b'\t' | b'\r' | b'\n')) {
                    return Some(p + needle.len());
                }
                off = p + 1;
            }
            None
        };
        let found = if let Some(start) = find_attr(&dq) {
            Some((start, '"'))
        } else {
            find_attr(&sq).map(|start| (start, '\''))
        };
        if let Some((val_start, quote_ch)) = found
            && let Some(end_rel) = tag_text[val_start..].find(quote_ch)
        {
            let val = tag_text[val_start..val_start + end_rel].trim();
            if !val.is_empty() {
                return Some(
                    val.replace("&amp;", "&")
                        .replace("&apos;", "'")
                        .replace("&#39;", "'")
                        .replace("&quot;", "\"")
                        .replace("&lt;", "<")
                        .replace("&gt;", ">"),
                );
            }
        }
        search_from = tag_pos + tag_end + 1;
    }
    None
}

fn load_appx_pfn_map() -> HashMap<String, String> {
    let mut map = HashMap::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        let sub = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
        if let Ok(parent) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(sub) {
            for key_name in parent.enum_keys().flatten() {
                // Key name format: <IdentityName>_<Version>_<Arch>_<ResourceId>_<PublisherId>
                let parts: Vec<&str> = key_name.split('_').collect();
                if parts.len() >= 5 {
                    let identity = parts[0].to_lowercase();
                    let publisher = parts[parts.len() - 1];
                    let pfn = format!("{}_{}", parts[0], publisher);
                    map.insert(identity, pfn);
                }
            }
        }
    }
    map
}

pub fn scan_xbox(drives: &[DriveInfo]) -> (Vec<GameEntry>, Vec<PathBuf>) {
    let mut games = Vec::new();
    let mut owned_dirs = Vec::new();
    let mut seen = HashSet::new();
    let now = now_epoch();
    let pfn_map = load_appx_pfn_map();

    for drive in drives {
        let root_path = PathBuf::from(&drive.root);
        let mut game_roots = vec![root_path.join("XboxGames"), root_path.join("Xbox Games")];

        let gr_file = root_path.join(".GamingRoot");
        if gr_file.exists()
            && let Some(rel) = parse_gaming_root(&gr_file)
        {
            game_roots.push(root_path.join(rel));
        }

        let mod_apps = root_path
            .join("Program Files")
            .join("ModifiableWindowsApps");
        if mod_apps.exists() {
            game_roots.push(mod_apps);
        }

        for groot in game_roots {
            if !groot.is_dir() {
                continue;
            }
            let Ok(rd) = fs::read_dir(&groot) else {
                continue;
            };
            for entry in rd.flatten() {
                let game_dir = entry.path();
                if !game_dir.is_dir() {
                    continue;
                }
                let content_dir = if game_dir.join("Content").is_dir() {
                    game_dir.join("Content")
                } else {
                    game_dir.clone()
                };
                let cfg_path = content_dir.join("MicrosoftGame.Config");
                if !cfg_path.exists() {
                    continue;
                }
                let Ok(xml) = fs::read_to_string(&cfg_path) else {
                    continue;
                };
                let identity = attr_value(&xml, "<Identity", "Name").unwrap_or_default();
                let mut title =
                    attr_value(&xml, "<ShellVisuals", "DefaultDisplayName").unwrap_or_default();
                if title.is_empty() || title.starts_with("ms-resource:") {
                    title = game_dir
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Xbox Game")
                        .to_string();
                }
                let exe_name = attr_value(&xml, "<Executable", "Name");
                let exe_id =
                    attr_value(&xml, "<Executable", "Id").unwrap_or_else(|| "Game".to_string());
                let splash = attr_value(&xml, "<ShellVisuals", "SplashScreenImage")
                    .map(|s| content_dir.join(s))
                    .filter(|p| p.exists())
                    .map(|p| p.to_string_lossy().to_string());
                let square = attr_value(&xml, "<ShellVisuals", "Square150x150Logo")
                    .or_else(|| attr_value(&xml, "<ShellVisuals", "Square44x44Logo"))
                    .map(|s| content_dir.join(s))
                    .filter(|p| p.exists())
                    .map(|p| p.to_string_lossy().to_string());

                let norm = game_dir.to_string_lossy().to_lowercase();
                if !seen.insert(norm.clone()) {
                    continue;
                }

                let exe_path = exe_name
                    .as_deref()
                    .map(|e| content_dir.join(e))
                    .filter(|p| p.exists());
                let helper = content_dir.join("gamelaunchhelper.exe");

                let launch = if let Some(pfn) = pfn_map.get(&identity.to_lowercase()) {
                    LaunchAction::ShellApp {
                        aumid: format!("{pfn}!{exe_id}"),
                    }
                } else if helper.exists() {
                    LaunchAction::Executable {
                        path: helper.to_string_lossy().to_string(),
                        args: Vec::new(),
                        cwd: Some(content_dir.to_string_lossy().to_string()),
                    }
                } else if let Some(ref e) = exe_path {
                    LaunchAction::Executable {
                        path: e.to_string_lossy().to_string(),
                        args: Vec::new(),
                        cwd: Some(content_dir.to_string_lossy().to_string()),
                    }
                } else {
                    continue;
                };

                owned_dirs.push(game_dir.clone());
                games.push(GameEntry {
                    id: format!("xbox_{}", fnv1a_hex(&norm)),
                    sort_title: GameEntry::normalized_sort_title(&title),
                    title,
                    source: GameSource::Xbox,
                    source_id: (!identity.is_empty()).then_some(identity),
                    install_dir: Some(game_dir.to_string_lossy().to_string()),
                    exe_path: exe_path.map(|p| p.to_string_lossy().to_string()),
                    drive: drive_letter_of(&game_dir),
                    // Keep square logos in icon_path only so portrait cards center them cleanly
                    cover_path: None,
                    hero_path: splash,
                    icon_path: square,
                    launch,
                    added_epoch: now,
                    confidence: 94,
                    detection_reason: "Xbox / MicrosoftGame.Config".to_string(),
                    ..Default::default()
                });
            }
        }
    }

    (games, owned_dirs)
}
