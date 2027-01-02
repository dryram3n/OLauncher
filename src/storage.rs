use crate::models::{AppConfig, LibraryData, ThemeConfig};
use directories::ProjectDirs;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct StoragePaths {
    pub root: PathBuf,
    pub config_file: PathBuf,
    pub library_file: PathBuf,
    pub profile_file: PathBuf,
    pub game_info_cache_file: PathBuf,
    pub art_cache_dir: PathBuf,
    pub themes_dir: PathBuf,
}

impl StoragePaths {
    pub fn resolve() -> Self {
        let root = if let Ok(appdata) = std::env::var("APPDATA")
            && !appdata.trim().is_empty()
        {
            PathBuf::from(appdata).join("OLauncher")
        } else if let Some(dirs) = ProjectDirs::from("com", "OLauncher", "OLauncher") {
            dirs.config_dir().to_path_buf()
        } else {
            PathBuf::from(".").join(".olauncher")
        };

        let art_cache_dir = root.join("artwork");
        let themes_dir = root.join("themes");

        let _ = fs::create_dir_all(&root);
        let _ = fs::create_dir_all(&art_cache_dir);
        let _ = fs::create_dir_all(&themes_dir);

        Self {
            config_file: root.join("config.json"),
            library_file: root.join("library.json"),
            profile_file: root.join("profile.json"),
            game_info_cache_file: root.join("game_info_cache.json"),
            art_cache_dir,
            themes_dir,
            root,
        }
    }

    pub fn load_profile(&self) -> crate::progression::ProfileState {
        read_json_with_backup(&self.profile_file).unwrap_or_default()
    }

    pub fn save_profile(&self, profile: &crate::progression::ProfileState) -> Result<(), String> {
        write_json_atomic(&self.profile_file, profile)
    }

    pub fn load_config(&self) -> AppConfig {
        read_json_with_backup(&self.config_file).unwrap_or_default()
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<(), String> {
        write_json_atomic(&self.config_file, config)
    }

    pub fn load_library(&self) -> LibraryData {
        read_json_with_backup(&self.library_file).unwrap_or_default()
    }

    pub fn save_library(&self, library: &LibraryData) -> Result<(), String> {
        write_json_atomic(&self.library_file, library)
    }

    pub fn save_theme_file(&self, name: &str, theme: &ThemeConfig) -> Result<PathBuf, String> {
        let safe = sanitize_filename(name);
        let path = self.themes_dir.join(format!("{safe}.json"));
        write_json_atomic(&path, theme)?;
        Ok(path)
    }

    pub fn list_custom_themes(&self) -> Vec<(String, ThemeConfig)> {
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir(&self.themes_dir) else {
            return out;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                && let Some(theme) = read_json::<ThemeConfig>(&path)
            {
                let name = if !theme.preset_name.trim().is_empty() {
                    theme.preset_name.clone()
                } else {
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Custom")
                        .to_string()
                };
                out.push((name, theme));
            }
        }
        out.sort_by_key(|a| a.0.to_lowercase());
        out
    }

    pub fn art_cache_size_bytes(&self) -> u64 {
        let Ok(entries) = fs::read_dir(&self.art_cache_dir) else {
            return 0;
        };
        entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|ft| ft.is_file()))
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum()
    }

    pub fn clear_art_cache(&self) -> Result<usize, String> {
        let mut removed = 0usize;
        let Ok(entries) = fs::read_dir(&self.art_cache_dir) else {
            return Ok(0);
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|ft| ft.is_file()) && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Like `read_json`, but if the file exists and contains invalid JSON, backs it up to
/// `*.corrupt.<epoch>.bak` before returning `None` so subsequent saves never silently destroy user data.
pub fn read_json_with_backup<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return None,
    };
    match serde_json::from_str(&raw) {
        Ok(val) => Some(val),
        Err(_) => {
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("data.json");
            let backup = path.with_file_name(format!("{fname}.corrupt.{}.bak", now_epoch()));
            let _ = fs::copy(path, backup);
            None
        }
    }
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating dir: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(value).map_err(|e| format!("Failed serializing JSON: {e}"))?;
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("data.json");
    let tmp = path.with_file_name(format!(".{fname}.{pid}.{seq}.tmp"));
    let write_res = (|| -> Result<(), String> {
        let mut f = File::create(&tmp).map_err(|e| format!("Failed creating temp file: {e}"))?;
        f.write_all(json.as_bytes())
            .map_err(|e| format!("Failed writing temp file: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("Failed syncing temp file: {e}"))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    // Retry transient Windows AV / indexer / OneDrive locks briefly before failing.
    let mut last_err = None;
    for attempt in 0..4 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 3 {
                    std::thread::sleep(std::time::Duration::from_millis(20 * (attempt + 1) as u64));
                }
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(format!(
        "Failed replacing '{}': {}",
        path.display(),
        last_err.map(|e| e.to_string()).unwrap_or_default()
    ))
}

pub fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn sanitize_filename(name: &str) -> String {
    let mut had_replaced = false;
    let mapped: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                had_replaced = true;
                '_'
            }
        })
        .collect();
    let mut trimmed = mapped.trim().trim_end_matches(['.', ' ']).replace(' ', "_");
    if trimmed.len() > 80 {
        trimmed.truncate(80);
        trimmed = trimmed.trim_end_matches(['.', '_']).to_string();
    }
    if trimmed.is_empty() || trimmed.chars().all(|c| c == '_' || c == '-') {
        return if name.trim().is_empty() {
            "untitled".to_string()
        } else {
            format!("item_{}", &fnv1a_hex(name)[..8])
        };
    }
    let upper_orig = name.trim().to_ascii_uppercase();
    let orig_stem = upper_orig.split('.').next().unwrap_or(&upper_orig);
    let upper = trimmed.to_ascii_uppercase();
    let base_stem = upper.split('.').next().unwrap_or(&upper);
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if RESERVED.contains(&base_stem) || RESERVED.contains(&orig_stem) {
        trimmed = format!("_{trimmed}");
    }
    if had_replaced && !name.is_ascii() {
        format!("{trimmed}_{}", &fnv1a_hex(name)[..6])
    } else {
        trimmed
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(windows)]
pub fn process_memory_mb() -> f64 {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 {
            return counters.WorkingSetSize as f64 / (1024.0 * 1024.0);
        }
    }
    0.0
}

#[cfg(not(windows))]
pub fn process_memory_mb() -> f64 {
    0.0
}
