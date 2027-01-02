use crate::models::{GameEntry, GameSource};
use crate::net::{download_bytes, get_json as net_get_json};
use crate::storage::fnv1a_hex;
use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

static ICON_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
const MAX_DOWNLOAD_BYTES: u64 = 12 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtSlot {
    Cover,
    Hero,
    Logo,
}

pub struct ArtRequest {
    pub key: String,
    pub path: Option<PathBuf>,
    pub exe_for_icon: Option<PathBuf>,
    pub slot: ArtSlot,
    pub cache_dir: PathBuf,
    pub generation: u64,
}

pub struct ArtLoaded {
    pub key: String,
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
    pub dominant_rgb: [u8; 3],
    pub extracted_icon_path: Option<String>,
    pub generation: u64,
}

pub struct SgdbFetchResult {
    pub game_id: String,
    pub cover_path: Option<String>,
    pub hero_path: Option<String>,
    pub error: Option<String>,
}

pub struct ArtManager {
    textures: HashMap<String, (TextureHandle, [u8; 3])>,
    lru: VecDeque<String>,
    pending: HashSet<String>,
    failed: HashSet<String>,
    req_tx: Sender<ArtRequest>,
    res_rx: Receiver<ArtLoaded>,
    sgdb_tx: Sender<SgdbFetchResult>,
    pub sgdb_rx: Receiver<SgdbFetchResult>,
    sgdb_inflight: HashSet<String>,
    cache_dir: PathBuf,
    max_textures: usize,
    generation: u64,
    key_generations: HashMap<String, u64>,
    pub extracted_icons: HashMap<String, String>,
}

impl ArtManager {
    pub fn new(cache_dir: PathBuf) -> Self {
        let (req_tx, req_rx) = unbounded::<ArtRequest>();
        let (res_tx, res_rx) = unbounded::<ArtLoaded>();
        let (sgdb_tx, sgdb_rx) = unbounded::<SgdbFetchResult>();

        // 2 lightweight background workers keep UI smooth and memory low
        for _ in 0..2 {
            let rx = req_rx.clone();
            let tx = res_tx.clone();
            thread::spawn(move || {
                while let Ok(req) = rx.recv() {
                    if let Some(loaded) = process_art_request(req) {
                        let _ = tx.send(loaded);
                    }
                }
            });
        }

        Self {
            textures: HashMap::new(),
            lru: VecDeque::new(),
            pending: HashSet::new(),
            failed: HashSet::new(),
            req_tx,
            res_rx,
            sgdb_tx,
            sgdb_rx,
            sgdb_inflight: HashSet::new(),
            cache_dir,
            max_textures: 112,
            generation: 1,
            key_generations: HashMap::new(),
            extracted_icons: HashMap::new(),
        }
    }

    pub fn loaded_count(&self) -> usize {
        self.textures.len()
    }

    /// Return a vibrant Obsidian-friendly accent color derived from a game's hero or cover art.
    pub fn get_adaptive_accent(&self, game_id: &str) -> Option<[u8; 3]> {
        let raw = self
            .textures
            .get(&format!("hero:{game_id}"))
            .or_else(|| self.textures.get(&format!("cov:{game_id}")))
            .map(|(_, dom)| *dom)?;
        Some(boost_accent_rgb(raw))
    }

    /// Load a local screenshot/capture thumbnail asynchronously using the shared LRU cache.
    pub fn get_capture_thumb(&mut self, path: &Path) -> Option<&TextureHandle> {
        let key = format!("cap:{}", fnv1a_hex(&path.to_string_lossy().to_lowercase()));
        if self.textures.contains_key(&key) {
            self.touch_lru(&key);
            return self.textures.get(&key).map(|(h, _)| h);
        }
        if !self.pending.contains(&key) && !self.failed.contains(&key) {
            self.pending.insert(key.clone());
            let cur_gen = self.key_gen(&key);
            let _ = self.req_tx.send(ArtRequest {
                key,
                path: Some(path.to_path_buf()),
                exe_for_icon: None,
                slot: ArtSlot::Cover,
                cache_dir: self.cache_dir.clone(),
                generation: cur_gen,
            });
        }
        None
    }

    fn key_gen(&self, key: &str) -> u64 {
        self.key_generations
            .get(key)
            .copied()
            .unwrap_or(self.generation)
    }

    pub fn clear_memory_cache(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.key_generations.clear();
        self.textures.clear();
        self.lru.clear();
        self.pending.clear();
        self.failed.clear();
    }

    pub fn mark_sgdb_done(&mut self, game_id: &str) {
        self.sgdb_inflight.remove(game_id);
    }

    fn touch_lru(&mut self, key: &str) {
        if self.lru.back().map(|s| s.as_str()) == Some(key) {
            return;
        }
        if let Some(pos) = self.lru.iter().position(|k| k == key)
            && let Some(k) = self.lru.remove(pos)
        {
            self.lru.push_back(k);
        }
    }

    pub fn drain_loaded(&mut self, ctx: &egui::Context) -> bool {
        // Cap per-frame GPU texture uploads to keep 60+ FPS stutter-free during rapid scrolling
        let mut any = false;
        let mut uploaded = 0usize;
        while uploaded < 4
            && let Ok(item) = self.res_rx.try_recv()
        {
            // Ignore stale in-flight decodes from before clear_memory_cache / invalidate_game
            if item.generation != self.key_gen(&item.key) {
                continue;
            }
            self.pending.remove(&item.key);
            if let Some(icon_path) = item.extracted_icon_path {
                self.extracted_icons.insert(item.key.clone(), icon_path);
            }
            if item.rgba.is_empty() || item.size[0] == 0 || item.size[1] == 0 {
                self.failed.insert(item.key);
                continue;
            }
            let image = ColorImage::from_rgba_unmultiplied(item.size, &item.rgba);
            let handle = ctx.load_texture(item.key.clone(), image, TextureOptions::LINEAR);
            self.insert_lru(item.key, handle, item.dominant_rgb);
            any = true;
            uploaded += 1;
        }
        any
    }

    fn insert_lru(&mut self, key: String, handle: TextureHandle, dominant: [u8; 3]) {
        if self.textures.contains_key(&key) {
            self.lru.retain(|k| k != &key);
        } else if self.textures.len() >= self.max_textures
            && let Some(oldest) = self.lru.pop_front()
        {
            self.textures.remove(&oldest);
        }
        self.lru.push_back(key.clone());
        self.textures.insert(key, (handle, dominant));
    }

    pub fn get_cover(&mut self, game: &GameEntry) -> Option<(&TextureHandle, [u8; 3])> {
        let key = format!("cov:{}", game.id);
        if self.textures.contains_key(&key) {
            self.touch_lru(&key);
            return self.textures.get(&key).map(|(h, dom)| (h, *dom));
        }
        if !self.pending.contains(&key) && !self.failed.contains(&key) {
            let path = game
                .cover_path
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .or_else(|| {
                    game.icon_path
                        .as_deref()
                        .map(PathBuf::from)
                        .filter(|p| p.exists())
                });
            let exe = game
                .exe_path
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.exists());
            if path.is_some() || exe.is_some() {
                self.pending.insert(key.clone());
                let cur_gen = self.key_gen(&key);
                let _ = self.req_tx.send(ArtRequest {
                    key,
                    path,
                    exe_for_icon: exe,
                    slot: ArtSlot::Cover,
                    cache_dir: self.cache_dir.clone(),
                    generation: cur_gen,
                });
            } else {
                self.failed.insert(key);
            }
        }
        None
    }

    pub fn get_hero(&mut self, game: &GameEntry) -> Option<(&TextureHandle, [u8; 3])> {
        let key = format!("hero:{}", game.id);
        if self.textures.contains_key(&key) {
            self.touch_lru(&key);
            return self.textures.get(&key).map(|(h, dom)| (h, *dom));
        }
        if !self.pending.contains(&key) && !self.failed.contains(&key) {
            let path = game
                .hero_path
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .or_else(|| {
                    game.cover_path
                        .as_deref()
                        .map(PathBuf::from)
                        .filter(|p| p.exists())
                });
            if path.is_some() {
                self.pending.insert(key.clone());
                let cur_gen = self.key_gen(&key);
                let _ = self.req_tx.send(ArtRequest {
                    key,
                    path,
                    exe_for_icon: None,
                    slot: ArtSlot::Hero,
                    cache_dir: self.cache_dir.clone(),
                    generation: cur_gen,
                });
            } else {
                self.failed.insert(key);
            }
        }
        None
    }

    /// Asynchronously load a game's floating transparent title logo (for Hero Spotlight & Immersive Mode).
    pub fn get_logo(&mut self, game: &GameEntry) -> Option<&TextureHandle> {
        let key = format!("logo:{}", game.id);
        if self.textures.contains_key(&key) {
            self.touch_lru(&key);
            return self.textures.get(&key).map(|(h, _)| h);
        }
        if !self.pending.contains(&key) && !self.failed.contains(&key) {
            let path = game
                .logo_path
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.is_file());
            if path.is_some() {
                self.pending.insert(key.clone());
                let cur_gen = self.key_gen(&key);
                let _ = self.req_tx.send(ArtRequest {
                    key,
                    path,
                    exe_for_icon: None,
                    slot: ArtSlot::Logo,
                    cache_dir: self.cache_dir.clone(),
                    generation: cur_gen,
                });
            } else {
                self.failed.insert(key);
            }
        }
        None
    }

    pub fn invalidate_game(&mut self, game_id: &str) {
        self.generation = self.generation.wrapping_add(1);
        for prefix in ["cov:", "hero:", "icon:", "logo:"] {
            let key = format!("{prefix}{game_id}");
            let next_g = self.key_gen(&key).wrapping_add(1);
            self.key_generations.insert(key.clone(), next_g);
            self.textures.remove(&key);
            self.lru.retain(|k| k != &key);
            self.pending.remove(&key);
            self.failed.remove(&key);
        }
    }

    pub fn fetch_steamgriddb(&mut self, game: &GameEntry, api_key: &str) -> bool {
        if self.sgdb_inflight.len() >= 4 || !self.sgdb_inflight.insert(game.id.clone()) {
            return false;
        }
        let tx = self.sgdb_tx.clone();
        let game_id = game.id.clone();
        let title = game.title.clone();
        let steam_id = if game.source == GameSource::Steam {
            game.source_id.clone()
        } else {
            None
        };
        let api_key = api_key.trim().to_string();
        let cache_dir = self.cache_dir.clone();

        thread::spawn(move || {
            let res = fetch_sgdb_sync(&game_id, &title, steam_id.as_deref(), &api_key, &cache_dir);
            let _ = tx.send(res);
        });
        true
    }
}

fn process_art_request(req: ArtRequest) -> Option<ArtLoaded> {
    let mut extracted_icon_path = None;
    let img_path = if let Some(p) = req.path {
        p
    } else {
        let exe = req.exe_for_icon?;
        let cache_name = format!(
            "icon_{}.png",
            fnv1a_hex(&exe.to_string_lossy().to_lowercase())
        );
        let out_path = req.cache_dir.join(cache_name);
        if !out_path.exists() {
            if extract_exe_icon_to_png(&exe, &out_path) {
                extracted_icon_path = Some(out_path.to_string_lossy().to_string());
                out_path
            } else {
                return Some(ArtLoaded {
                    key: req.key,
                    size: [0, 0],
                    rgba: Vec::new(),
                    dominant_rgb: [108, 224, 255],
                    extracted_icon_path: None,
                    generation: req.generation,
                });
            }
        } else {
            extracted_icon_path = Some(out_path.to_string_lossy().to_string());
            out_path
        }
    };

    let decoded = (|| -> Option<image::DynamicImage> {
        let mut reader = image::ImageReader::open(&img_path)
            .ok()?
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        reader.decode().ok()
    })();

    let Some(decoded) = decoded else {
        return Some(ArtLoaded {
            key: req.key,
            size: [0, 0],
            rgba: Vec::new(),
            dominant_rgb: [108, 224, 255],
            extracted_icon_path,
            generation: req.generation,
        });
    };

    let (max_w, max_h) = match req.slot {
        ArtSlot::Cover => (320u32, 480u32),
        ArtSlot::Hero => (960u32, 540u32),
        ArtSlot::Logo => (480u32, 220u32),
    };

    let resized = if decoded.width() > max_w || decoded.height() > max_h {
        decoded.resize(max_w, max_h, FilterType::Triangle)
    } else {
        decoded
    };
    let rgba_img = resized.to_rgba8();
    let dominant_rgb = sample_dominant_accent(&rgba_img);
    let size = [rgba_img.width() as usize, rgba_img.height() as usize];

    Some(ArtLoaded {
        key: req.key,
        size,
        rgba: rgba_img.into_raw(),
        dominant_rgb,
        extracted_icon_path,
        generation: req.generation,
    })
}

fn sample_dominant_accent(img: &image::RgbaImage) -> [u8; 3] {
    let mut r_sum = 0.0f32;
    let mut g_sum = 0.0f32;
    let mut b_sum = 0.0f32;
    let mut w_sum = 0.0f32;

    let step_x = (img.width() / 24).max(1);
    let step_y = (img.height() / 24).max(1);
    for y in (0..img.height()).step_by(step_y as usize) {
        for x in (0..img.width()).step_by(step_x as usize) {
            let p = img.get_pixel(x, y);
            if p[3] < 120 {
                continue;
            }
            let r = p[0] as f32 / 255.0;
            let g = p[1] as f32 / 255.0;
            let b = p[2] as f32 / 255.0;
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            let sat = if max > 0.001 { (max - min) / max } else { 0.0 };
            let lum = 0.299 * r + 0.587 * g + 0.114 * b;
            // Bias towards vibrant mid-tone colors so dark backgrounds don't wash out
            let weight = (sat * 2.5 + 0.15) * (1.0 - (lum - 0.5).abs() * 1.4).max(0.1);
            r_sum += r * weight;
            g_sum += g * weight;
            b_sum += b * weight;
            w_sum += weight;
        }
    }

    if w_sum <= 0.001 {
        return [108, 224, 255];
    }
    [
        ((r_sum / w_sum).clamp(0.0, 1.0) * 255.0) as u8,
        ((g_sum / w_sum).clamp(0.0, 1.0) * 255.0) as u8,
        ((b_sum / w_sum).clamp(0.0, 1.0) * 255.0) as u8,
    ]
}

fn fetch_sgdb_sync(
    game_id: &str,
    title: &str,
    steam_id: Option<&str>,
    api_key: &str,
    cache_dir: &Path,
) -> SgdbFetchResult {
    if api_key.is_empty() {
        return SgdbFetchResult {
            game_id: game_id.to_string(),
            cover_path: None,
            hero_path: None,
            error: Some("Enter a SteamGridDB API key in Settings first.".to_string()),
        };
    }
    let auth = format!("Bearer {api_key}");

    let sgdb_game_id: Option<u64> = if let Some(sid) = steam_id {
        let url = format!("https://www.steamgriddb.com/api/v2/games/steam/{sid}");
        get_json(&url, &auth).and_then(|v| v.get("data")?.get("id")?.as_u64())
    } else {
        let encoded = url_encode(title);
        let url = format!("https://www.steamgriddb.com/api/v2/search/autocomplete/{encoded}");
        get_json(&url, &auth).and_then(|v| v.get("data")?.as_array()?.first()?.get("id")?.as_u64())
    };

    let Some(sgdb_id) = sgdb_game_id else {
        return SgdbFetchResult {
            game_id: game_id.to_string(),
            cover_path: None,
            hero_path: None,
            error: Some(format!("No SteamGridDB match found for '{title}'.")),
        };
    };

    let mut cover_path = None;
    let mut hero_path = None;

    // Portrait grid (600x900)
    let grids_url = format!(
        "https://www.steamgriddb.com/api/v2/grids/game/{sgdb_id}?dimensions=600x900&types=static"
    );
    if let Some(img_url) = get_json(&grids_url, &auth).and_then(|v| {
        v.get("data")?
            .as_array()?
            .first()?
            .get("url")?
            .as_str()
            .map(|s| s.to_string())
    }) {
        let out = cache_dir.join(format!("sgdb_cover_{}.png", fnv1a_hex(game_id)));
        if download_image_to_png(&img_url, &out) {
            cover_path = Some(out.to_string_lossy().to_string());
        }
    }

    // Hero banner
    let hero_url = format!("https://www.steamgriddb.com/api/v2/heroes/game/{sgdb_id}?types=static");
    if let Some(img_url) = get_json(&hero_url, &auth).and_then(|v| {
        v.get("data")?
            .as_array()?
            .first()?
            .get("url")?
            .as_str()
            .map(|s| s.to_string())
    }) {
        let out = cache_dir.join(format!("sgdb_hero_{}.png", fnv1a_hex(game_id)));
        if download_image_to_png(&img_url, &out) {
            hero_path = Some(out.to_string_lossy().to_string());
        }
    }

    let err = if cover_path.is_none() && hero_path.is_none() {
        Some("SteamGridDB returned no artwork for this game.".to_string())
    } else {
        None
    };

    SgdbFetchResult {
        game_id: game_id.to_string(),
        cover_path,
        hero_path,
        error: err,
    }
}

fn get_json(url: &str, auth_header: &str) -> Option<Value> {
    net_get_json(url, Some(auth_header))
        .ok()
        .filter(|(status, _)| *status == 200)
        .map(|(_, v)| v)
}

fn download_image_to_png(url: &str, out_path: &Path) -> bool {
    let Ok(bytes) = download_bytes(url, MAX_DOWNLOAD_BYTES) else {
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
    save_png_atomic(&img.to_rgba8(), out_path)
}

fn save_png_atomic(img: &image::RgbaImage, out_path: &Path) -> bool {
    let seq = ICON_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let fname = out_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("img.png");
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = out_path.with_file_name(format!(".{fname}.{pid}.{seq}.tmp"));
    if img.save_with_format(&tmp, image::ImageFormat::Png).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    match std::fs::rename(&tmp, out_path) {
        Ok(()) => true,
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
            false
        }
    }
}

fn url_encode(input: &str) -> String {
    let mut out = String::new();
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(windows)]
fn extract_exe_icon_to_png(exe: &Path, out_path: &Path) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits, GetObjectW, SelectObject,
    };
    use windows_sys::Win32::UI::Shell::ExtractIconExW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

    let wide: Vec<u16> = OsStr::new(exe)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut large_icon = std::ptr::null_mut();
    let count =
        unsafe { ExtractIconExW(wide.as_ptr(), 0, &mut large_icon, std::ptr::null_mut(), 1) };
    if count == 0 || large_icon.is_null() {
        return false;
    }

    unsafe {
        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(large_icon, &mut info) == 0 {
            DestroyIcon(large_icon);
            return false;
        }
        let mut bm: BITMAP = std::mem::zeroed();
        if GetObjectW(
            info.hbmColor,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bm as *mut _ as *mut _,
        ) == 0
        {
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask);
            }
            DestroyIcon(large_icon);
            return false;
        }

        let w = bm.bmWidth.unsigned_abs().clamp(1, 512);
        let h = bm.bmHeight.unsigned_abs().clamp(1, 512);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [std::mem::zeroed()],
        };

        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask);
            }
            DestroyIcon(large_icon);
            return false;
        }
        // Per Win32 contract, the bitmap must NOT be selected into dc when calling GetDIBits.
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(
            dc,
            info.hbmColor,
            0,
            h,
            buf.as_mut_ptr() as *mut _,
            &mut bi,
            DIB_RGB_COLORS,
        );

        // Read the monochrome AND mask if the icon lacks an embedded alpha channel
        let mut mask_buf = vec![0u8; (w * h * 4) as usize];
        let mask_lines = if !info.hbmMask.is_null() {
            GetDIBits(
                dc,
                info.hbmMask,
                0,
                h,
                mask_buf.as_mut_ptr() as *mut _,
                &mut bi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        DeleteDC(dc);
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask);
        }
        DestroyIcon(large_icon);

        if lines == 0 {
            return false;
        }
        // BGRA -> RGBA
        let mut any_alpha = false;
        for chunk in buf.as_chunks_mut::<4>().0 {
            chunk.swap(0, 2);
            if chunk[3] != 0 {
                any_alpha = true;
            }
        }
        if !any_alpha {
            for (i, chunk) in buf.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let masked = mask_lines != 0 && mask_buf[i * 4] != 0;
                chunk[3] = if masked { 0 } else { 255 };
            }
        }
        let _ = SelectObject;
        image::RgbaImage::from_raw(w, h, buf).is_some_and(|img| save_png_atomic(&img, out_path))
    }
}

#[cfg(not(windows))]
fn extract_exe_icon_to_png(_exe: &Path, _out_path: &Path) -> bool {
    false
}

pub fn deterministic_card_gradient(title: &str, source: GameSource) -> (Color32, Color32) {
    let hash = fnv1a_hex(title);
    let b0 = u8::from_str_radix(&hash[0..2], 16).unwrap_or(64);
    let b1 = u8::from_str_radix(&hash[2..4], 16).unwrap_or(120);
    let badge = source.badge_rgb();
    let top = Color32::from_rgb(
        (badge[0] as u16 * 30 / 100 + (b0 % 34) as u16) as u8,
        (badge[1] as u16 * 26 / 100 + (b1 % 28) as u16) as u8,
        (badge[2] as u16 * 34 / 100 + ((b0 ^ b1) % 36) as u16) as u8,
    );
    let bot = Color32::from_rgb(12, 13, 18);
    (top, bot)
}

/// Lift dark/muted dominant cover colors so they read clearly as glowing accents on obsidian UI.
pub fn boost_accent_rgb(rgb: [u8; 3]) -> [u8; 3] {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let mut nr = r;
    let mut ng = g;
    let mut nb = b;

    // Lift very dark covers into a visible range
    if max_c < 0.42 {
        let scale = if max_c > 0.05 { 0.72 / max_c } else { 1.0 };
        nr = (nr * scale).min(1.0);
        ng = (ng * scale).min(1.0);
        nb = (nb * scale).min(1.0);
    }
    // Gently boost saturation if desaturated
    let sat = if max_c > 0.001 {
        (max_c - min_c) / max_c
    } else {
        0.0
    };
    if sat < 0.35 && max_c > 0.05 {
        let avg = (nr + ng + nb) / 3.0;
        nr = (avg + (nr - avg) * 1.45).clamp(0.18, 0.96);
        ng = (avg + (ng - avg) * 1.45).clamp(0.18, 0.96);
        nb = (avg + (nb - avg) * 1.45).clamp(0.18, 0.96);
    }
    [
        (nr * 255.0).round() as u8,
        (ng * 255.0).round() as u8,
        (nb * 255.0).round() as u8,
    ]
}
