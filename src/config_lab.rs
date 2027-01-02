//! Safe Game Config / INI Lab with line-preserving INI/CFG patching, binary/UTF-16/1MB guards,
//! verified `.olauncher.bak` backup before writes, diff generation, and 1-click rollback.

use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const MAX_CONFIG_FILE_BYTES: u64 = 1024 * 1024;
pub const MAX_DISCOVERED_CONFIGS: usize = 30;
pub const MAX_DISCOVERY_DEPTH: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFormat {
    IniLike,
    RawText,
}

#[derive(Debug, Clone)]
pub struct DiscoveredConfig {
    pub path: PathBuf,
    pub format: ConfigFormat,
    pub size_bytes: u64,
    pub has_backup: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniEntry {
    pub line_idx: usize,
    pub section: String,
    pub key: String,
    pub value: String,
}

fn is_symlink_or_reparse(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return true;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

pub fn backup_path_for(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "config".to_string());
    name.push_str(".olauncher.bak");
    path.with_file_name(name)
}

pub fn classify_config_format(path: &Path) -> Option<ConfigFormat> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "ini" | "cfg" => Some(ConfigFormat::IniLike),
        "json" | "toml" | "xml" => Some(ConfigFormat::RawText),
        _ => None,
    }
}

pub fn discover_game_configs(game_title: &str, install_dir: Option<&Path>) -> Vec<DiscoveredConfig> {
    let mut roots: Vec<(PathBuf, bool)> = Vec::new();
    if let Some(dir) = install_dir
        && dir.is_dir()
    {
        roots.push((dir.to_path_buf(), false));
    }
    let norm_title: String = game_title
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if norm_title.len() >= 4 {
        for base in [
            std::env::var("LOCALAPPDATA").ok().map(PathBuf::from),
            std::env::var("APPDATA").ok().map(PathBuf::from),
            std::env::var("USERPROFILE")
                .ok()
                .map(|h| PathBuf::from(h).join("Documents").join("My Games")),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(rd) = fs::read_dir(base) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_dir() || is_symlink_or_reparse(&p) {
                        continue;
                    }
                    let nm: String = entry
                        .file_name()
                        .to_string_lossy()
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .map(|c| c.to_ascii_lowercase())
                        .collect();
                    if !nm.is_empty() && (nm == norm_title || nm.contains(&norm_title)) {
                        roots.push((p, true));
                    }
                }
            }
        }
    }

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (root, _) in roots {
        for entry in WalkDir::new(&root)
            .max_depth(MAX_DISCOVERY_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if out.len() >= MAX_DISCOVERED_CONFIGS {
                return out;
            }
            let p = entry.path();
            if !entry.file_type().is_file() || is_symlink_or_reparse(p) {
                continue;
            }
            let Some(fmt) = classify_config_format(p) else {
                continue;
            };
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if size == 0 || size > MAX_CONFIG_FILE_BYTES {
                continue;
            }
            let key = p.to_string_lossy().to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }
            out.push(DiscoveredConfig {
                has_backup: backup_path_for(p).is_file(),
                path: p.to_path_buf(),
                format: fmt,
                size_bytes: size,
            });
        }
    }
    out
}

/// Safely read a UTF-8 config file, rejecting symlinks, files > 1 MB, binary NUL bytes, and UTF-16 BOM.
pub fn read_safe_config_text(path: &Path) -> Result<String, String> {
    if is_symlink_or_reparse(path) {
        return Err("Refusing to open a symlink or reparse point.".to_string());
    }
    let meta = fs::metadata(path).map_err(|e| format!("Failed reading metadata: {e}"))?;
    if !meta.is_file() {
        return Err("Selected path is not a regular file.".to_string());
    }
    if meta.len() > MAX_CONFIG_FILE_BYTES {
        return Err("Config file exceeds 1 MB safety limit.".to_string());
    }
    let bytes = fs::read(path).map_err(|e| format!("Failed reading file: {e}"))?;
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return Err("UTF-16 encoded config files are not supported by Config Lab.".to_string());
    }
    if bytes.contains(&0) {
        return Err("Binary file detected (contains NUL bytes).".to_string());
    }
    String::from_utf8(bytes).map_err(|_| "Config file is not valid UTF-8 text.".to_string())
}

/// Parse editable key=value lines from an INI/CFG file without altering formatting.
pub fn parse_ini_entries(text: &str) -> Vec<IniEntry> {
    let mut section = String::new();
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
            section = trimmed[1..trimmed.len() - 1].trim().to_string();
            continue;
        }
        if let Some(eq) = trimmed.find('=') {
            let key = trimmed[..eq].trim().to_string();
            let value = trimmed[eq + 1..].trim().to_string();
            if !key.is_empty() {
                out.push(IniEntry {
                    line_idx: idx,
                    section: section.clone(),
                    key,
                    value,
                });
            }
        }
    }
    out
}

/// Line-preserving INI/CFG patcher: updates ONLY the targeted lines while keeping exact
/// comments, section ordering, blank lines, line endings, and unknown keys untouched!
pub fn patch_ini_lines(original: &str, updates: &[(usize, String)]) -> String {
    let uses_crlf = original.contains("\r\n");
    let nl = if uses_crlf { "\r\n" } else { "\n" };
    let trailing_nl = original.ends_with('\n');
    let mut lines: Vec<String> = original.lines().map(|l| l.to_string()).collect();

    for &(idx, ref new_val) in updates {
        let Some(line) = lines.get_mut(idx) else {
            continue;
        };
        if let Some(eq) = line.find('=') {
            let prefix = &line[..=eq];
            let after = &line[eq + 1..];
            let lead_ws: String = after.chars().take_while(|c| c.is_whitespace()).collect();
            *line = format!("{prefix}{lead_ws}{}", new_val.replace(['\r', '\n'], ""));
        }
    }

    let mut out = lines.join(nl);
    if trailing_nl && !out.is_empty() {
        out.push_str(nl);
    }
    out
}

pub fn simple_line_diff(before: &str, after: &str) -> Vec<(usize, String, String)> {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let max_len = a.len().max(b.len());
    let mut diffs = Vec::new();
    for i in 0..max_len {
        let la = a.get(i).copied().unwrap_or("");
        let lb = b.get(i).copied().unwrap_or("");
        if la != lb {
            diffs.push((i + 1, la.to_string(), lb.to_string()));
        }
    }
    diffs
}

/// Create and verify `.olauncher.bak` BEFORE writing new content atomically.
pub fn write_config_with_backup(path: &Path, new_text: &str) -> Result<(), String> {
    if is_symlink_or_reparse(path) {
        return Err("Refusing to write to a symlink or reparse point.".to_string());
    }
    if new_text.len() as u64 > MAX_CONFIG_FILE_BYTES {
        return Err("Edited config exceeds 1 MB safety limit.".to_string());
    }
    let bak = backup_path_for(path);
    if !bak.is_file() {
        let orig_bytes = fs::read(path).map_err(|e| format!("Failed reading original: {e}"))?;
        fs::write(&bak, &orig_bytes).map_err(|e| format!("Failed creating backup: {e}"))?;
        let verify_len = fs::metadata(&bak)
            .map_err(|e| format!("Failed verifying backup: {e}"))?
            .len();
        if verify_len != orig_bytes.len() as u64 {
            return Err("Backup verification failed; aborting config write.".to_string());
        }
    }
    let tmp = path.with_extension("ol_cfg_tmp");
    fs::write(&tmp, new_text.as_bytes()).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed writing temp config: {e}")
    })?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed replacing config file: {e}")
    })?;
    Ok(())
}

pub fn rollback_config_backup(path: &Path) -> Result<(), String> {
    let bak = backup_path_for(path);
    if !bak.is_file() {
        return Err("No .olauncher.bak backup found for this file.".to_string());
    }
    let bytes = fs::read(&bak).map_err(|e| format!("Failed reading backup: {e}"))?;
    let tmp = path.with_extension("ol_cfg_tmp");
    fs::write(&tmp, &bytes).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed writing rollback temp file: {e}")
    })?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed restoring backup: {e}")
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn ini_patcher_preserves_comments_order_blanks_and_crlf() {
        let orig = "; Top comment\r\n\r\n[Graphics]\r\nResolutionX = 1920\r\n# keep me\r\nUnknownKey=42\r\n";
        let entries = parse_ini_entries(orig);
        assert_eq!(entries.len(), 2);
        let res_idx = entries.iter().find(|e| e.key == "ResolutionX").unwrap().line_idx;
        let patched = patch_ini_lines(orig, &[(res_idx, "2560".to_string())]);
        let expected = "; Top comment\r\n\r\n[Graphics]\r\nResolutionX = 2560\r\n# keep me\r\nUnknownKey=42\r\n";
        assert_eq!(patched, expected);
        assert_eq!(simple_line_diff(orig, &patched).len(), 1);
    }

    #[test]
    fn config_lab_rejects_binary_utf16_and_restores_backup() {
        let td = tempdir().unwrap();
        let bin = td.path().join("bin.ini");
        fs::write(&bin, b"abc\0def").unwrap();
        assert!(read_safe_config_text(&bin).is_err());

        let u16f = td.path().join("u16.ini");
        fs::write(&u16f, b"\xFF\xFEa\x00=\x001\x00").unwrap();
        assert!(read_safe_config_text(&u16f).is_err());

        let cfg = td.path().join("game.ini");
        fs::write(&cfg, "[A]\nX=1\n").unwrap();
        write_config_with_backup(&cfg, "[A]\nX=2\n").unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "[A]\nX=2\n");
        assert!(backup_path_for(&cfg).is_file());
        rollback_config_backup(&cfg).unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "[A]\nX=1\n");
    }
}
