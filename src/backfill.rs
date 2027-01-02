use crate::models::{GameEntry, GameSource};
use crate::net::{download_bytes, get_json};
use crate::storage::fnv1a_hex;
use crossbeam_channel::{Receiver, Sender, unbounded};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

const MAX_BYTES: u64 = 12 * 1024 * 1024;
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct BackfillItemResult {
    pub game_id: String,
    pub cover_path: Option<String>,
    pub hero_path: Option<String>,
    pub matched_steam_appid: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BackfillProgress {
    pub done: usize,
    pub total: usize,
    pub updated: usize,
    pub current_title: String,
    pub finished: bool,
}

pub enum BackfillMsg {
    Progress(BackfillProgress),
    Item(BackfillItemResult),
}

pub struct BackfillJob {
    pub rx: Receiver<BackfillMsg>,
    cancel: Arc<AtomicBool>,
}

impl BackfillJob {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub fn needs_art(game: &GameEntry) -> bool {
    let cov_ok = game
        .cover_path
        .as_deref()
        .is_some_and(|p| Path::new(p).is_file());
    let hero_ok = game
        .hero_path
        .as_deref()
        .is_some_and(|p| Path::new(p).is_file());
    !cov_ok || !hero_ok
}

pub fn start_backfill_job(
    games: Vec<GameEntry>,
    cache_dir: PathBuf,
    sgdb_api_key: String,
    skip_ids: &HashSet<String>,
) -> Option<BackfillJob> {
    let missing: Vec<GameEntry> = games
        .into_iter()
        .filter(|g| !skip_ids.contains(&g.id) && needs_art(g))
        .collect();
    if missing.is_empty() {
        return None;
    }
    let (tx, rx): (Sender<BackfillMsg>, Receiver<BackfillMsg>) = unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_cl = cancel.clone();

    thread::spawn(move || {
        let total = missing.len();
        let mut updated = 0usize;
        let mut done_count = 0usize;

        for (idx, g) in missing.iter().enumerate() {
            if cancel_cl.load(Ordering::Relaxed) {
                break;
            }
            done_count = idx + 1;
            let _ = tx.send(BackfillMsg::Progress(BackfillProgress {
                done: idx,
                total,
                updated,
                current_title: g.title.clone(),
                finished: false,
            }));

            let cov_missing = g
                .cover_path
                .as_deref()
                .is_none_or(|p| !Path::new(p).is_file());
            let hero_missing = g
                .hero_path
                .as_deref()
                .is_none_or(|p| !Path::new(p).is_file());

            let mut matched_appid: Option<String> = if g.source == GameSource::Steam {
                g.source_id
                    .clone()
                    .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
            } else {
                None
            };

            let query_title = crate::game_info::clean_query_title(&g.title);

            if matched_appid.is_none() {
                matched_appid = search_steam_appid(&query_title);
            }

            let mut new_cover = None;
            let mut new_hero = None;

            if let Some(ref appid) = matched_appid {
                if cov_missing {
                    let out = cache_dir.join(format!("bf_cov_{}.png", fnv1a_hex(&g.id)));
                    let candidates = [
                        format!(
                            "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900.jpg"
                        ),
                        format!(
                            "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/header.jpg"
                        ),
                    ];
                    for url in candidates {
                        if download_to_png(&url, &out) {
                            new_cover = Some(out.to_string_lossy().to_string());
                            break;
                        }
                    }
                }
                if hero_missing {
                    let out = cache_dir.join(format!("bf_hero_{}.png", fnv1a_hex(&g.id)));
                    let candidates = [
                        format!(
                            "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_hero.jpg"
                        ),
                        format!(
                            "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/page_bg_generated_v6b.jpg"
                        ),
                    ];
                    for url in candidates {
                        if download_to_png(&url, &out) {
                            new_hero = Some(out.to_string_lossy().to_string());
                            break;
                        }
                    }
                }
            }

            if !sgdb_api_key.trim().is_empty()
                && ((cov_missing && new_cover.is_none()) || (hero_missing && new_hero.is_none()))
            {
                let (sc, sh) = fetch_sgdb_pair(
                    &g.id,
                    &query_title,
                    matched_appid.as_deref(),
                    sgdb_api_key.trim(),
                    &cache_dir,
                );
                if new_cover.is_none() {
                    new_cover = sc;
                }
                if new_hero.is_none() {
                    new_hero = sh;
                }
            }

            // Free zero-key Wikipedia cover fallback for non-Steam games
            if cov_missing
                && new_cover.is_none()
                && !query_title.is_empty()
                && let Some(wiki) = crate::game_info::fetch_wikipedia_summary(&query_title)
                && let Some(img_url) = wiki.image_url
            {
                let out = cache_dir.join(format!("bf_wiki_{}.png", fnv1a_hex(&g.id)));
                if download_to_png(&img_url, &out) {
                    new_cover = Some(out.to_string_lossy().to_string());
                }
            }

            if new_cover.is_some() || new_hero.is_some() {
                updated += 1;
            }
            let _ = tx.send(BackfillMsg::Item(BackfillItemResult {
                game_id: g.id.clone(),
                cover_path: new_cover,
                hero_path: new_hero,
                matched_steam_appid: matched_appid,
            }));

            if !cancel_cl.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(160));
            }
        }

        let _ = tx.send(BackfillMsg::Progress(BackfillProgress {
            done: done_count,
            total,
            updated,
            current_title: String::new(),
            finished: true,
        }));
    });

    Some(BackfillJob { rx, cancel })
}

pub fn search_steam_appid(title: &str) -> Option<String> {
    let encoded = crate::launcher::url_encode_segment(title.trim());
    if encoded.is_empty() {
        return None;
    }
    let url =
        format!("https://store.steampowered.com/api/storesearch/?term={encoded}&l=english&cc=US");
    let (status, json) = get_json(&url, None).ok()?;
    if status != 200 {
        return None;
    }
    let items = json.get("items")?.as_array()?;
    let target_norm = normalize_title(title);
    let mut best: Option<(f32, String)> = None;
    for item in items.iter().take(6) {
        if let Some(kind) = item.get("type").and_then(|v| v.as_str())
            && !kind.eq_ignore_ascii_case("app")
        {
            continue;
        }
        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let Some(id) = item.get("id").and_then(|v| v.as_u64()) else {
            continue;
        };
        let sim = title_similarity(&target_norm, &normalize_title(name));
        if sim >= 0.72 && best.as_ref().is_none_or(|(b, _)| sim > *b) {
            best = Some((sim, id.to_string()));
        }
    }
    best.map(|(_, id)| id)
}

pub fn normalize_title(s: &str) -> String {
    s.to_ascii_lowercase()
        .replace(
            [':', '-', '_', '\'', '!', '?', '.', '(', ')', '[', ']'],
            " ",
        )
        .split_whitespace()
        .filter(|w| {
            !matches!(
                *w,
                "the" | "edition" | "definitive" | "goty" | "remastered" | "enhanced"
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn title_similarity(a: &str, b: &str) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let ta: HashSet<&str> = a.split_whitespace().collect();
    let tb: HashSet<&str> = b.split_whitespace().collect();
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let inter = ta.intersection(&tb).count() as f32;
    let union = ta.union(&tb).count() as f32;
    inter / union
}

fn fetch_sgdb_pair(
    game_id: &str,
    title: &str,
    steam_appid: Option<&str>,
    api_key: &str,
    cache_dir: &Path,
) -> (Option<String>, Option<String>) {
    let auth = format!("Bearer {api_key}");
    let sgdb_id = if let Some(sid) = steam_appid {
        get_json(
            &format!("https://www.steamgriddb.com/api/v2/games/steam/{sid}"),
            Some(&auth),
        )
        .ok()
        .filter(|(s, _)| *s == 200)
        .and_then(|(_, v)| v.get("data")?.get("id")?.as_u64())
    } else {
        let enc = crate::launcher::url_encode_segment(title);
        get_json(
            &format!("https://www.steamgriddb.com/api/v2/search/autocomplete/{enc}"),
            Some(&auth),
        )
        .ok()
        .filter(|(s, _)| *s == 200)
        .and_then(|(_, v)| v.get("data")?.as_array()?.first()?.get("id")?.as_u64())
    };
    let Some(id) = sgdb_id else {
        return (None, None);
    };
    let mut cov = None;
    let mut hero = None;
    if let Some(u) = get_json(
        &format!(
            "https://www.steamgriddb.com/api/v2/grids/game/{id}?dimensions=600x900&types=static"
        ),
        Some(&auth),
    )
    .ok()
    .filter(|(s, _)| *s == 200)
    .and_then(|(_, v)| {
        v.get("data")?
            .as_array()?
            .first()?
            .get("url")?
            .as_str()
            .map(|s| s.to_string())
    }) {
        let out = cache_dir.join(format!("sgdb_cov_{}.png", fnv1a_hex(game_id)));
        if download_to_png(&u, &out) {
            cov = Some(out.to_string_lossy().to_string());
        }
    }
    if let Some(u) = get_json(
        &format!("https://www.steamgriddb.com/api/v2/heroes/game/{id}?types=static"),
        Some(&auth),
    )
    .ok()
    .filter(|(s, _)| *s == 200)
    .and_then(|(_, v)| {
        v.get("data")?
            .as_array()?
            .first()?
            .get("url")?
            .as_str()
            .map(|s| s.to_string())
    }) {
        let out = cache_dir.join(format!("sgdb_hero_{}.png", fnv1a_hex(game_id)));
        if download_to_png(&u, &out) {
            hero = Some(out.to_string_lossy().to_string());
        }
    }
    (cov, hero)
}

fn download_to_png(url: &str, out_path: &Path) -> bool {
    let Ok(bytes) = download_bytes(url, MAX_BYTES) else {
        return false;
    };
    let Ok(mut reader) =
        image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format()
    else {
        return false;
    };
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let Ok(img) = reader.decode() else {
        return false;
    };
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let fname = out_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("img.png");
    let tmp = out_path.with_file_name(format!(".{fname}.{pid}.{seq}.tmp"));
    if img
        .to_rgba8()
        .save_with_format(&tmp, image::ImageFormat::Png)
        .is_err()
    {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    match std::fs::rename(&tmp, out_path) {
        Ok(()) => true,
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
            out_path.exists()
        }
    }
}
