use crate::models::{GameEntry, GameSource};
use crate::net::get_json;
use crate::progression::{ExternalAchievementItem, ExternalGameAchievements, SourceSyncStatus};
use crate::storage::now_epoch;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

pub struct SyncOutput {
    pub games: Vec<ExternalGameAchievements>,
    pub statuses: Vec<SourceSyncStatus>,
    pub newly_unlocked_delta: usize,
    pub steam_playtime_by_appid: HashMap<String, u64>,
    pub steam_uninstalled_playtime_secs: u64,
    pub steam_owned_count: u32,
    pub resolved_steam_id64: Option<String>,
}

enum AchFetchOutcome {
    Ok(ExternalGameAchievements),
    NoStats,
    PrivateProfile,
    InvalidKey,
    Error(String),
}

/// Detect the most recently signed-in SteamID64 from local Steam `config\loginusers.vdf`.
pub fn detect_local_steam_id64() -> Option<String> {
    let root = find_steam_root()?;
    let path = root.join("config").join("loginusers.vdf");
    let raw = std::fs::read_to_string(&path).ok()?;
    let parsed = crate::scanner::steam::parse_vdf(&raw);
    let users = parsed.get("users")?.as_obj()?;

    let mut fallback = None;
    for (id, entry) in users {
        if id.len() >= 16 && id.chars().all(|c| c.is_ascii_digit()) {
            if fallback.is_none() {
                fallback = Some(id.clone());
            }
            if entry
                .get("mostrecent")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s == "1")
            {
                return Some(id.clone());
            }
        }
    }
    fallback
}

/// Attempt to pull achievements and Steam playtime across launchers.
/// Uses Steam Web API (parallelized) when key + SteamID64/vanity are set, with local schema fallback
/// and honest status reporting for GOG, Epic, Xbox, and RetroArch.
pub fn sync_external_achievements(
    games: &[GameEntry],
    steam_api_key: &str,
    steam_id_input: &str,
    prev: &[ExternalGameAchievements],
) -> SyncOutput {
    let mut out_games: Vec<ExternalGameAchievements> = Vec::new();
    let mut statuses: Vec<SourceSyncStatus> = Vec::new();
    let mut steam_playtime_by_appid: HashMap<String, u64> = HashMap::new();
    let mut steam_uninstalled_playtime_secs = 0u64;
    let mut steam_owned_count = 0u32;
    let mut resolved_steam_id64: Option<String> = None;

    let prev_unlocked: HashMap<&str, usize> = prev
        .iter()
        .map(|g| (g.game_id.as_str(), g.unlocked_count))
        .collect();

    let api_key = steam_api_key.trim().trim_matches('"');
    let raw_id = steam_id_input.trim().trim_matches('"');
    let steam_games: Vec<&GameEntry> = games
        .iter()
        .filter(|g| {
            g.source == GameSource::Steam
                && g.source_id
                    .as_deref()
                    .is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
        })
        .collect();

    let mut steam_unlocked = 0usize;
    let mut steam_total = 0usize;
    let steam_status_msg: String;

    if !steam_games.is_empty() || (!api_key.is_empty() && !raw_id.is_empty()) {
        let steam_root = find_steam_root();
        if !api_key.is_empty() {
            // Auto-resolve SteamID64 from vanity name or local loginusers.vdf if needed
            let effective_id: Result<String, String> = if raw_id.is_empty() {
                detect_local_steam_id64()
                    .inspect(|id| {
                        resolved_steam_id64 = Some(id.clone());
                    })
                    .ok_or_else(|| {
                        "Enter your SteamID64 (or click Auto-Detect in Settings).".to_string()
                    })
            } else if raw_id.len() >= 16 && raw_id.chars().all(|c| c.is_ascii_digit()) {
                Ok(raw_id.to_string())
            } else {
                // Accept full steamcommunity.com/id/<vanity> URLs or bare vanity names
                let vanity = extract_vanity_or_id(raw_id);
                if vanity.len() >= 16 && vanity.chars().all(|c| c.is_ascii_digit()) {
                    resolved_steam_id64 = Some(vanity.clone());
                    Ok(vanity)
                } else {
                    resolve_steam_vanity(api_key, &vanity).inspect(|id| {
                        resolved_steam_id64 = Some(id.clone());
                    })
                }
            };

            match effective_id {
                Err(err_msg) => {
                    steam_status_msg = err_msg;
                }
                Ok(steam_id) => {
                    // 1. Pull owned games & real Steam playtime in 1 single API call
                    let installed_appids: HashSet<String> = steam_games
                        .iter()
                        .filter_map(|g| g.source_id.clone())
                        .collect();
                    let mut owned_err: Option<String> = None;
                    match fetch_steam_owned_playtime(api_key, &steam_id) {
                        Ok((count, map)) => {
                            steam_owned_count = count;
                            for (appid, secs) in map {
                                if installed_appids.contains(&appid) {
                                    steam_playtime_by_appid.insert(appid, secs);
                                } else {
                                    steam_uninstalled_playtime_secs =
                                        steam_uninstalled_playtime_secs.saturating_add(secs);
                                }
                            }
                        }
                        Err(e) => {
                            owned_err = Some(e);
                        }
                    }

                    // 2. Pull achievements for installed Steam games with 4-way bounded concurrency
                    let mut ok_count = 0usize;
                    let mut no_stats_count = 0usize;
                    let mut saw_invalid_key = false;
                    let mut saw_private = false;
                    let mut first_err: Option<String> = None;

                    let saw_invalid_key_flag = AtomicBool::new(false);
                    let saw_private_flag = AtomicBool::new(false);

                    let outcomes: Vec<AchFetchOutcome> = thread::scope(|s| {
                        let chunks_len = steam_games.len().div_ceil(4).max(1);
                        let mut handles = Vec::new();
                        let abort_inv = &saw_invalid_key_flag;
                        let abort_priv = &saw_private_flag;
                        for chunk in steam_games.chunks(chunks_len) {
                            let sid = steam_id.as_str();
                            handles.push(s.spawn(move || {
                                let mut local = Vec::with_capacity(chunk.len());
                                for g in chunk {
                                    if abort_inv.load(Ordering::Relaxed)
                                        || abort_priv.load(Ordering::Relaxed)
                                    {
                                        break;
                                    }
                                    let appid = g.source_id.as_deref().unwrap_or_default();
                                    let res = fetch_steam_web_achievements(g, appid, api_key, sid);
                                    if matches!(res, AchFetchOutcome::InvalidKey) {
                                        abort_inv.store(true, Ordering::Relaxed);
                                    } else if matches!(res, AchFetchOutcome::PrivateProfile) {
                                        abort_priv.store(true, Ordering::Relaxed);
                                    }
                                    local.push(res);
                                }
                                local
                            }));
                        }
                        let mut all = Vec::with_capacity(steam_games.len());
                        for h in handles {
                            if let Ok(mut part) = h.join() {
                                all.append(&mut part);
                            }
                        }
                        all
                    });

                    for outcome in outcomes {
                        match outcome {
                            AchFetchOutcome::Ok(entry) => {
                                steam_unlocked += entry.unlocked_count;
                                steam_total += entry.total_count;
                                out_games.push(entry);
                                ok_count += 1;
                            }
                            AchFetchOutcome::NoStats => {
                                no_stats_count += 1;
                            }
                            AchFetchOutcome::InvalidKey => {
                                saw_invalid_key = true;
                            }
                            AchFetchOutcome::PrivateProfile => {
                                saw_private = true;
                            }
                            AchFetchOutcome::Error(e) => {
                                if first_err.is_none() {
                                    first_err = Some(e);
                                }
                            }
                        }
                    }

                    if saw_invalid_key {
                        steam_status_msg = "Steam Web API rejected the API key (HTTP 403 Forbidden). Check your key in Settings.".to_string();
                    } else if saw_private {
                        steam_status_msg = "Steam Game Details are private. In Steam > Edit Profile > Privacy Settings, set 'Game details' to Public.".to_string();
                    } else if ok_count > 0 {
                        let owned_note = if steam_owned_count > 0 {
                            format!(" · {steam_owned_count} owned games playtime synced")
                        } else {
                            String::new()
                        };
                        let no_ach_note = if no_stats_count > 0 {
                            format!(" ({no_stats_count} without achievements)")
                        } else {
                            String::new()
                        };
                        steam_status_msg = format!(
                            "Steam Web API: synced {ok_count}/{} games ({steam_unlocked}/{steam_total} unlocked){no_ach_note}{owned_note}",
                            steam_games.len()
                        );
                    } else if let Some(err) = first_err.or(owned_err) {
                        steam_status_msg = format!("Steam Web API error: {err}");
                    } else if no_stats_count == steam_games.len() && !steam_games.is_empty() {
                        steam_status_msg = format!(
                            "Connected to Steam Web API; none of your {} installed Steam titles report achievements.",
                            steam_games.len()
                        );
                    } else {
                        steam_status_msg = "Steam Web API returned no achievements (check SteamID64 and profile privacy).".to_string();
                    }
                }
            }
        } else if let Some(root) = steam_root {
            let stats_dir = root.join("appcache").join("stats");
            let mut schemas_found = 0usize;
            for g in &steam_games {
                let appid = g.source_id.as_deref().unwrap_or_default();
                let schema_path = stats_dir.join(format!("UserGameStatsSchema_{appid}.bin"));
                if schema_path.is_file()
                    && let Some(items) = extract_local_steam_schema_achievements(&schema_path)
                    && !items.is_empty()
                {
                    let total = items.len();
                    steam_total += total;
                    schemas_found += 1;
                    out_games.push(ExternalGameAchievements {
                        game_id: g.id.clone(),
                        game_title: g.title.clone(),
                        source: "Steam".to_string(),
                        app_id: appid.to_string(),
                        unlocked_count: 0,
                        total_count: total,
                        has_real_unlock_state: false,
                        items,
                        updated_epoch: now_epoch(),
                    });
                }
            }
            steam_status_msg = if schemas_found > 0 {
                format!(
                    "Found {schemas_found} local Steam achievement schemas ({steam_total} total). Add Steam API key + SteamID64 in Settings to pull unlock status & playtime."
                )
            } else {
                "No Steam API key configured. Add key + SteamID64 in Settings > Scanner & APIs to sync.".to_string()
            };
        } else {
            steam_status_msg =
                "Steam install not found. Add Steam API key + SteamID64 in Settings to sync."
                    .to_string();
        }
    } else {
        steam_status_msg = "No Steam games in library.".to_string();
    }

    statuses.push(SourceSyncStatus {
        source: "Steam".to_string(),
        status: steam_status_msg,
        games_checked: steam_games.len(),
        unlocked_found: steam_unlocked,
        total_found: steam_total,
    });

    // GOG Galaxy detection
    let gog_games = games.iter().filter(|g| g.source == GameSource::Gog).count();
    let gog_db = std::env::var("PROGRAMDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\ProgramData"))
        .join("GOG.com")
        .join("Galaxy")
        .join("storage")
        .join("galaxy-2.0.db");
    let gog_msg = if gog_db.is_file() {
        "GOG Galaxy DB detected (direct SQLite reader not bundled in lean build).".to_string()
    } else if gog_games > 0 {
        "GOG games found; Galaxy local database not detected.".to_string()
    } else {
        "GOG Galaxy not installed.".to_string()
    };
    statuses.push(SourceSyncStatus {
        source: "GOG Galaxy".to_string(),
        status: gog_msg,
        games_checked: gog_games,
        unlocked_found: 0,
        total_found: 0,
    });

    let epic_games = games
        .iter()
        .filter(|g| g.source == GameSource::Epic)
        .count();
    if epic_games > 0 {
        statuses.push(SourceSyncStatus {
            source: "Epic Games".to_string(),
            status: "Epic EOS achievements require OAuth/launcher session; not readable offline."
                .to_string(),
            games_checked: epic_games,
            unlocked_found: 0,
            total_found: 0,
        });
    }

    let xbox_games = games
        .iter()
        .filter(|g| g.source == GameSource::Xbox)
        .count();
    if xbox_games > 0 {
        statuses.push(SourceSyncStatus {
            source: "Xbox / Store".to_string(),
            status: "Xbox Live achievements require Microsoft account API access.".to_string(),
            games_checked: xbox_games,
            unlocked_found: 0,
            total_found: 0,
        });
    }

    let emu_games = games
        .iter()
        .filter(|g| g.source == GameSource::Emulator)
        .count();
    if emu_games > 0 {
        let ra_cfg = std::env::var("APPDATA")
            .ok()
            .map(|p| PathBuf::from(p).join("RetroArch").join("retroarch.cfg"))
            .filter(|p| p.is_file());
        let msg = if ra_cfg.is_some() {
            "RetroArch config detected (RetroAchievements requires API token).".to_string()
        } else {
            "Emulator ROMs detected; link RetroAchievements to track retro trophies.".to_string()
        };
        statuses.push(SourceSyncStatus {
            source: "RetroArch".to_string(),
            status: msg,
            games_checked: emu_games,
            unlocked_found: 0,
            total_found: 0,
        });
    }

    out_games.sort_by(|a, b| {
        b.unlocked_count
            .cmp(&a.unlocked_count)
            .then_with(|| a.game_title.cmp(&b.game_title))
    });

    let mut delta = 0usize;
    for g in &out_games {
        let old = prev_unlocked.get(g.game_id.as_str()).copied().unwrap_or(0);
        if g.unlocked_count > old {
            delta += g.unlocked_count - old;
        }
    }

    SyncOutput {
        games: out_games,
        statuses,
        newly_unlocked_delta: delta,
        steam_playtime_by_appid,
        steam_uninstalled_playtime_secs,
        steam_owned_count,
        resolved_steam_id64,
    }
}

pub fn extract_vanity_or_id(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    if let Some(pos) = trimmed.rfind("/profiles/") {
        return trimmed[pos + 10..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .to_string();
    }
    if let Some(pos) = trimmed.rfind("/id/") {
        return trimmed[pos + 4..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .to_string();
    }
    trimmed.to_string()
}

fn resolve_steam_vanity(api_key: &str, vanity: &str) -> Result<String, String> {
    let url = format!(
        "https://api.steampowered.com/ISteamUser/ResolveVanityURL/v1/?key={}&vanityurl={}",
        crate::launcher::url_encode_segment(api_key),
        crate::launcher::url_encode_segment(vanity),
    );
    let (status, val) = get_json(&url, None)?;
    if status == 403 {
        return Err("Steam Web API key was rejected (HTTP 403).".to_string());
    }
    if val
        .get("response")
        .and_then(|r| r.get("success"))
        .and_then(|v| v.as_u64())
        == Some(1)
        && let Some(sid) = val
            .get("response")
            .and_then(|r| r.get("steamid"))
            .and_then(|v| v.as_str())
    {
        return Ok(sid.to_string());
    }
    Err(format!(
        "Could not resolve Steam profile '{vanity}'. Enter your 17-digit SteamID64."
    ))
}

fn fetch_steam_owned_playtime(
    api_key: &str,
    steam_id: &str,
) -> Result<(u32, HashMap<String, u64>), String> {
    let url = format!(
        "https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/?key={}&steamid={}&include_played_free_games=1",
        crate::launcher::url_encode_segment(api_key),
        crate::launcher::url_encode_segment(steam_id),
    );
    let (status, val) = get_json(&url, None)?;
    if status == 403 {
        return Err("HTTP 403 Forbidden (invalid Steam Web API key)".to_string());
    }
    if status != 200 {
        return Err(format!("HTTP {status} from GetOwnedGames"));
    }
    let resp = val
        .get("response")
        .ok_or_else(|| "Missing response field".to_string())?;
    let count = resp.get("game_count").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let mut map = HashMap::new();
    if let Some(arr) = resp.get("games").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(appid) = item.get("appid").and_then(|v| v.as_u64()) {
                let mins = item
                    .get("playtime_forever")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                if mins > 0 {
                    map.insert(appid.to_string(), mins.saturating_mul(60));
                }
            }
        }
    }
    Ok((count, map))
}

fn find_steam_root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::*;
        for (hive, sub, val) in [
            (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Valve\Steam",
                "InstallPath",
            ),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"),
        ] {
            let root = RegKey::predef(hive);
            if let Ok(key) = root.open_subkey(sub)
                && let Ok(p) = key.get_value::<String, _>(val)
            {
                let pb = PathBuf::from(p.replace('/', "\\"));
                if pb.is_dir() {
                    return Some(pb);
                }
            }
        }
    }
    for cand in [
        r"C:\Program Files (x86)\Steam",
        r"C:\Steam",
        r"D:\Steam",
        r"E:\Steam",
    ] {
        let pb = PathBuf::from(cand);
        if pb.is_dir() {
            return Some(pb);
        }
    }
    None
}

fn fetch_steam_web_achievements(
    game: &GameEntry,
    appid: &str,
    api_key: &str,
    steam_id: &str,
) -> AchFetchOutcome {
    let url = format!(
        "https://api.steampowered.com/ISteamUserStats/GetPlayerAchievements/v1/?key={}&steamid={}&appid={}&l=english",
        crate::launcher::url_encode_segment(api_key),
        crate::launcher::url_encode_segment(steam_id),
        crate::launcher::url_encode_segment(appid),
    );
    let (status, val) = match get_json(&url, None) {
        Ok(pair) => pair,
        Err(e) => return AchFetchOutcome::Error(e),
    };
    if status == 403 {
        return AchFetchOutcome::InvalidKey;
    }
    let Some(ps) = val.get("playerstats") else {
        return AchFetchOutcome::Error(format!("HTTP {status} missing playerstats"));
    };
    if !ps.get("success").and_then(|v| v.as_bool()).unwrap_or(false) {
        let err_low = ps
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if err_low.contains("not public") || err_low.contains("private") {
            return AchFetchOutcome::PrivateProfile;
        }
        if err_low.contains("no stats") || err_low.contains("not found") {
            return AchFetchOutcome::NoStats;
        }
        return AchFetchOutcome::Error(format!(
            "HTTP {status}: {}",
            ps.get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown Steam error")
        ));
    }
    let Some(arr) = ps.get("achievements").and_then(|v| v.as_array()) else {
        return AchFetchOutcome::NoStats;
    };
    if arr.is_empty() {
        return AchFetchOutcome::NoStats;
    }
    let mut items = Vec::with_capacity(arr.len());
    let mut unlocked = 0usize;
    for a in arr {
        let api_name = a
            .get("apiname")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let display_name = a
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| humanize_api_name(&api_name));
        let description = a
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let achieved = a.get("achieved").and_then(|v| v.as_u64()).unwrap_or(0) == 1;
        let unlock_epoch = a.get("unlocktime").and_then(|v| v.as_u64()).unwrap_or(0);
        if achieved {
            unlocked += 1;
        }
        items.push(ExternalAchievementItem {
            api_name,
            display_name,
            description,
            achieved,
            unlock_epoch,
        });
    }
    AchFetchOutcome::Ok(ExternalGameAchievements {
        game_id: game.id.clone(),
        game_title: game.title.clone(),
        source: "Steam".to_string(),
        app_id: appid.to_string(),
        unlocked_count: unlocked,
        total_count: items.len(),
        has_real_unlock_state: true,
        items,
        updated_epoch: now_epoch(),
    })
}

/// Best-effort binary VDF scan of Steam's local UserGameStatsSchema_*.bin for real achievement names.
pub fn extract_local_steam_schema_achievements(
    path: &Path,
) -> Option<Vec<ExternalAchievementItem>> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 16 || bytes.len() > 8 * 1024 * 1024 {
        return None;
    }
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let needle = b"\x01name\0";
    let mut pos = 0usize;
    while pos + needle.len() < bytes.len() {
        if let Some(rel) = bytes[pos..].windows(needle.len()).position(|w| w == needle) {
            let start = pos + rel + needle.len();
            if let Some(end_rel) = bytes[start..].iter().position(|&b| b == 0) {
                let raw = &bytes[start..start + end_rel];
                if !raw.is_empty()
                    && raw.len() <= 80
                    && raw
                        .iter()
                        .all(|b| b.is_ascii_graphic() || *b == b'_' || *b == b'-' || *b == b' ')
                    && let Ok(name) = std::str::from_utf8(raw)
                {
                    let upper = name.to_ascii_uppercase();
                    let looks_stat = upper.starts_with("STAT")
                        || matches!(
                            upper.as_str(),
                            "INT" | "FLOAT" | "AVGRATE" | "ACHIEVEMENTS" | "BITS" | "STATS"
                        );
                    if !looks_stat && seen.insert(name.to_string()) {
                        let nice = find_nearby_english(&bytes[start..bytes.len().min(start + 512)])
                            .unwrap_or_else(|| humanize_api_name(name));
                        items.push(ExternalAchievementItem {
                            api_name: name.to_string(),
                            display_name: nice,
                            description: "Discovered from local Steam schema cache.".to_string(),
                            achieved: false,
                            unlock_epoch: 0,
                        });
                        if items.len() >= 500 {
                            break;
                        }
                    }
                }
                pos = start + end_rel + 1;
                continue;
            }
        }
        break;
    }
    (!items.is_empty()).then_some(items)
}

fn find_nearby_english(slice: &[u8]) -> Option<String> {
    let tag = b"\x01english\0";
    let idx = slice.windows(tag.len()).position(|w| w == tag)?;
    let start = idx + tag.len();
    let end_rel = slice[start..].iter().position(|&b| b == 0)?;
    let s = std::str::from_utf8(&slice[start..start + end_rel])
        .ok()?
        .trim();
    (!s.is_empty() && s.len() <= 96 && !s.contains('\n')).then(|| s.to_string())
}

fn humanize_api_name(raw: &str) -> String {
    raw.replace(['_', '-'], " ")
        .split_whitespace()
        .map(|w| {
            let mut chs = w.chars();
            match chs.next() {
                None => String::new(),
                Some(f) => f.to_uppercase().collect::<String>() + &chs.as_str().to_lowercase(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
