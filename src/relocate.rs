use crate::cleanup::is_safe_to_delete;
use crate::models::{DriveInfo, GameEntry, GameSource, LaunchAction};
use crate::scanner::drives::drive_letter_of;
use crate::storage::now_epoch;
use crossbeam_channel::{Receiver, Sender, unbounded};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

/// Games larger than 35 GB that have not been launched in 90+ days (or never launched).
pub const DUST_MIN_BYTES: u64 = 35 * 1024 * 1024 * 1024;
pub const DUST_IDLE_SECS: u64 = 90 * 86_400;

#[derive(Debug, Clone)]
pub struct DriveBreakdown {
    pub drive: DriveInfo,
    pub game_count: usize,
    pub tracked_game_bytes: u64,
    pub by_source: Vec<(GameSource, usize, u64)>,
}

#[derive(Debug, Clone)]
pub struct DustCollector {
    pub game_id: String,
    pub title: String,
    pub drive: String,
    pub size_bytes: u64,
    pub days_since_played: Option<u64>,
    pub source: GameSource,
}

#[derive(Debug, Clone, Default)]
pub struct DriveRadarSnapshot {
    pub drives: Vec<DriveBreakdown>,
    pub dust_collectors: Vec<DustCollector>,
    pub total_tracked_bytes: u64,
    pub dust_reclaimable_bytes: u64,
}

pub fn build_drive_radar(drives: &[DriveInfo], games: &[GameEntry]) -> DriveRadarSnapshot {
    let now = now_epoch();
    let mut snap = DriveRadarSnapshot::default();

    for d in drives {
        let mut count = 0usize;
        let mut bytes = 0u64;
        let mut src_map: HashMap<GameSource, (usize, u64)> = HashMap::new();

        for g in games {
            if !g.installed || g.hidden {
                continue;
            }
            if g.drive.eq_ignore_ascii_case(&d.letter) {
                count += 1;
                bytes = bytes.saturating_add(g.size_bytes);
                let e = src_map.entry(g.source).or_insert((0, 0));
                e.0 += 1;
                e.1 = e.1.saturating_add(g.size_bytes);
            }
        }

        let mut by_source: Vec<(GameSource, usize, u64)> =
            src_map.into_iter().map(|(s, (c, b))| (s, c, b)).collect();
        by_source.sort_by_key(|a| std::cmp::Reverse(a.2));

        snap.total_tracked_bytes = snap.total_tracked_bytes.saturating_add(bytes);
        snap.drives.push(DriveBreakdown {
            drive: d.clone(),
            game_count: count,
            tracked_game_bytes: bytes,
            by_source,
        });
    }

    for g in games {
        if !g.installed || g.hidden || g.size_bytes < DUST_MIN_BYTES {
            continue;
        }
        let is_dust = if g.last_played_epoch == 0 {
            true
        } else {
            now.saturating_sub(g.last_played_epoch) >= DUST_IDLE_SECS
        };
        if is_dust {
            let days = if g.last_played_epoch == 0 {
                None
            } else {
                Some(now.saturating_sub(g.last_played_epoch) / 86_400)
            };
            snap.dust_reclaimable_bytes = snap.dust_reclaimable_bytes.saturating_add(g.size_bytes);
            snap.dust_collectors.push(DustCollector {
                game_id: g.id.clone(),
                title: g.title.clone(),
                drive: g.drive.clone(),
                size_bytes: g.size_bytes,
                days_since_played: days,
                source: g.source,
            });
        }
    }
    snap.dust_collectors
        .sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    snap
}

#[derive(Debug, Clone)]
pub struct RelocateProgress {
    pub game_id: String,
    pub stage: String,
    pub copied_bytes: u64,
    pub total_bytes: u64,
    pub finished: bool,
    pub ok: bool,
    pub message: String,
    pub new_install_dir: Option<String>,
    pub new_exe_path: Option<String>,
    pub new_drive: Option<String>,
    pub used_junction: bool,
}

pub fn validate_relocate(
    game: &GameEntry,
    target_drive: &DriveInfo,
) -> Result<(PathBuf, PathBuf), String> {
    let src_str = game
        .install_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "This game has no local install directory to relocate.".to_string())?;
    let src = PathBuf::from(src_str);
    if !src.is_dir() {
        return Err("Source install directory does not exist on disk.".to_string());
    }
    if !is_safe_to_delete(&src, Path::new("")) {
        return Err("Refused: source directory is a protected system or root folder.".to_string());
    }
    let src_drive = drive_letter_of(&src);
    if src_drive.eq_ignore_ascii_case(&target_drive.letter) {
        return Err(format!("Game is already on {}.", target_drive.letter));
    }
    let folder_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Could not determine game folder name.".to_string())?;

    let dest_root = PathBuf::from(&target_drive.root).join("OLauncherMoved");
    let dest = dest_root.join(folder_name);
    if dest.exists() {
        return Err(format!(
            "Target folder already exists: {}",
            dest.to_string_lossy()
        ));
    }
    // Ensure target drive has enough free space (game size + 512 MB safety buffer)
    let needed = game.size_bytes.saturating_add(512 * 1024 * 1024);
    if game.size_bytes > 0 && target_drive.free_bytes < needed {
        return Err(format!(
            "Not enough free space on {} (need ~{}, have {}).",
            target_drive.letter,
            format_bytes(needed),
            format_bytes(target_drive.free_bytes)
        ));
    }
    Ok((src, dest))
}

pub fn start_relocate_job(
    game: GameEntry,
    target_drive: DriveInfo,
) -> Result<Receiver<RelocateProgress>, String> {
    let (src, dest) = validate_relocate(&game, &target_drive)?;
    let (tx, rx): (Sender<RelocateProgress>, Receiver<RelocateProgress>) = unbounded();
    let use_junction = game.source != GameSource::Standalone && game.source != GameSource::Custom;

    thread::spawn(move || {
        let send = |p: RelocateProgress| {
            let _ = tx.send(p);
        };

        // 1. Measure exact total size
        send(RelocateProgress {
            game_id: game.id.clone(),
            stage: "Calculating file sizes...".to_string(),
            copied_bytes: 0,
            total_bytes: game.size_bytes,
            finished: false,
            ok: false,
            message: String::new(),
            new_install_dir: None,
            new_exe_path: None,
            new_drive: None,
            used_junction: use_junction,
        });

        let mut files: Vec<(PathBuf, PathBuf, u64)> = Vec::new();
        let mut total_bytes = 0u64;
        for entry in walkdir::WalkDir::new(&src)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.file_type().is_file() {
                let p = entry.path().to_path_buf();
                if let Ok(rel) = p.strip_prefix(&src) {
                    let target = dest.join(rel);
                    let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    total_bytes = total_bytes.saturating_add(sz);
                    files.push((p, target, sz));
                }
            }
        }

        if let Err(e) = fs::create_dir_all(&dest) {
            send(fail_prog(
                &game.id,
                format!("Failed creating target folder: {e}"),
            ));
            return;
        }

        // 2. Copy all files with live progress
        let mut copied = 0u64;
        let mut last_report = std::time::Instant::now();
        for (from, to, sz) in &files {
            if let Some(parent) = to.parent()
                && let Err(e) = fs::create_dir_all(parent)
            {
                let _ = fs::remove_dir_all(&dest);
                send(fail_prog(
                    &game.id,
                    format!("Failed creating subfolder: {e}"),
                ));
                return;
            }
            if let Err(e) = fs::copy(from, to) {
                let _ = fs::remove_dir_all(&dest);
                send(fail_prog(
                    &game.id,
                    format!(
                        "Copy failed on {}: {e}",
                        from.file_name().and_then(|n| n.to_str()).unwrap_or("file")
                    ),
                ));
                return;
            }
            copied = copied.saturating_add(*sz);
            if last_report.elapsed().as_millis() >= 120 {
                last_report = std::time::Instant::now();
                send(RelocateProgress {
                    game_id: game.id.clone(),
                    stage: format!("Copying to {}...", target_drive.letter),
                    copied_bytes: copied,
                    total_bytes,
                    finished: false,
                    ok: false,
                    message: String::new(),
                    new_install_dir: None,
                    new_exe_path: None,
                    new_drive: None,
                    used_junction: use_junction,
                });
            }
        }

        // 3. Swap original folder safely (backup rename -> optional NTFS junction -> remove backup)
        send(RelocateProgress {
            game_id: game.id.clone(),
            stage: if use_junction {
                "Creating NTFS junction for parent launcher...".to_string()
            } else {
                "Finalizing relocated folder...".to_string()
            },
            copied_bytes: copied,
            total_bytes,
            finished: false,
            ok: false,
            message: String::new(),
            new_install_dir: None,
            new_exe_path: None,
            new_drive: None,
            used_junction: use_junction,
        });

        let backup = src.with_file_name(format!(
            "{}.olauncher_relocate_bak",
            src.file_name().and_then(|n| n.to_str()).unwrap_or("game")
        ));
        if let Err(e) = fs::rename(&src, &backup) {
            let _ = fs::remove_dir_all(&dest);
            send(fail_prog(
                &game.id,
                format!("Could not lock original folder (is the game or launcher open?): {e}"),
            ));
            return;
        }

        if use_junction && let Err(e) = create_ntfs_junction(&src, &dest) {
            // Roll back cleanly
            let _ = fs::rename(&backup, &src);
            let _ = fs::remove_dir_all(&dest);
            send(fail_prog(
                &game.id,
                format!("Junction failed (rolled back): {e}"),
            ));
            return;
        }

        // Cleanup backup directory
        let _ = fs::remove_dir_all(&backup);

        // Compute updated exe_path for standalone games
        let new_exe = if !use_junction {
            game.exe_path.as_deref().and_then(|ep| {
                Path::new(ep)
                    .strip_prefix(&src)
                    .ok()
                    .map(|rel| dest.join(rel).to_string_lossy().to_string())
            })
        } else {
            game.exe_path.clone()
        };

        let final_dir = if use_junction {
            src.to_string_lossy().to_string()
        } else {
            dest.to_string_lossy().to_string()
        };

        let msg = if use_junction {
            format!(
                "Moved {} to {} with NTFS junction (launcher stays intact).",
                game.title,
                dest.to_string_lossy()
            )
        } else {
            format!("Moved {} to {}.", game.title, dest.to_string_lossy())
        };

        send(RelocateProgress {
            game_id: game.id.clone(),
            stage: "Complete".to_string(),
            copied_bytes: total_bytes,
            total_bytes,
            finished: true,
            ok: true,
            message: msg,
            new_install_dir: Some(final_dir),
            new_exe_path: new_exe,
            new_drive: Some(target_drive.letter.clone()),
            used_junction: use_junction,
        });
    });

    Ok(rx)
}

pub fn apply_relocate_to_game(game: &mut GameEntry, prog: &RelocateProgress) {
    if !prog.ok {
        return;
    }
    if let Some(ref drv) = prog.new_drive {
        game.drive = drv.clone();
    }
    if !prog.used_junction {
        if let Some(ref new_dir) = prog.new_install_dir {
            game.install_dir = Some(new_dir.clone());
        }
        if let Some(ref new_exe) = prog.new_exe_path {
            game.exe_path = Some(new_exe.clone());
            if let LaunchAction::Executable { path, cwd, .. } = &mut game.launch {
                *path = new_exe.clone();
                if let Some(ref new_dir) = prog.new_install_dir {
                    *cwd = Some(new_dir.clone());
                }
            }
        }
    }
}

fn fail_prog(game_id: &str, msg: String) -> RelocateProgress {
    RelocateProgress {
        game_id: game_id.to_string(),
        stage: "Failed".to_string(),
        copied_bytes: 0,
        total_bytes: 0,
        finished: true,
        ok: false,
        message: msg,
        new_install_dir: None,
        new_exe_path: None,
        new_drive: None,
        used_junction: false,
    }
}

fn create_ntfs_junction(link_path: &Path, target_path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &link_path.to_string_lossy(),
                &target_path.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed spawning mklink: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if err.is_empty() {
                "mklink /J returned non-zero status".to_string()
            } else {
                err
            })
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (link_path, target_path);
        Err("NTFS junctions are only supported on Windows.".to_string())
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= GB {
        format!("{:.1} GB", bytes as f64 / GB)
    } else if bytes as f64 >= MB {
        format!("{:.0} MB", bytes as f64 / MB)
    } else {
        format!("{} KB", bytes / 1024)
    }
}
