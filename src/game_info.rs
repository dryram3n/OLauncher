use crate::models::{AppLanguage, DriveInfo, GameEntry, GameSource};
use crate::net::get_json;
use crate::storage::{now_epoch, read_json, write_json_atomic};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::thread;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HardwareProfile {
    pub gpu_name: String,
    pub gpu_tier: u8,
    pub cpu_name: String,
    pub cpu_cores: usize,
    pub ram_gb: u32,
    pub os_name: String,
}

impl HardwareProfile {
    pub fn probe(gpu_name_from_wgpu: &str) -> Self {
        let gpu_name = if gpu_name_from_wgpu.trim().is_empty() {
            "Unknown GPU".to_string()
        } else {
            gpu_name_from_wgpu.trim().to_string()
        };
        let gpu_tier = estimate_gpu_tier(&gpu_name);
        let cpu_cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let (cpu_name, ram_gb, os_name) = probe_os_cpu_ram();
        Self {
            gpu_name,
            gpu_tier,
            cpu_name,
            cpu_cores,
            ram_gb,
            os_name,
        }
    }
}

#[cfg(windows)]
fn probe_os_cpu_ram() -> (String, u32, String) {
    use winreg::RegKey;
    use winreg::enums::*;

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let cpu_name = hklm
        .open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .and_then(|k| k.get_value::<String, _>("ProcessorNameString"))
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "Unknown CPU".to_string());

    let os_name = hklm
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .map(|k| {
            let prod: String = k
                .get_value("ProductName")
                .unwrap_or_else(|_| "Windows".to_string());
            let disp: String = k.get_value("DisplayVersion").unwrap_or_default();
            let build: String = k.get_value("CurrentBuild").unwrap_or_default();
            let build_num: u32 = build.parse().unwrap_or(0);
            let label = if build_num >= 22000 && prod.contains("Windows 10") {
                prod.replace("Windows 10", "Windows 11")
            } else {
                prod
            };
            if disp.is_empty() {
                label
            } else {
                format!("{label} {disp}")
            }
        })
        .unwrap_or_else(|_| "Windows".to_string());

    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(lp: *mut MemoryStatusEx) -> i32;
    }
    let mut ms = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    let ram_gb = unsafe {
        if GlobalMemoryStatusEx(&mut ms) != 0 {
            ((ms.ull_total_phys as f64) / (1024.0 * 1024.0 * 1024.0)).round() as u32
        } else {
            16
        }
    };
    (cpu_name, ram_gb, os_name)
}

#[cfg(not(windows))]
fn probe_os_cpu_ram() -> (String, u32, String) {
    (
        "Unknown CPU".to_string(),
        16,
        std::env::consts::OS.to_string(),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameNewsItem {
    pub title: String,
    pub date_label: String,
    pub summary: String,
    pub url: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TimeToBeat {
    pub main_hours: u32,
    pub extra_hours: u32,
    pub completionist_hours: u32,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CachedGameInfo {
    pub game_id: String,
    pub steam_appid: Option<String>,
    pub title: String,
    pub current_players: Option<u64>,
    pub description: String,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub genres: Vec<String>,
    pub categories: Vec<String>,
    pub price_label: String,
    pub release_date: String,
    pub metacritic: Option<u32>,
    pub total_achievements: Option<u32>,
    pub min_specs: Vec<String>,
    pub rec_specs: Vec<String>,
    pub raw_min_text: String,
    pub raw_rec_text: String,
    pub news_items: Vec<GameNewsItem>,
    pub time_to_beat: Option<TimeToBeat>,
    pub fetched_epoch: u64,
    pub fetch_ok: bool,
    pub source_note: String,
}

impl CachedGameInfo {
    pub fn is_fresh(&self, now: u64) -> bool {
        self.fetch_ok && now.saturating_sub(self.fetched_epoch) < 180
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameInfoCache {
    pub entries: HashMap<String, CachedGameInfo>,
}

impl GameInfoCache {
    pub fn load(path: &Path) -> Self {
        read_json(path).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }

    pub fn get(&self, game_id: &str) -> Option<&CachedGameInfo> {
        self.entries.get(game_id)
    }

    pub fn insert(&mut self, info: CachedGameInfo) {
        self.entries.insert(info.game_id.clone(), info);
    }

    pub fn set_steam_appid(&mut self, game_id: &str, title: &str, appid: String) {
        let entry = self
            .entries
            .entry(game_id.to_string())
            .or_insert_with(|| CachedGameInfo {
                game_id: game_id.to_string(),
                title: title.to_string(),
                ..Default::default()
            });
        entry.steam_appid = Some(appid);
    }
}

pub fn clean_query_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Handle "Minecraft: <Instance>" -> "Minecraft"
    if let Some(rest) = s.strip_prefix("Minecraft:")
        && !rest.trim().is_empty()
    {
        return "Minecraft".to_string();
    }
    // Strip trailing parenthetical/bracketed port or launcher tags like "(ViceLauncher)" or "[GOG]"
    loop {
        let trimmed = s.trim_end();
        if let Some(open) = trimmed.rfind('(')
            && trimmed.ends_with(')')
            && open > 2
        {
            let inside = trimmed[open + 1..trimmed.len() - 1].to_ascii_lowercase();
            let is_tag = inside.contains("launcher")
                || inside.contains("port")
                || inside.contains("epic")
                || inside.contains("gog")
                || inside.contains("standalone")
                || inside.contains("xbox")
                || inside.contains("mod")
                || inside.contains("repack");
            if is_tag {
                s = trimmed[..open].trim_end().to_string();
                continue;
            }
        }
        break;
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_non_latin_script_char(c: char) -> bool {
    matches!(
        c as u32,
        0x0370..=0x03FF // Greek and Coptic
            | 0x0400..=0x052F // Cyrillic and Cyrillic Supplement
            | 0x0530..=0x058F // Armenian
            | 0x0590..=0x05FF // Hebrew
            | 0x0600..=0x06FF // Arabic
            | 0x0750..=0x077F // Arabic Supplement
            | 0x08A0..=0x08FF // Arabic Extended-A
            | 0x0900..=0x0DFF // Indic scripts (Devanagari through Sinhala)
            | 0x0E00..=0x0E7F // Thai
            | 0x0E80..=0x0EFF // Lao
            | 0x10A0..=0x10FF // Georgian
            | 0x1C80..=0x1C8F // Cyrillic Extended-C
            | 0x2DE0..=0x2DFF // Cyrillic Extended-A
            | 0x3040..=0x30FF // Hiragana and Katakana
            | 0x3130..=0x318F // Hangul Compatibility Jamo
            | 0x3400..=0x4DBF // CJK Unified Ideographs Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xA640..=0xA69F // Cyrillic Extended-B
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0xFB50..=0xFDFF // Arabic Presentation Forms-A
            | 0xFE70..=0xFEFF // Arabic Presentation Forms-B
    )
}

/// Returns true if the given text appears compatible with `lang`.
/// For English, rejects text containing non-Latin script runs (for example Russian/Cyrillic,
/// CJK, Japanese Kana, Korean Hangul, Arabic, Hebrew, Greek, Thai, or Indic scripts) while
/// still allowing Latin accents and symbols (like TM, e, u, or a single stray symbol).
pub fn text_matches_language(text: &str, lang: AppLanguage) -> bool {
    match lang {
        AppLanguage::English => {
            let mut alpha_count = 0usize;
            let mut foreign_count = 0usize;
            for c in text.chars() {
                if c.is_alphabetic() {
                    alpha_count += 1;
                    if is_non_latin_script_char(c) {
                        foreign_count += 1;
                    }
                }
            }
            if foreign_count == 0 {
                return true;
            }
            if foreign_count >= 2 {
                return false;
            }
            // Single non-Latin letter: allow in longer English strings (e.g. a lone symbol like pi).
            alpha_count > 4
        }
    }
}

#[cfg(test)]
pub fn fetch_game_info(game: &GameEntry, known_appid: Option<&str>) -> CachedGameInfo {
    fetch_game_info_for_language(game, known_appid, AppLanguage::default())
}

pub fn fetch_game_info_for_language(
    game: &GameEntry,
    known_appid: Option<&str>,
    language: AppLanguage,
) -> CachedGameInfo {
    let mut info = CachedGameInfo {
        game_id: game.id.clone(),
        title: game.title.clone(),
        fetched_epoch: now_epoch(),
        ..Default::default()
    };

    let query_title = clean_query_title(&game.title);

    let appid: Option<String> = if game.source == GameSource::Steam {
        game.source_id
            .clone()
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
    } else {
        known_appid
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
    }
    .or_else(|| crate::backfill::search_steam_appid(&query_title));

    let mut errors = Vec::new();
    let mut sources: Vec<String> = Vec::new();
    let mut got_any = false;

    if let Some(appid) = appid {
        info.steam_appid = Some(appid.clone());

        let players_url = format!(
            "https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/?appid={appid}"
        );
        let lang_param = language.steam_api_name();
        let details_url = format!(
            "https://store.steampowered.com/api/appdetails?appids={appid}&l={lang_param}&cc=US"
        );
        let news_url = format!(
            "https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid={appid}&count=12&maxlength=240&l={lang_param}&format=json"
        );

        // Fetch live player count, Steam Store details, and latest patch notes concurrently on 3 threads
        let (players_res, details_res, news_res) = thread::scope(|s| {
            let h1 = s.spawn(|| get_json(&players_url, None));
            let h2 = s.spawn(|| get_json(&details_url, None));
            let h3 = s.spawn(|| get_json(&news_url, None));
            (
                h1.join()
                    .unwrap_or_else(|_| Err("Worker panic".to_string())),
                h2.join()
                    .unwrap_or_else(|_| Err("Worker panic".to_string())),
                h3.join()
                    .unwrap_or_else(|_| Err("Worker panic".to_string())),
            )
        });

        if let Ok((200, nval)) = news_res
            && let Some(arr) = nval
                .get("appnews")
                .and_then(|a| a.get("newsitems"))
                .and_then(|n| n.as_array())
        {
            for item in arr {
                if info.news_items.len() >= 4 {
                    break;
                }
                let title = item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if title.is_empty() {
                    continue;
                }
                let date_ts = item.get("date").and_then(|v| v.as_u64()).unwrap_or(0);
                let contents = item.get("contents").and_then(|v| v.as_str()).unwrap_or("");
                let summary = strip_html_to_text(contents);
                let url = item
                    .get("url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let feed = item
                    .get("feedlabel")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Steam News");
                if !text_matches_language(title, language)
                    || !text_matches_language(&summary, language)
                    || !text_matches_language(feed, language)
                {
                    continue;
                }
                info.news_items.push(GameNewsItem {
                    title: title.to_string(),
                    date_label: format_epoch_short(date_ts),
                    summary,
                    url,
                    source: feed.to_string(),
                });
            }
        }

        let mut steam_ok = false;
        match players_res {
            Ok((200, val)) => {
                if val
                    .get("response")
                    .and_then(|r| r.get("result"))
                    .and_then(|r| r.as_u64())
                    == Some(1)
                {
                    info.current_players = val
                        .get("response")
                        .and_then(|r| r.get("player_count"))
                        .and_then(|v| v.as_u64());
                    if info.current_players.is_some() {
                        got_any = true;
                        steam_ok = true;
                    }
                }
            }
            Ok((st, _)) => errors.push(format!("Players API HTTP {st}")),
            Err(e) => errors.push(format!("Players API: {e}")),
        }

        match details_res {
            Ok((200, val)) => {
                if let Some(data) = val
                    .get(&appid)
                    .filter(|x| x.get("success").and_then(|s| s.as_bool()).unwrap_or(false))
                    .and_then(|x| x.get("data"))
                {
                    got_any = true;
                    steam_ok = true;
                    if let Some(desc) = data.get("short_description").and_then(|v| v.as_str()) {
                        info.description = strip_html_to_text(desc);
                    }
                    if let Some(arr) = data.get("developers").and_then(|v| v.as_array()) {
                        info.developers = arr
                            .iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect();
                    }
                    if let Some(arr) = data.get("publishers").and_then(|v| v.as_array()) {
                        info.publishers = arr
                            .iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect();
                    }
                    if let Some(arr) = data.get("genres").and_then(|v| v.as_array()) {
                        info.genres = arr
                            .iter()
                            .filter_map(|g| {
                                g.get("description")
                                    .and_then(|d| d.as_str())
                                    .map(String::from)
                            })
                            .collect();
                    }
                    if let Some(arr) = data.get("categories").and_then(|v| v.as_array()) {
                        info.categories = arr
                            .iter()
                            .filter_map(|c| {
                                c.get("description")
                                    .and_then(|d| d.as_str())
                                    .map(String::from)
                            })
                            .take(6)
                            .collect();
                    }
                    if data
                        .get("is_free")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                    {
                        info.price_label = "Free to Play".to_string();
                    } else if let Some(p) = data
                        .get("price_overview")
                        .and_then(|po| po.get("final_formatted"))
                        .and_then(|v| v.as_str())
                    {
                        info.price_label = p.to_string();
                    }
                    if let Some(date) = data
                        .get("release_date")
                        .and_then(|r| r.get("date"))
                        .and_then(|v| v.as_str())
                    {
                        info.release_date = date.to_string();
                    }
                    if let Some(mc) = data
                        .get("metacritic")
                        .and_then(|m| m.get("score"))
                        .and_then(|v| v.as_u64())
                    {
                        info.metacritic = Some(mc as u32);
                    }
                    if let Some(ac) = data
                        .get("achievements")
                        .and_then(|a| a.get("total"))
                        .and_then(|v| v.as_u64())
                    {
                        info.total_achievements = Some(ac as u32);
                    }
                    if let Some(pc) = data.get("pc_requirements")
                        && pc.is_object()
                    {
                        if let Some(min_html) = pc.get("minimum").and_then(|v| v.as_str()) {
                            info.raw_min_text = strip_html_to_text(min_html);
                            info.min_specs = split_spec_lines(&info.raw_min_text);
                        }
                        if let Some(rec_html) = pc.get("recommended").and_then(|v| v.as_str()) {
                            info.raw_rec_text = strip_html_to_text(rec_html);
                            info.rec_specs = split_spec_lines(&info.raw_rec_text);
                        }
                    }
                } else {
                    errors.push("Store details returned no data for this AppID".to_string());
                }
            }
            Ok((st, _)) => errors.push(format!("Store API HTTP {st}")),
            Err(e) => errors.push(format!("Store API: {e}")),
        }

        if steam_ok {
            sources.push(format!("Steam Store (AppID {appid})"));
        }
    }

    // Free zero-key fallback & supplement for non-Steam games (or games missing specs/description):
    // Query PCGamingWiki (structured Windows PC specs + metadata) and Wikipedia (clean description) in parallel.
    let needs_specs = info.min_specs.is_empty() && info.rec_specs.is_empty();
    let needs_desc = info.description.trim().is_empty();
    if (needs_specs || needs_desc) && !query_title.is_empty() {
        let (pcgw_res, wiki_res) = thread::scope(|s| {
            let h_pcgw = s.spawn(|| {
                if needs_specs || info.developers.is_empty() {
                    fetch_pcgamingwiki_info(&query_title)
                } else {
                    None
                }
            });
            let h_wiki = s.spawn(|| {
                if needs_desc {
                    fetch_wikipedia_summary(&query_title)
                } else {
                    None
                }
            });
            (h_pcgw.join().ok().flatten(), h_wiki.join().ok().flatten())
        });

        if let Some(pcgw) = pcgw_res {
            let mut used_pcgw = false;
            if info.min_specs.is_empty() && !pcgw.min_specs.is_empty() {
                info.raw_min_text = pcgw.min_specs.join("\n");
                info.min_specs = pcgw.min_specs;
                used_pcgw = true;
            }
            if info.rec_specs.is_empty() && !pcgw.rec_specs.is_empty() {
                info.raw_rec_text = pcgw.rec_specs.join("\n");
                info.rec_specs = pcgw.rec_specs;
                used_pcgw = true;
            }
            if info.developers.is_empty() && !pcgw.developers.is_empty() {
                info.developers = pcgw.developers;
                used_pcgw = true;
            }
            if info.publishers.is_empty() && !pcgw.publishers.is_empty() {
                info.publishers = pcgw.publishers;
                used_pcgw = true;
            }
            if info.genres.is_empty() && !pcgw.genres.is_empty() {
                info.genres = pcgw.genres;
                used_pcgw = true;
            }
            if info.categories.is_empty() && !pcgw.modes.is_empty() {
                info.categories = pcgw.modes;
                used_pcgw = true;
            }
            if info.release_date.is_empty() && !pcgw.release_date.is_empty() {
                info.release_date = pcgw.release_date;
                used_pcgw = true;
            }
            if info.metacritic.is_none() && pcgw.metacritic.is_some() {
                info.metacritic = pcgw.metacritic;
                used_pcgw = true;
            }
            if info.price_label.is_empty() && !pcgw.price_label.is_empty() {
                info.price_label = pcgw.price_label;
                used_pcgw = true;
            }
            if used_pcgw {
                got_any = true;
                sources.push("PCGamingWiki".to_string());
            }
        }

        if let Some(wiki) = wiki_res
            && info.description.trim().is_empty()
            && !wiki.extract.is_empty()
        {
            info.description = wiki.extract;
            got_any = true;
            sources.push("Wikipedia".to_string());
        }
    }

    // Local ViceLauncher runner notes if no Steam News items were returned
    if info.news_items.is_empty() && game.platform_tag.as_deref() == Some("ViceLauncher") {
        info.news_items = read_vicelauncher_updates(game);
    }

    // Compute estimated Time-to-Beat based on genre + modes + size when metadata is available
    info.time_to_beat = estimate_time_to_beat(&info.genres, &info.categories, game.size_bytes);

    info.fetch_ok = got_any;
    info.source_note = if got_any && errors.is_empty() {
        format!("Live data via {}", sources.join(" + "))
    } else if got_any {
        format!(
            "Live data via {} · {}",
            sources.join(" + "),
            errors.join("; ")
        )
    } else if !errors.is_empty() {
        format!("Failed fetching live data: {}", errors.join("; "))
    } else {
        "No Steam, PCGamingWiki, or Wikipedia entry matched this title yet.".to_string()
    };

    info
}

// ---------------- FREE NON-STEAM SOURCES (PCGamingWiki + Wikipedia) ----------------

#[derive(Debug, Default)]
pub struct PcgwParsedInfo {
    pub min_specs: Vec<String>,
    pub rec_specs: Vec<String>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub genres: Vec<String>,
    pub modes: Vec<String>,
    pub release_date: String,
    pub metacritic: Option<u32>,
    pub price_label: String,
}

#[derive(Debug, Default)]
pub struct WikiSummary {
    pub extract: String,
    pub image_url: Option<String>,
}

fn resolve_pcgamingwiki_page(title: &str) -> Option<String> {
    let encoded = crate::launcher::url_encode_segment(title.trim());
    if encoded.is_empty() {
        return None;
    }
    let search_url = format!(
        "https://www.pcgamingwiki.com/w/api.php?action=query&list=search&srsearch={encoded}&srlimit=5&format=json"
    );
    let (status, json) = get_json(&search_url, None).ok()?;
    if status != 200 {
        return None;
    }
    let hits = json.get("query")?.get("search")?.as_array()?;
    let target_norm = crate::backfill::normalize_title(title);
    let mut best_page: Option<(f32, String)> = None;
    for hit in hits {
        let Some(page_title) = hit.get("title").and_then(|v| v.as_str()) else {
            continue;
        };
        let sim = crate::backfill::title_similarity(
            &target_norm,
            &crate::backfill::normalize_title(page_title),
        );
        if sim >= 0.55 && best_page.as_ref().is_none_or(|(b, _)| sim > *b) {
            best_page = Some((sim, page_title.to_string()));
        }
    }
    best_page.map(|(_, page_title)| page_title)
}

fn fetch_pcgamingwiki_page(title: &str) -> Option<(String, String)> {
    let page_title = resolve_pcgamingwiki_page(title)?;
    let page_enc = crate::launcher::url_encode_segment(&page_title);
    let parse_url = format!(
        "https://www.pcgamingwiki.com/w/api.php?action=parse&page={page_enc}&redirects=1&prop=wikitext&format=json"
    );
    let (p_status, p_json) = get_json(&parse_url, None).ok()?;
    if p_status != 200 {
        return None;
    }
    let wikitext = p_json
        .get("parse")?
        .get("wikitext")?
        .get("*")?
        .as_str()?
        .to_string();
    Some((page_title, wikitext))
}

fn fetch_pcgamingwiki_info(title: &str) -> Option<PcgwParsedInfo> {
    let (_, wikitext) = fetch_pcgamingwiki_page(title)?;
    Some(parse_pcgamingwiki_wikitext(&wikitext))
}

#[derive(Debug, Clone, Default)]
pub struct PcgwTips {
    pub page_title: String,
    pub page_url: String,
    pub tips: Vec<String>,
}

/// Free tips from PCGamingWiki: pulls short "Essential improvements" / "Issues fixed"
/// entries from the game's PCGamingWiki page (no API key needed).
pub fn fetch_pcgamingwiki_tips(title: &str) -> Option<PcgwTips> {
    let (page_title, wikitext) = fetch_pcgamingwiki_page(title)?;
    let page_url = format!(
        "https://www.pcgamingwiki.com/wiki/{}",
        crate::launcher::url_encode_segment(&page_title.replace(' ', "_"))
    );
    let tips = extract_pcgamingwiki_tips(&wikitext);
    Some(PcgwTips {
        page_title,
        page_url,
        tips,
    })
}

/// Split a MediaWiki template body on top-level `|` delimiters, ignoring pipes inside
/// nested `[[...]]` links or `{{...}}` templates.
fn split_template_params(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let bytes = body.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut brace_depth = 0i32;
    let mut bracket_depth = 0i32;
    while i < bytes.len() {
        if i + 1 < bytes.len() {
            if bytes[i] == b'{' && bytes[i + 1] == b'{' {
                brace_depth += 1;
                i += 2;
                continue;
            }
            if bytes[i] == b'}' && bytes[i + 1] == b'}' {
                brace_depth = (brace_depth - 1).max(0);
                i += 2;
                continue;
            }
            if bytes[i] == b'[' && bytes[i + 1] == b'[' {
                bracket_depth += 1;
                i += 2;
                continue;
            }
            if bytes[i] == b']' && bytes[i + 1] == b']' {
                bracket_depth = (bracket_depth - 1).max(0);
                i += 2;
                continue;
            }
        }
        if bytes[i] == b'|' && brace_depth == 0 && bracket_depth == 0 {
            parts.push(&body[start..i]);
            start = i + 1;
        }
        i += 1;
    }
    parts.push(&body[start..]);
    parts
}

/// Extract short, useful tips from PCGamingWiki wikitext sections.
pub fn extract_pcgamingwiki_tips(wt: &str) -> Vec<String> {
    fn truncate_words(s: &str, max_chars: usize) -> String {
        if s.chars().count() <= max_chars {
            return s.to_string();
        }
        let mut out = String::new();
        for word in s.split_whitespace() {
            if out.chars().count() + word.chars().count() + 1 > max_chars {
                break;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
        }
        format!("{}...", out.trim_end_matches(['.', ',', ';']))
    }
    fn push_tip(list: &mut Vec<String>, sub: &str, raw: &str) {
        let cleaned = clean_wikitext(raw);
        let text = cleaned.trim_start_matches(['*', '#', ':', '-', ' ']).trim();
        if text.len() < 18 || text.len() > 260 {
            return;
        }
        let low = text.to_ascii_lowercase();
        if low.starts_with("http")
            || low.starts_with("file:")
            || low.starts_with("category:")
            || low.starts_with("see also")
            || low.starts_with("external links")
            || low.starts_with("notes")
        {
            return;
        }
        let line = if sub.is_empty() {
            text.to_string()
        } else {
            format!("{sub}: {text}")
        };
        let line = truncate_words(&line, 190);
        if !list.iter().any(|t| t.eq_ignore_ascii_case(&line)) {
            list.push(line);
        }
    }
    fn extract_fixbox_desc(template: &str) -> Option<String> {
        let trimmed = template.trim();
        let inner = trimmed.strip_prefix("{{").unwrap_or(trimmed);
        let inner = inner.strip_suffix("}}").unwrap_or(inner);
        for part in split_template_params(inner).into_iter().skip(1) {
            let trimmed = part.trim();
            if let Some(eq) = trimmed.find('=') {
                let key = trimmed[..eq].trim().to_ascii_lowercase();
                if key == "description" {
                    let val = trimmed[eq + 1..].trim();
                    if !val.is_empty() {
                        return Some(val.to_string());
                    }
                }
            }
        }
        None
    }

    let mut primary: Vec<String> = Vec::new();
    let mut fallback: Vec<String> = Vec::new();
    let mut wanted = false;
    let mut fallback_wanted = false;
    let mut sub = String::new();
    let lines: Vec<&str> = wt.lines().collect();
    let mut idx = 0usize;

    while idx < lines.len() {
        let t = lines[idx].trim();
        idx += 1;
        if t.is_empty() {
            continue;
        }
        if t.starts_with("==") && t.ends_with("==") {
            let level = t.chars().take_while(|c| *c == '=').count();
            let heading = clean_wikitext(t.trim_matches('=').trim());
            let low = heading.to_ascii_lowercase();
            if level <= 2 {
                wanted = low.contains("essential improvement")
                    || low.contains("performance")
                    || low.contains("improvement");
                fallback_wanted = !wanted
                    && (low.contains("issues fixed")
                        || low.contains("known issues")
                        || low.contains("save game data"));
                sub.clear();
            } else if wanted {
                sub = heading;
            }
            continue;
        }
        if wanted {
            let low = t.to_ascii_lowercase();
            if low.starts_with("{{fixbox") {
                // Collect multi-line Fixbox templates so description= spanning lines still parses.
                let mut block = t.to_string();
                let mut depth =
                    block.matches("{{").count() as i32 - block.matches("}}").count() as i32;
                while depth > 0 && idx < lines.len() {
                    let next = lines[idx].trim();
                    idx += 1;
                    block.push(' ');
                    block.push_str(next);
                    depth += next.matches("{{").count() as i32 - next.matches("}}").count() as i32;
                }
                if let Some(desc) = extract_fixbox_desc(&block) {
                    push_tip(&mut primary, &sub, &desc);
                }
            } else if (t.starts_with('*') || t.starts_with('#')) && !t.starts_with("**") {
                push_tip(&mut primary, &sub, t);
            }
        } else if fallback_wanted && t.starts_with('*') && !t.starts_with("**") {
            push_tip(&mut fallback, &sub, t);
        }
    }

    if primary.len() < 2 {
        for item in fallback {
            if !primary.iter().any(|t| t.eq_ignore_ascii_case(&item)) {
                primary.push(item);
            }
            if primary.len() >= 4 {
                break;
            }
        }
    }
    primary.truncate(4);
    primary
}

pub fn parse_pcgamingwiki_wikitext(wt: &str) -> PcgwParsedInfo {
    let mut out = PcgwParsedInfo::default();

    // 1. Parse Windows {{System requirements|...}} block (fallback to first System requirements block)
    let mut chosen_block: Option<String> = None;
    let wt_bytes = wt.as_bytes();
    let needle = b"{{system requirements";
    let mut search_from = 0usize;
    while search_from + needle.len() <= wt_bytes.len() {
        let rel_opt = wt_bytes[search_from..]
            .windows(needle.len())
            .position(|w| w.eq_ignore_ascii_case(needle));
        let Some(rel) = rel_opt else {
            break;
        };
        let start = search_from + rel;
        if !wt.is_char_boundary(start) {
            search_from = start + 1;
            continue;
        }
        if let Some(block) = extract_template_block(&wt[start..]) {
            let low = block.to_ascii_lowercase();
            let is_win = low.contains("osfamily") && low.contains("windows");
            if is_win {
                chosen_block = Some(block);
                break;
            }
            if chosen_block.is_none() {
                chosen_block = Some(block);
            }
            search_from = start + needle.len();
        } else {
            break;
        }
    }

    if let Some(block) = chosen_block {
        let fields = parse_template_kv(&block);
        let get =
            |k: &str| -> String { fields.get(k).map(|v| clean_wikitext(v)).unwrap_or_default() };
        let join_pair = |a: &str, b: &str| -> String {
            match (a.is_empty(), b.is_empty()) {
                (true, true) => String::new(),
                (false, true) => a.to_string(),
                (true, false) => b.to_string(),
                (false, false) => format!("{a} / {b}"),
            }
        };

        // Minimum specs
        let min_os = get("minos");
        if !min_os.is_empty() {
            let label = if min_os.to_ascii_lowercase().contains("windows") {
                min_os
            } else {
                format!("Windows {min_os}")
            };
            out.min_specs.push(format!("OS: {label}"));
        }
        let min_cpu = join_pair(&get("mincpu"), &get("mincpu2"));
        if !min_cpu.is_empty() {
            out.min_specs.push(format!("Processor: {min_cpu}"));
        }
        let min_ram = get("minram");
        if !min_ram.is_empty() {
            out.min_specs.push(format!("Memory: {min_ram}"));
        }
        let min_gpu = join_pair(&get("mingpu"), &get("mingpu2"));
        let min_vram = get("minvram");
        if !min_gpu.is_empty() {
            if min_vram.is_empty() {
                out.min_specs.push(format!("Graphics: {min_gpu}"));
            } else {
                out.min_specs
                    .push(format!("Graphics: {min_gpu} ({min_vram} VRAM)"));
            }
        }
        let min_dx = get("mindx");
        if !min_dx.is_empty() {
            out.min_specs.push(format!("DirectX: Version {min_dx}"));
        }
        let min_hd = get("minhd");
        if !min_hd.is_empty() {
            out.min_specs.push(format!("Storage: {min_hd}"));
        }
        let min_other = get("minother");
        if !min_other.is_empty() {
            out.min_specs.push(format!("Notes: {min_other}"));
        }

        // Recommended specs
        let rec_os = get("recos");
        if !rec_os.is_empty() {
            let label = if rec_os.to_ascii_lowercase().contains("windows") {
                rec_os
            } else {
                format!("Windows {rec_os}")
            };
            out.rec_specs.push(format!("OS: {label}"));
        }
        let rec_cpu = join_pair(&get("reccpu"), &get("reccpu2"));
        if !rec_cpu.is_empty() {
            out.rec_specs.push(format!("Processor: {rec_cpu}"));
        }
        let rec_ram = get("recram");
        if !rec_ram.is_empty() {
            out.rec_specs.push(format!("Memory: {rec_ram}"));
        }
        let rec_gpu = join_pair(&get("recgpu"), &get("recgpu2"));
        let rec_vram = get("recvram");
        if !rec_gpu.is_empty() {
            if rec_vram.is_empty() {
                out.rec_specs.push(format!("Graphics: {rec_gpu}"));
            } else {
                out.rec_specs
                    .push(format!("Graphics: {rec_gpu} ({rec_vram} VRAM)"));
            }
        }
        let rec_dx = get("recdx");
        if !rec_dx.is_empty() {
            out.rec_specs.push(format!("DirectX: Version {rec_dx}"));
        }
        let rec_hd = get("rechd");
        if !rec_hd.is_empty() {
            out.rec_specs.push(format!("Storage: {rec_hd}"));
        }
        let rec_other = get("recother");
        if !rec_other.is_empty() {
            out.rec_specs.push(format!("Notes: {rec_other}"));
        }
    }

    // 2. Parse {{Infobox game/row/...}} metadata
    for line in wt.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("{{Infobox game/row/developer|")
            && let Some(val) = first_template_arg(rest)
        {
            out.developers.push(val);
        } else if let Some(rest) = t.strip_prefix("{{Infobox game/row/publisher|")
            && let Some(val) = first_template_arg(rest)
        {
            out.publishers.push(val);
        } else if let Some(rest) = t.strip_prefix("{{Infobox game/row/date|Windows|")
            && out.release_date.is_empty()
            && let Some(val) = first_template_arg(rest)
        {
            out.release_date = val;
        } else if let Some(rest) = t.strip_prefix("{{Infobox game/row/reception|Metacritic|")
            && out.metacritic.is_none()
        {
            let inner = rest.trim_end_matches("}}");
            if let Some(score_str) = inner.split('|').nth(1)
                && let Ok(sc) = score_str.trim().parse::<u32>()
            {
                out.metacritic = Some(sc);
            }
        } else if let Some(rest) = t.strip_prefix("{{Infobox game/row/taxonomy/genres")
            && let Some(pipe) = rest.find('|')
            && let Some(val) = first_template_arg(&rest[pipe + 1..])
        {
            for g in val.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                out.genres.push(g.to_string());
            }
        } else if let Some(rest) = t.strip_prefix("{{Infobox game/row/taxonomy/modes")
            && let Some(pipe) = rest.find('|')
            && let Some(val) = first_template_arg(&rest[pipe + 1..])
        {
            for m in val.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                out.modes.push(m.to_string());
            }
        } else if let Some(rest) = t.strip_prefix("{{Infobox game/row/taxonomy/monetization")
            && let Some(pipe) = rest.find('|')
            && let Some(val) = first_template_arg(&rest[pipe + 1..])
            && val.to_ascii_lowercase().contains("free-to-play")
        {
            out.price_label = "Free to Play".to_string();
        }
    }

    out
}

fn first_template_arg(after_pipe: &str) -> Option<String> {
    let end = after_pipe.find("}}").unwrap_or(after_pipe.len());
    let first = after_pipe[..end].split('|').next().unwrap_or("");
    let clean = clean_wikitext(first);
    (!clean.is_empty()).then_some(clean)
}

fn extract_template_block(s: &str) -> Option<String> {
    let mut depth = 0i32;
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'{' && bytes[i + 1] == b'{' {
            depth += 1;
            i += 2;
            continue;
        }
        if bytes[i] == b'}' && bytes[i + 1] == b'}' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return Some(s[..i].to_string());
            }
            continue;
        }
        i += 1;
    }
    None
}

fn parse_template_kv(block: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let inner = block.strip_prefix("{{").unwrap_or(block);
    let inner = inner.strip_suffix("}}").unwrap_or(inner);
    for line in inner.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix('|')
            && let Some(eq) = rest.find('=')
        {
            let k = rest[..eq].trim().to_ascii_lowercase();
            let v = rest[eq + 1..].trim().to_string();
            if !k.is_empty() && !v.is_empty() {
                map.insert(k, v);
            }
        }
    }
    map
}

pub fn clean_wikitext(raw: &str) -> String {
    // 1. Strip <ref ...>...</ref> and self-closing <ref .../>
    let mut s = raw.to_string();
    while let Some(start) = s.find("<ref") {
        if let Some(close_end) = s[start..].find("</ref>") {
            s.replace_range(start..start + close_end + 6, "");
        } else if let Some(self_end) = s[start..].find("/>") {
            s.replace_range(start..start + self_end + 2, "");
        } else {
            break;
        }
    }
    // 2. Replace {{note|text}} -> " (text)" and strip other {{...}} templates
    while let Some(start) = s.find("{{") {
        if let Some(block) = extract_template_block(&s[start..]) {
            let blen = block.len();
            let low = block.to_ascii_lowercase();
            let replacement = if low.starts_with("{{note|") {
                let inner = &block[7..blen.saturating_sub(2)];
                format!(" ({})", inner.trim())
            } else {
                String::new()
            };
            s.replace_range(start..start + blen, &replacement);
        } else {
            break;
        }
    }
    // 3. Unwrap wiki links [[target|display]] -> display, [[target]] -> target
    while let Some(start) = s.find("[[") {
        if let Some(end_rel) = s[start + 2..].find("]]") {
            let inner = s[start + 2..start + 2 + end_rel].to_string();
            let display = inner
                .rsplit('|')
                .next()
                .unwrap_or(&inner)
                .trim()
                .to_string();
            s.replace_range(start..start + 2 + end_rel + 2, &display);
        } else {
            break;
        }
    }
    let stripped = strip_html_to_text(&s).replace("'''", "").replace("''", "");
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn fetch_wikipedia_summary(title: &str) -> Option<WikiSummary> {
    let encoded = crate::launcher::url_encode_segment(&format!("{} video game", title.trim()));
    if encoded.is_empty() {
        return None;
    }
    let search_url = format!(
        "https://en.wikipedia.org/w/api.php?action=query&list=search&srsearch={encoded}&srlimit=5&format=json"
    );
    let (status, json) = get_json(&search_url, None).ok()?;
    if status != 200 {
        return None;
    }
    let hits = json.get("query")?.get("search")?.as_array()?;
    let target_norm = crate::backfill::normalize_title(title);
    let mut best: Option<(f32, String)> = None;
    for hit in hits {
        let Some(page_title) = hit.get("title").and_then(|v| v.as_str()) else {
            continue;
        };
        let snippet = hit
            .get("snippet")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        // Strip parenthetical like " (video game)" or " (2020 video game)" before similarity check
        let base_title = page_title.split(" (").next().unwrap_or(page_title);
        let mut sim = crate::backfill::title_similarity(
            &target_norm,
            &crate::backfill::normalize_title(base_title),
        );
        if page_title.to_ascii_lowercase().contains("video game")
            || snippet.contains("video game")
            || snippet.contains("developed by")
        {
            sim += 0.12;
        }
        if sim >= 0.62 && best.as_ref().is_none_or(|(b, _)| sim > *b) {
            best = Some((sim, page_title.to_string()));
        }
    }
    let (_, page_title) = best?;
    let slug = crate::launcher::url_encode_segment(&page_title.replace(' ', "_"));
    let summary_url = format!("https://en.wikipedia.org/api/rest_v1/page/summary/{slug}");
    let (s_status, s_json) = get_json(&summary_url, None).ok()?;
    if s_status != 200 {
        return None;
    }
    let raw_extract = s_json
        .get("extract")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if raw_extract.is_empty() {
        return None;
    }
    // Keep description concise (up to ~460 chars ending cleanly at a sentence boundary)
    let extract = if raw_extract.len() > 460 {
        let mut cut = 460;
        while cut > 0 && !raw_extract.is_char_boundary(cut) {
            cut -= 1;
        }
        if let Some(dot) = raw_extract[..cut].rfind(". ") {
            raw_extract[..=dot].to_string()
        } else {
            format!("{}...", raw_extract[..cut].trim_end())
        }
    } else {
        raw_extract.to_string()
    };
    let image_url = s_json
        .get("originalimage")
        .and_then(|o| o.get("source"))
        .and_then(|v| v.as_str())
        .or_else(|| {
            s_json
                .get("thumbnail")
                .and_then(|o| o.get("source"))
                .and_then(|v| v.as_str())
        })
        .map(String::from);

    Some(WikiSummary { extract, image_url })
}

pub fn strip_html_to_text(html: &str) -> String {
    let mut normalized = String::with_capacity(html.len());
    let mut rest = html;
    // Case-insensitive line-break / list replacements
    while let Some(lt) = rest.find('<') {
        normalized.push_str(&rest[..lt]);
        let after = &rest[lt..];
        let lower_head: String = after.chars().take(12).collect::<String>().to_ascii_lowercase();
        if lower_head.starts_with("<br>")
            || lower_head.starts_with("<br/>")
            || lower_head.starts_with("<br />")
            || lower_head.starts_with("</li>")
            || lower_head.starts_with("</p>")
        {
            let end = after.find('>').unwrap_or(0) + 1;
            normalized.push('\n');
            rest = &after[end..];
        } else if lower_head.starts_with("<li>") {
            normalized.push_str("- ");
            rest = &after[4..];
        } else if let Some(gt) = after.find('>')
            && !after[1..gt].contains('<')
            && after[1..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!'))
        {
            rest = &after[gt + 1..];
        } else {
            // Bare '<' such as "< 10 GB" or "<3": preserve literally!
            normalized.push('<');
            rest = &after[1..];
        }
    }
    normalized.push_str(rest);

    // Strip common Steam News BBCode wrappers (e.g. [img]{STEAM_CLAN_IMAGE}...[/img])
    let mut no_bb = String::with_capacity(normalized.len());
    let mut br = normalized.as_str();
    while let Some(s) = br.find('[') {
        no_bb.push_str(&br[..s]);
        let after = &br[s..];
        let low_head: String = after.chars().take(10).collect::<String>().to_ascii_lowercase();
        if low_head.starts_with("[img]")
            && let Some(end) = after.to_ascii_lowercase().find("[/img]")
        {
            br = &after[end + 6..];
            continue;
        }
        if let Some(close) = after.find(']') {
            let tag = after[1..close].trim().to_ascii_lowercase();
            let is_bb = tag.starts_with('/')
                || matches!(
                    tag.split('=').next().unwrap_or(""),
                    "b" | "i" | "u" | "h1" | "h2" | "h3" | "url" | "img" | "list" | "olist" | "quote" | "code" | "spoiler" | "previewyoutube" | "dynamiclink" | "strike" | "noparse" | "table" | "tr" | "td" | "th" | "*"
                );
            if is_bb {
                if tag == "*" {
                    no_bb.push_str("- ");
                }
                br = &after[close + 1..];
                continue;
            }
        }
        no_bb.push('[');
        br = &after[1..];
    }
    no_bb.push_str(br);

    let decoded = no_bb
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&rsquo;", "'")
        .replace("&lsquo;", "'")
        .replace("&rdquo;", "\"")
        .replace("&ldquo;", "\"")
        .replace("&#8217;", "'")
        .replace("&#8211;", "-")
        .replace("&#8212;", "-")
        .replace("&ndash;", "-")
        .replace("&mdash;", "-")
        .replace("&nbsp;", " ")
        .replace("&reg;", "")
        .replace("&trade;", "");

    decoded
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.contains("{STEAM_CLAN_IMAGE}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn split_spec_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim_start_matches("- ").trim())
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            !l.is_empty() && low != "minimum:" && low != "recommended:"
        })
        .map(|l| l.to_string())
        .collect()
}

fn format_epoch_short(ts: u64) -> String {
    if ts == 0 {
        return String::new();
    }
    let z = (ts / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}", year, m, d)
}

fn read_vicelauncher_updates(game: &GameEntry) -> Vec<GameNewsItem> {
    let Some(ref dir_str) = game.install_dir else {
        return Vec::new();
    };
    let runners_path = Path::new(dir_str).join("runners.json");
    let Ok(raw) = std::fs::read_to_string(&runners_path) else {
        return Vec::new();
    };
    let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for r in arr.iter().take(4) {
        let name = r
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Port Runner");
        let notes = r.get("notes").and_then(|v| v.as_str()).unwrap_or("");
        let approach = r.get("approach").and_then(|v| v.as_str()).unwrap_or("Port");
        let repo = r.get("repo").and_then(|v| v.as_str()).unwrap_or("");
        let url = if !repo.is_empty() {
            format!("https://github.com/{repo}")
        } else {
            String::new()
        };
        let summary = if notes.len() > 210 {
            let mut cut = 210;
            while cut > 0 && !notes.is_char_boundary(cut) {
                cut -= 1;
            }
            format!("{}...", notes[..cut].trim_end())
        } else {
            notes.to_string()
        };
        items.push(GameNewsItem {
            title: format!("Runner: {name} ({approach})"),
            date_label: "Local Recipe".to_string(),
            summary,
            url,
            source: "ViceLauncher".to_string(),
        });
    }
    items
}

pub fn estimate_time_to_beat(
    genres: &[String],
    categories: &[String],
    size_bytes: u64,
) -> Option<TimeToBeat> {
    if genres.is_empty() && categories.is_empty() {
        return None;
    }
    let joined = genres
        .iter()
        .chain(categories.iter())
        .map(|s| s.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    let is_endless = joined.contains("massively multiplayer")
        || joined.contains("mmo")
        || joined.contains("competitive")
        || (joined.contains("multiplayer")
            && !joined.contains("single-player")
            && !joined.contains("singleplayer"));

    if is_endless {
        return Some(TimeToBeat {
            main_hours: 0,
            extra_hours: 0,
            completionist_hours: 0,
            label: "Endless / Multiplayer (session-based)".to_string(),
        });
    }

    let (mut main_h, mut extra_h, mut comp_h) = if joined.contains("rpg")
        || joined.contains("role-playing")
    {
        (35u32, 62u32, 110u32)
    } else if joined.contains("strategy") || joined.contains("simulation") {
        (24, 55, 120)
    } else if joined.contains("adventure") || joined.contains("action") {
        (14, 24, 42)
    } else if joined.contains("shooter") || joined.contains("fps") {
        (10, 16, 28)
    } else if joined.contains("indie") || joined.contains("puzzle") || joined.contains("platformer")
    {
        (6, 11, 18)
    } else {
        (12, 20, 36)
    };

    // Scale modestly for massive AAA open-world installs (>60 GB)
    let gb = size_bytes / (1024 * 1024 * 1024);
    if gb >= 70 && main_h < 28 {
        main_h += 10;
        extra_h += 18;
        comp_h += 35;
    }

    Some(TimeToBeat {
        main_hours: main_h,
        extra_hours: extra_h,
        completionist_hours: comp_h,
        label: format!("Est. ~{main_h}h Main · ~{extra_h}h Extra · ~{comp_h}h 100%"),
    })
}

// ---------------- ADJUSTED SPEC FIT ENGINE ----------------

#[derive(Debug, Clone)]
pub struct AdjustedFit {
    pub verdict: String,
    pub verdict_rgb: [u8; 3],
    pub suggested_preset: String,
    pub notes: Vec<String>,
}

pub fn estimate_gpu_tier(name: &str) -> u8 {
    let low = name.to_ascii_lowercase();
    if low.contains("5090") || low.contains("5080") || low.contains("4090") {
        10
    } else if low.contains("5070")
        || low.contains("4080")
        || low.contains("7900 xtx")
        || low.contains("9070 xt")
    {
        9
    } else if low.contains("4070 ti")
        || low.contains("4070 super")
        || low.contains("5060 ti")
        || low.contains("7900 xt")
        || low.contains("3090")
    {
        8
    } else if low.contains("4070")
        || low.contains("3080")
        || low.contains("7800 xt")
        || low.contains("6950")
        || low.contains("6900")
    {
        7
    } else if low.contains("4060")
        || low.contains("3070")
        || low.contains("7700")
        || low.contains("6800")
        || low.contains("2080")
    {
        6
    } else if low.contains("3060")
        || low.contains("2070")
        || low.contains("2060")
        || low.contains("6700")
        || low.contains("6600")
        || low.contains("arc b")
        || low.contains("arc a7")
    {
        5
    } else if low.contains("1660")
        || low.contains("1080")
        || low.contains("1070")
        || low.contains("5700")
        || low.contains("rx 590")
        || low.contains("rx 580")
    {
        4
    } else if low.contains("1650")
        || low.contains("1060")
        || low.contains("1050")
        || low.contains("970")
        || low.contains("960")
        || low.contains("rx 570")
    {
        3
    } else if low.contains("uhd")
        || low.contains("iris")
        || low.contains("vega")
        || low.contains("radeon graphics")
    {
        2
    } else {
        5
    }
}

fn parse_size_unit_gb(line: &str) -> Option<u32> {
    // Scan `<number> <unit>` pairs so "64-bit OS, 16 GB RAM" -> 16 GB and "256 MB" -> 1 GB
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            let mut has_dot = false;
            while i < chars.len()
                && (chars[i].is_ascii_digit() || (chars[i] == '.' && !has_dot))
            {
                if chars[i] == '.' {
                    has_dot = true;
                }
                i += 1;
            }
            let num_str: String = chars[start..i].iter().collect();
            let mut j = i;
            while j < chars.len() && chars[j].is_ascii_whitespace() {
                j += 1;
            }
            let unit: String = chars[j..chars.len().min(j + 2)].iter().collect();
            if let Ok(val) = num_str.parse::<f32>()
                && val > 0.0
            {
                if unit == "tb" {
                    return Some((val * 1024.0).round() as u32);
                } else if unit == "gb" {
                    return Some(val.ceil() as u32);
                } else if unit == "mb" {
                    return Some((val / 1024.0).ceil().max(1.0) as u32);
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

pub fn parse_ram_gb(text: &str) -> Option<u32> {
    let low = text.to_ascii_lowercase();
    for line in low.lines() {
        if line.contains("vram") || line.contains("graphics") || line.contains("video") {
            continue;
        }
        let is_mem_line = line.contains("memory")
            || line.starts_with("ram")
            || line.contains(" ram")
            || line.contains("ram:");
        if is_mem_line
            && let Some(gb) = parse_size_unit_gb(line)
            && gb <= 256
        {
            return Some(gb);
        }
    }
    None
}

pub fn parse_storage_gb(text: &str) -> Option<u32> {
    let low = text.to_ascii_lowercase();
    for line in low.lines() {
        let kw_pos = ["storage", "hard drive", "disk space", "available space", "hd space"]
            .iter()
            .filter_map(|kw| line.find(kw))
            .min();
        if let Some(pos) = kw_pos
            && let Some(gb) = parse_size_unit_gb(&line[pos..])
            && gb <= 4096
        {
            return Some(gb);
        }
    }
    None
}

fn required_gpu_tier_from_text(text: &str) -> Option<u8> {
    if text.trim().is_empty() {
        return None;
    }
    let low = text.to_ascii_lowercase();
    for line in low.lines() {
        if line.contains("graphics") || line.contains("video card") || line.contains("gpu") {
            return estimate_gpu_tier_opt(line);
        }
    }
    None
}

pub fn estimate_gpu_tier_opt(name: &str) -> Option<u8> {
    let low = name.to_ascii_lowercase();
    if low.contains("rtx 5090") || low.contains("rtx 5080") || low.contains("rtx 4090") {
        Some(10)
    } else if low.contains("rtx 5070")
        || low.contains("rtx 4080")
        || low.contains("7900 xtx")
        || low.contains("9070 xt")
    {
        Some(9)
    } else if low.contains("4070 ti")
        || low.contains("4070 super")
        || low.contains("5060 ti")
        || low.contains("7900 xt")
        || low.contains("rtx 3090")
    {
        Some(8)
    } else if low.contains("rtx 4070")
        || low.contains("rtx 3080")
        || low.contains("7800 xt")
        || low.contains("rx 6950")
        || low.contains("rx 6900")
    {
        Some(7)
    } else if low.contains("rtx 4060")
        || low.contains("rtx 3070")
        || low.contains("rx 7700")
        || low.contains("rx 6800")
        || low.contains("rtx 2080")
    {
        Some(6)
    } else if low.contains("rtx 3060")
        || low.contains("rtx 2070")
        || low.contains("rtx 2060")
        || low.contains("rx 6700")
        || low.contains("rx 6600")
        || low.contains("arc b")
        || low.contains("arc a7")
    {
        Some(5)
    } else if low.contains("1660")
        || low.contains("gtx 1080")
        || low.contains("gtx 1070")
        || low.contains("rx 5700")
        || low.contains("rx 590")
        || low.contains("rx 580")
    {
        Some(4)
    } else if low.contains("1650")
        || low.contains("gtx 1060")
        || low.contains("gtx 1050")
        || low.contains("gtx 970")
        || low.contains("gtx 960")
        || low.contains("gtx 750")
        || low.contains("rx 570")
        || low.contains("rx 480")
    {
        Some(3)
    } else if low.contains("uhd")
        || low.contains("iris")
        || low.contains("vega")
        || low.contains("radeon graphics")
        || low.contains("hd 4000")
        || low.contains("8800 gt")
        || low.contains("gtx 6")
        || low.contains("gtx 5")
        || low.contains("gtx 4")
    {
        Some(2)
    } else {
        None
    }
}

pub fn compute_adjusted_fit(
    hw: &HardwareProfile,
    info: &CachedGameInfo,
    game: &GameEntry,
    drives: &[DriveInfo],
) -> AdjustedFit {
    let min_ram = parse_ram_gb(&info.raw_min_text);
    let rec_ram = parse_ram_gb(&info.raw_rec_text);
    let req_storage =
        parse_storage_gb(&info.raw_rec_text).or_else(|| parse_storage_gb(&info.raw_min_text));
    let min_gpu = required_gpu_tier_from_text(&info.raw_min_text);
    let rec_gpu = required_gpu_tier_from_text(&info.raw_rec_text);

    let drive_free_gb = drives
        .iter()
        .find(|d| d.letter.eq_ignore_ascii_case(&game.drive))
        .map(|d| (d.free_bytes / (1024 * 1024 * 1024)) as u32);

    let mut notes = Vec::new();
    let mut meets_rec = true;
    let mut meets_min = true;
    let mut had_any_spec = false;

    if let Some(rr) = rec_ram {
        had_any_spec = true;
        if hw.ram_gb >= rr {
            notes.push(format!(
                "RAM: {} GB installed vs {} GB recommended (OK)",
                hw.ram_gb, rr
            ));
        } else {
            meets_rec = false;
            notes.push(format!(
                "RAM: {} GB installed vs {} GB recommended (tight)",
                hw.ram_gb, rr
            ));
        }
    }
    if let Some(mr) = min_ram {
        had_any_spec = true;
        if hw.ram_gb < mr {
            meets_min = false;
        }
    }

    if let Some(rg) = rec_gpu {
        had_any_spec = true;
        if hw.gpu_tier >= rg {
            notes.push(format!(
                "GPU: {} exceeds recommended class (tier {}/{})",
                hw.gpu_name, hw.gpu_tier, rg
            ));
        } else {
            meets_rec = false;
            notes.push(format!(
                "GPU: {} below recommended class (tier {}/{})",
                hw.gpu_name, hw.gpu_tier, rg
            ));
        }
    }
    if let Some(mg) = min_gpu {
        had_any_spec = true;
        if hw.gpu_tier < mg {
            meets_min = false;
        }
    }

    if let (Some(need_gb), Some(free_gb)) = (req_storage, drive_free_gb) {
        had_any_spec = true;
        if free_gb >= need_gb {
            notes.push(format!(
                "Disk ({}): {} GB free vs ~{} GB spec",
                game.drive, free_gb, need_gb
            ));
        } else {
            notes.push(format!(
                "Disk ({}): only {} GB free vs ~{} GB spec",
                game.drive, free_gb, need_gb
            ));
        }
    }

    if !had_any_spec {
        return AdjustedFit {
            verdict: "Review Manually".to_string(),
            verdict_rgb: [164, 174, 190],
            suggested_preset: format!(
                "System ready ({} · {} GB RAM · {} threads)",
                hw.gpu_name, hw.ram_gb, hw.cpu_cores
            ),
            notes: vec!["No structured PC requirements returned for this title.".to_string()],
        };
    }

    let (verdict, verdict_rgb, suggested_preset) = if !meets_min {
        (
            "Below Minimum",
            [246, 108, 108],
            "Adjusted: 720p-1080p Low, upscaling recommended.".to_string(),
        )
    } else if !meets_rec {
        (
            "Meets Minimum",
            [246, 194, 88],
            "Adjusted: 1080p Medium, cap 60 FPS for steady frametimes.".to_string(),
        )
    } else if hw.gpu_tier >= rec_gpu.unwrap_or(5).saturating_add(2) {
        (
            "Exceeds Recommended",
            [86, 236, 158],
            "Adjusted: 1440p / 4K High-Ultra expected smooth.".to_string(),
        )
    } else {
        (
            "Meets Recommended",
            [108, 224, 255],
            "Adjusted: 1080p / 1440p High targeting 60+ FPS.".to_string(),
        )
    };

    AdjustedFit {
        verdict: verdict.to_string(),
        verdict_rgb,
        suggested_preset,
        notes,
    }
}
