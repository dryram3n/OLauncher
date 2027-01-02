use crate::models::{GameEntry, GameSource};
use std::collections::{HashMap, HashSet};

pub fn canonical_title(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn is_shared_host_exe(exe_lower: &str) -> bool {
    let fname = exe_lower.rsplit(['\\', '/']).next().unwrap_or(exe_lower);
    matches!(
        fname,
        "riotclientservices.exe"
            | "prismlauncher.exe"
            | "steam.exe"
            | "epicgameslauncher.exe"
            | "launcher_epic.exe"
            | "hyp.exe"
            | "eadesktop.exe"
            | "upc.exe"
            | "ubisoftconnect.exe"
            | "galaxyclient.exe"
            | "battle.net.exe"
            | "scummvm.exe"
            | "dosbox.exe"
            | "retroarch.exe"
            | "explorer.exe"
    )
}

#[cfg(test)]
pub fn dedup_and_merge(previous: &[GameEntry], discovered: Vec<GameEntry>) -> Vec<GameEntry> {
    dedup_and_merge_with_offline(previous, discovered, &HashSet::new())
}

/// Deduplicates discovered entries by priority and preserves user metadata across rescans.
/// Any previous game whose drive is in `offline_or_excluded_drives` is retained with
/// `installed = false` instead of being silently deleted.
pub fn dedup_and_merge_with_offline(
    previous: &[GameEntry],
    discovered: Vec<GameEntry>,
    offline_or_excluded_drives: &HashSet<String>,
) -> Vec<GameEntry> {
    let mut prev_by_id: HashMap<String, &GameEntry> = HashMap::new();
    let mut prev_by_dir: HashMap<String, &GameEntry> = HashMap::new();

    for g in previous {
        prev_by_id.insert(g.id.clone(), g);
        // Never index Emulator ROMs by parent dir (multiple ROMs share one folder)
        if g.source != GameSource::Emulator
            && let Some(ref d) = g.install_dir
        {
            let norm = d.replace('/', "\\").trim_end_matches('\\').to_lowercase();
            prev_by_dir.insert(norm, g);
        }
    }

    // Sort discovered so highest-priority sources win deduplication deterministically
    let mut sorted = discovered;
    sorted.sort_by(|a, b| {
        b.source
            .priority()
            .cmp(&a.source.priority())
            .then_with(|| b.confidence.cmp(&a.confidence))
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut result: Vec<GameEntry> = Vec::new();
    let mut seen_ids: HashMap<String, usize> = HashMap::new();
    let mut seen_dirs: HashMap<String, usize> = HashMap::new();
    let mut seen_exe: HashMap<String, usize> = HashMap::new();
    let mut seen_launcher_title: HashMap<(String, String), usize> = HashMap::new();

    // Always retain user-added Custom entries even if scanner didn't rediscover them
    for g in previous {
        if g.source == GameSource::Custom {
            let idx = result.len();
            seen_ids.insert(g.id.clone(), idx);
            if let Some(ref d) = g.install_dir {
                seen_dirs.insert(d.trim_end_matches('\\').to_lowercase(), idx);
            }
            if let Some(ref e) = g.exe_path {
                let lower = e.to_lowercase();
                if !is_shared_host_exe(&lower) {
                    seen_exe.insert(lower, idx);
                }
            }
            result.push(g.clone());
        }
    }

    for mut entry in sorted {
        entry.installed = true;
        let dir_key = if entry.source == GameSource::Emulator {
            None
        } else {
            entry
                .install_dir
                .as_deref()
                .map(|d| d.replace('/', "\\").trim_end_matches('\\').to_lowercase())
                .filter(|s| !s.is_empty())
        };
        let exe_key = entry
            .exe_path
            .as_deref()
            .map(|e| e.to_lowercase())
            .filter(|s| !s.is_empty() && !is_shared_host_exe(s));
        let title_key = (canonical_title(&entry.title), entry.drive.clone());

        // Only match by exe_key for game-specific binaries (never shared launcher hosts or emulators)
        let allow_exe_dedup = matches!(
            entry.source,
            GameSource::Standalone | GameSource::Custom | GameSource::Itch | GameSource::Amazon
        );

        let existing_idx = seen_ids
            .get(&entry.id)
            .copied()
            .or_else(|| dir_key.as_ref().and_then(|d| seen_dirs.get(d).copied()))
            .or_else(|| {
                if allow_exe_dedup {
                    exe_key.as_ref().and_then(|e| seen_exe.get(e).copied())
                } else {
                    None
                }
            })
            .or_else(|| {
                // Only collapse a Standalone entry into a higher-priority launcher entry by title;
                // never merge two distinct Standalone folders with different install_dirs!
                if entry.source == GameSource::Standalone {
                    seen_launcher_title.get(&title_key).copied()
                } else {
                    None
                }
            });

        if let Some(idx) = existing_idx {
            let dst = &mut result[idx];
            if dst.size_bytes == 0 && entry.size_bytes > 0 {
                dst.size_bytes = entry.size_bytes;
            }
            if dst.cover_path.is_none() && entry.cover_path.is_some() {
                dst.cover_path = entry.cover_path.take();
            }
            if dst.hero_path.is_none() && entry.hero_path.is_some() {
                dst.hero_path = entry.hero_path.take();
            }
            if dst.icon_path.is_none() && entry.icon_path.is_some() {
                dst.icon_path = entry.icon_path.take();
            }
            if dst.logo_path.is_none() && entry.logo_path.is_some() {
                dst.logo_path = entry.logo_path.take();
            }
            if dst.exe_path.is_none() && entry.exe_path.is_some() {
                dst.exe_path = entry.exe_path.take();
            }
            if dst.last_played_epoch < entry.last_played_epoch {
                dst.last_played_epoch = entry.last_played_epoch;
            }
            continue;
        }

        // Preserve user metadata from previous library snapshot
        let prev_match = prev_by_id
            .get(&entry.id)
            .copied()
            .or_else(|| dir_key.as_ref().and_then(|d| prev_by_dir.get(d).copied()));

        if let Some(prev) = prev_match {
            entry.favorite = prev.favorite;
            entry.hidden = prev.hidden;
            entry.pinned = prev.pinned;
            entry.tags = prev.tags.clone();
            entry.collections = prev.collections.clone();
            entry.playtime_secs = prev.playtime_secs;
            entry.launch_count = prev.launch_count;
            entry.last_played_epoch = entry.last_played_epoch.max(prev.last_played_epoch);
            entry.added_epoch = if prev.added_epoch > 0 {
                prev.added_epoch
            } else {
                entry.added_epoch
            };
            entry.custom_args = prev.custom_args.clone();
            entry.custom_cwd = prev.custom_cwd.clone();
            entry.launch_variants = prev.launch_variants.clone();
            entry.active_variant = prev
                .active_variant
                .filter(|&idx| idx < entry.launch_variants.len());
            entry.notes = prev.notes.clone();
            if prev.user_modified {
                entry.title = prev.title.clone();
                entry.sort_title = prev.sort_title.clone();
                entry.user_modified = true;
            }
            if let Some(ref c) = prev.cover_path
                && std::path::Path::new(c).exists()
            {
                entry.cover_path = Some(c.clone());
            }
            if let Some(ref h) = prev.hero_path
                && std::path::Path::new(h).exists()
            {
                entry.hero_path = Some(h.clone());
            }
            if let Some(ref i) = prev.icon_path
                && std::path::Path::new(i).exists()
            {
                entry.icon_path = Some(i.clone());
            }
            if let Some(ref l) = prev.logo_path
                && std::path::Path::new(l).exists()
            {
                entry.logo_path = Some(l.clone());
            }
        }

        let idx = result.len();
        seen_ids.insert(entry.id.clone(), idx);
        if let Some(d) = dir_key {
            seen_dirs.insert(d, idx);
        }
        if let Some(e) = exe_key
            && allow_exe_dedup
        {
            seen_exe.insert(e, idx);
        }
        if !title_key.0.is_empty()
            && !matches!(
                entry.source,
                GameSource::Standalone | GameSource::Emulator | GameSource::Minecraft
            )
        {
            seen_launcher_title.insert(title_key, idx);
        }
        result.push(entry);
    }

    // Retain games living on currently unplugged or excluded drives, marked offline
    for prev in previous {
        if prev.source == GameSource::Custom || seen_ids.contains_key(&prev.id) {
            continue;
        }
        let drive_upper = prev.drive.to_ascii_uppercase();
        if !drive_upper.is_empty() && offline_or_excluded_drives.contains(&drive_upper) {
            let mut kept = prev.clone();
            kept.installed = false;
            seen_ids.insert(kept.id.clone(), result.len());
            result.push(kept);
        }
    }

    result.sort_by(|a, b| a.sort_title.cmp(&b.sort_title).then_with(|| a.id.cmp(&b.id)));
    result
}
