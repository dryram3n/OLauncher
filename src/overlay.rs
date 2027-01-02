//! Beta in-game overlay: click-through always-on-top HUD with live FPS, frame generation,
//! upscaler and hardware data, plus free game tips and quick lookup links.
//!
//! Live frame data comes from Intel PresentMon (free, open source, MIT). The helper is
//! optional; without it the overlay still shows hardware specs, module detection and tips.

use crate::game_info::{HardwareProfile, text_matches_language};
use crate::launcher::url_encode_segment;
use crate::models::{AppLanguage, OverlayAnchor, OverlayConfig, OverlayPreset};
use crate::net::{download_to_file, get_json};
use crate::storage::now_epoch;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const OVERLAY_HOTKEY_LABEL: &str = "Ctrl+Shift+O";
pub const PRESENTMON_FALLBACK_VERSION: &str = "2.6.1";
pub const PRESENTMON_FALLBACK_URL: &str =
    "https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/PresentMon-2.6.1-x64.exe";
pub const PRESENTMON_FALLBACK_SHA256: &str =
    "809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a";
pub const PRESENTMON_RELEASES_API: &str =
    "https://api.github.com/repos/GameTechDev/PresentMon/releases/latest";
pub const PRESENTMON_SESSION_NAME: &str = "OLauncherOverlay";
const MAX_RECENT_FRAMES: usize = 2400;
const RECENT_STATS_WINDOW: usize = 120;

// ---------------- Shared data model ----------------

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct OverlayTarget {
    pub game_id: String,
    pub title: String,
    pub pid: Option<u32>,
    pub exe_name: String,
    pub appid: Option<String>,
    pub drive: String,
    pub install_dir: String,
    pub session_started_epoch: Option<u64>,
    pub pinned_note: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct OverlayHardware {
    pub gpu: String,
    pub vram: String,
    pub gpu_driver: String,
    pub cpu: String,
    pub cpu_threads: usize,
    pub ram_total_gb: f32,
    pub ram_used_gb: f32,
    pub cpu_usage_pct: Option<f32>,
    pub gpu_usage_pct: Option<f32>,
    pub vram_used_gb: Option<f32>,
    pub display_w: u32,
    pub display_h: u32,
    pub refresh_hz: u32,
    pub os: String,
}

impl OverlayHardware {
    pub fn display_line(&self) -> String {
        if self.display_w == 0 || self.display_h == 0 {
            return "Unknown".to_string();
        }
        if self.refresh_hz > 0 {
            format!(
                "{}x{} @ {} Hz",
                self.display_w, self.display_h, self.refresh_hz
            )
        } else {
            format!("{}x{}", self.display_w, self.display_h)
        }
    }

    pub fn ram_line(&self) -> String {
        if self.ram_total_gb <= 0.0 {
            return "Unknown".to_string();
        }
        if self.ram_used_gb > 0.0 {
            format!("{:.1} / {:.0} GB", self.ram_used_gb, self.ram_total_gb)
        } else {
            format!("{:.0} GB", self.ram_total_gb)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FpsSourceState {
    #[default]
    Idle,
    NotInstalled,
    Starting,
    Live,
    NoFrames,
    Error,
}

impl FpsSourceState {
    pub fn label(self) -> &'static str {
        match self {
            FpsSourceState::Idle => "Idle",
            FpsSourceState::NotInstalled => "Helper not installed",
            FpsSourceState::Starting => "Starting",
            FpsSourceState::Live => "Live",
            FpsSourceState::NoFrames => "No frames yet",
            FpsSourceState::Error => "Error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TechScanState {
    #[default]
    NotScanned,
    Ok,
    Denied,
    Unavailable,
}

impl TechScanState {
    pub fn label(self) -> &'static str {
        match self {
            TechScanState::NotScanned => "Not scanned",
            TechScanState::Ok => "Scanned",
            TechScanState::Denied => "Blocked (protected process)",
            TechScanState::Unavailable => "No active process",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct TechInfo {
    pub state: TechScanState,
    pub upscalers: Vec<String>,
    pub frame_gen: Vec<String>,
    pub modules_scanned: usize,
    pub note: String,
    pub scanned_pid: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct OverlayMetrics {
    pub fps: f32,
    pub fps_avg: f32,
    pub frametime_ms: f32,
    pub low_1pct: f32,
    pub low_01pct: f32,
    pub worst_ms: f32,
    pub best_ms: f32,
    pub sample_count: u64,
    pub session_secs: f32,
    pub generated_pct: f32,
    pub frame_gen_kind: String,
    pub frame_gen_active: bool,
    pub frame_gen_x: f32,
    pub dropped_recent: u32,
    pub present_mode: String,
    pub graph: Vec<f32>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct OverlayStatus {
    pub visible: bool,
    pub hotkey_ok: bool,
    pub etw_access_denied: bool,
    pub source: FpsSourceState,
    pub source_detail: String,
    pub presentmon_path: String,
    pub target_label: String,
    pub target_exe: String,
    pub target_pid: Option<u32>,
    pub tracked_game: bool,
    pub session_started_epoch: Option<u64>,
    pub pinned_note: Option<String>,
    pub metrics: OverlayMetrics,
    pub tech: TechInfo,
    pub live_tips: Vec<String>,
}

pub struct OverlayShared {
    pub config: OverlayConfig,
    pub accent: [u8; 3],
    pub accent_secondary: [u8; 3],
    pub bg: [u8; 3],
    pub text: [u8; 3],
    pub muted: [u8; 3],
    pub hardware: OverlayHardware,
    pub target: Option<OverlayTarget>,
    pub auto_game_running: bool,
    pub tips: Vec<String>,
    pub toggle_request: u32,
    pub status: OverlayStatus,
}

impl Default for OverlayShared {
    fn default() -> Self {
        Self {
            config: OverlayConfig::default(),
            accent: [136, 192, 208],
            accent_secondary: [139, 154, 212],
            bg: [14, 18, 22],
            text: [226, 234, 242],
            muted: [134, 150, 166],
            hardware: OverlayHardware::default(),
            target: None,
            auto_game_running: false,
            tips: Vec::new(),
            toggle_request: 0,
            status: OverlayStatus::default(),
        }
    }
}

// ---------------- Hardware probing ----------------

pub fn short_gpu_name(name: &str) -> String {
    let mut s = name.trim().to_string();
    let lower = s.to_ascii_lowercase();
    for prefix in [
        "nvidia geforce ",
        "nvidia ",
        "amd radeon ",
        "amd ",
        "intel(r) ",
        "intel ",
    ] {
        if lower.starts_with(prefix) && s.len() > prefix.len() {
            s = s[prefix.len()..].to_string();
            break;
        }
    }
    s.replace("(R)", "").replace("(TM)", "").trim().to_string()
}

pub fn short_cpu_name(name: &str) -> String {
    let mut s = name.replace("(R)", "").replace("(TM)", "");
    if let Some(pos) = s.find('@') {
        s = s[..pos].to_string();
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn format_vram(bytes: u64) -> String {
    if bytes == 0 {
        return String::new();
    }
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1.0 {
        format!("{:.0} GB", gb)
    } else {
        format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn probe_overlay_hardware(hw: &HardwareProfile) -> OverlayHardware {
    let mut out = OverlayHardware {
        gpu: hw.gpu_name.clone(),
        cpu: hw.cpu_name.clone(),
        cpu_threads: hw.cpu_cores,
        ram_total_gb: hw.ram_gb as f32,
        os: hw.os_name.clone(),
        ..Default::default()
    };
    #[cfg(windows)]
    win::fill_hardware(&mut out);
    #[cfg(not(windows))]
    {
        out.refresh_hz = 60;
    }
    if let Some((used, total)) = live_ram_used_gb() {
        out.ram_used_gb = used;
        if out.ram_total_gb <= 0.0 {
            out.ram_total_gb = total;
        }
    }
    out
}

pub fn live_ram_used_gb() -> Option<(f32, f32)> {
    #[cfg(windows)]
    {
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
        let ok = unsafe { GlobalMemoryStatusEx(&mut ms) };
        if ok != 0 && ms.ull_total_phys > 0 {
            let total = ms.ull_total_phys as f64 / (1024.0 * 1024.0 * 1024.0);
            let used = ms.ull_total_phys.saturating_sub(ms.ull_avail_phys) as f64
                / (1024.0 * 1024.0 * 1024.0);
            return Some((used as f32, total as f32));
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

// ---------------- PresentMon CSV parsing & FPS aggregation ----------------

#[derive(Debug, Clone, Default)]
pub struct PresentFrame {
    pub frame_time_ms: Option<f32>,
    pub frame_type: String,
    pub displayed: bool,
    pub present_mode: String,
}

#[derive(Debug, Clone, Default)]
pub struct CsvHeader {
    pub frame_time_idx: usize,
    pub frame_type_idx: Option<usize>,
    pub displayed_idx: Option<usize>,
    pub present_mode_idx: Option<usize>,
}

/// Decode PresentMon console text. Stdout CSV is UTF-8 (with BOM); stderr diagnostics are UTF-16LE.
pub fn decode_presentmon_console(bytes: &[u8]) -> String {
    let looks_utf16 = bytes.len() >= 2
        && (bytes.starts_with(&[0xFF, 0xFE])
            || bytes
                .iter()
                .skip(1)
                .step_by(2)
                .take(16)
                .filter(|b| **b == 0)
                .count()
                >= 3);
    if looks_utf16 {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let start = if units.first() == Some(&0xFEFF) { 1 } else { 0 };
        String::from_utf16_lossy(&units[start..])
    } else {
        String::from_utf8_lossy(bytes)
            .trim_start_matches('\u{feff}')
            .to_string()
    }
}

/// True only for console lines that describe a real PresentMon failure. Advisory warnings
/// (for example the elevated-privilege notice for short-lived processes) are not errors.
pub fn presentmon_line_is_error(line: &str) -> bool {
    let low = line.replace('\0', "").trim().to_ascii_lowercase();
    if low.is_empty() || low.starts_with("warning") {
        return false;
    }
    low.contains("error")
        || low.contains("failed")
        || low.contains("denied")
        || low.contains("unable")
        || low.contains("invalid argument")
        || low.contains("not recognized")
        || low.contains("not supported")
}

pub fn split_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => out.push(std::mem::take(&mut cur)),
            '\r' => {}
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Parse the CSV header emitted by PresentMon (`--output_stdout`).
pub fn parse_csv_header(line: &str) -> Option<CsvHeader> {
    let clean = line.trim_start_matches('\u{feff}').trim();
    if !clean.starts_with("Application,") {
        return None;
    }
    let cols = split_csv_line(clean);
    let pos = |name: &str| {
        cols.iter()
            .position(|c| c.trim().eq_ignore_ascii_case(name))
    };
    let frame_time_idx = pos("FrameTime").or_else(|| pos("MsBetweenPresents"))?;
    Some(CsvHeader {
        frame_time_idx,
        frame_type_idx: pos("FrameType"),
        // v2.x stdout uses "MsUntilDisplayed" ("NA" when the frame was not shown);
        // v1.x and some custom outputs use "DisplayedTime".
        displayed_idx: pos("DisplayedTime")
            .or_else(|| pos("MsUntilDisplayed"))
            .or_else(|| pos("MsBetweenDisplayChange")),
        present_mode_idx: pos("PresentMode"),
    })
}

pub fn parse_present_row(header: &CsvHeader, line: &str) -> Option<PresentFrame> {
    let cols = split_csv_line(line.trim());
    let frame_type = header
        .frame_type_idx
        .and_then(|i| cols.get(i))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let ft_raw = cols.get(header.frame_time_idx)?.trim();
    let ft_parsed = ft_raw.parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0 && *v <= 5000.0);
    let ft = ft_parsed.or_else(|| {
        if is_generated_frame_type(&frame_type) {
            header
                .displayed_idx
                .and_then(|i| cols.get(i))
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v > 0.0 && *v <= 5000.0)
        } else {
            None
        }
    })?;
    let displayed = match header.displayed_idx.and_then(|i| cols.get(i)) {
        Some(v) => {
            let t = v.trim();
            !(t.is_empty() || t.eq_ignore_ascii_case("NA"))
        }
        None => true,
    };
    let present_mode = header
        .present_mode_idx
        .and_then(|i| cols.get(i))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    Some(PresentFrame {
        frame_time_ms: Some(ft),
        frame_type,
        displayed,
        present_mode,
    })
}

pub fn is_generated_frame_type(ft: &str) -> bool {
    let t = ft.trim();
    !t.is_empty()
        && !t.eq_ignore_ascii_case("Application")
        && !t.eq_ignore_ascii_case("Repeated")
        && !t.eq_ignore_ascii_case("NotSet")
        && !t.eq_ignore_ascii_case("NA")
        && !t.eq_ignore_ascii_case("N/A")
        && !t.eq_ignore_ascii_case("Unknown")
}

#[derive(Debug, Clone)]
pub struct FrameSample {
    pub t_ms: f64,
    pub frame_time_ms: f32,
    pub frame_type: String,
    pub displayed: bool,
    pub present_mode: String,
}

#[derive(Debug, Default)]
pub struct FrameAggregator {
    pub samples: VecDeque<FrameSample>,
    pub session_frames: u64,
    total_frame_time_ms: f64,
    first_t_ms: Option<f64>,
    last_t_ms: Option<f64>,
}

impl FrameAggregator {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn push(&mut self, now_ms: f64, frame: &PresentFrame) {
        let Some(ft) = frame.frame_time_ms else {
            return;
        };
        if !ft.is_finite() || ft <= 0.0 || ft > 5000.0 {
            return;
        }
        if self.first_t_ms.is_none() {
            self.first_t_ms = Some(now_ms);
        }
        self.last_t_ms = Some(now_ms);
        self.session_frames = self.session_frames.saturating_add(1);
        self.total_frame_time_ms += ft as f64;
        self.samples.push_back(FrameSample {
            t_ms: now_ms,
            frame_time_ms: ft,
            frame_type: frame.frame_type.clone(),
            displayed: frame.displayed,
            present_mode: frame.present_mode.clone(),
        });
        while self.samples.len() > MAX_RECENT_FRAMES {
            self.samples.pop_front();
        }
    }

    pub fn snapshot(&self, now_ms: f64) -> OverlayMetrics {
        let mut m = OverlayMetrics::default();
        let n = self.samples.len();
        if n == 0 {
            return m;
        }

        // Gather the trailing ~1000ms of actual frame time (immune to stdout buffering bursts
        // and not capped by MAX_RECENT_FRAMES at >600 FPS).
        let mut recent_sum: f64 = 0.0;
        let mut recent_count: usize = 0;
        for s in self.samples.iter().rev() {
            if recent_sum >= 1000.0 && recent_count >= 1 {
                break;
            }
            recent_sum += s.frame_time_ms as f64;
            recent_count += 1;
        }
        let stalled = self.last_t_ms.is_some_and(|last| now_ms - last > 3500.0);
        let session_secs = (self.total_frame_time_ms / 1000.0) as f32;
        m.session_secs = session_secs;
        m.sample_count = self.session_frames;

        if recent_count > 0 {
            m.frametime_ms = (recent_sum / recent_count as f64) as f32;
        } else {
            m.frametime_ms = self.samples.back().map(|s| s.frame_time_ms).unwrap_or(0.0);
        }
        if !stalled && m.frametime_ms > 0.0 {
            m.fps = 1000.0 / m.frametime_ms;
        }
        m.fps_avg = if self.total_frame_time_ms > 0.0 {
            (self.session_frames as f64 * 1000.0 / self.total_frame_time_ms) as f32
        } else {
            m.fps
        };

        let mut times: Vec<f32> = self.samples.iter().map(|s| s.frame_time_ms).collect();
        times.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        m.worst_ms = times[0];
        m.best_ms = *times.last().unwrap_or(&times[0]);
        if times.len() >= 10 {
            let k1 = ((times.len() as f32 * 0.01).ceil() as usize).max(1);
            let avg1 = times.iter().take(k1).sum::<f32>() / k1 as f32;
            if avg1 > 0.0 {
                m.low_1pct = 1000.0 / avg1;
            }
            let k01 = ((times.len() as f32 * 0.001).ceil() as usize).max(1);
            let avg01 = times.iter().take(k01).sum::<f32>() / k01 as f32;
            if avg01 > 0.0 {
                m.low_01pct = 1000.0 / avg01;
            }
        }

        // Evaluate frame generation and present mode over the most recent window so toggling
        // FG or switching fullscreen/borderless updates immediately.
        let win_len = n.min(RECENT_STATS_WINDOW);
        let win_start = n - win_len;
        let mut generated = 0usize;
        let mut kinds: HashMap<&str, usize> = HashMap::new();
        let mut modes: HashMap<&str, usize> = HashMap::new();
        for s in self.samples.iter().skip(win_start) {
            if is_generated_frame_type(&s.frame_type) {
                generated += 1;
                *kinds.entry(s.frame_type.as_str()).or_insert(0) += 1;
            }
            if !s.present_mode.is_empty() {
                *modes.entry(s.present_mode.as_str()).or_insert(0) += 1;
            }
        }
        m.frame_gen_active = generated > 0;
        m.generated_pct = generated as f32 * 100.0 / win_len as f32;
        m.frame_gen_kind = kinds
            .into_iter()
            .max_by_key(|(_, c)| *c)
            .map(|(k, _)| k.to_string())
            .unwrap_or_default();
        if generated > 0 && generated < win_len {
            m.frame_gen_x = win_len as f32 / (win_len - generated) as f32;
        } else if generated > 0 {
            m.frame_gen_x = 1.0;
        }
        m.present_mode = modes
            .into_iter()
            .max_by_key(|(_, c)| *c)
            .map(|(k, _)| k.to_string())
            .unwrap_or_default();
        m.dropped_recent = self
            .samples
            .iter()
            .filter(|s| !s.displayed && now_ms - s.t_ms <= 5000.0)
            .count() as u32;

        let take = n.min(96);
        m.graph = self
            .samples
            .iter()
            .skip(n - take)
            .map(|s| s.frame_time_ms)
            .collect();
        m
    }
}

pub fn build_presentmon_args(pid: Option<u32>, exe_name: &str) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(p) = pid {
        args.push("--process_id".to_string());
        args.push(p.to_string());
    } else {
        args.push("--process_name".to_string());
        args.push(exe_name.to_string());
    }
    for flag in [
        "--output_stdout",
        "--no_console_stats",
        "--track_frame_type",
        "--terminate_on_proc_exit",
    ] {
        args.push(flag.to_string());
    }
    // Use a dedicated ETW session owned by the overlay. If a previous capture was killed
    // (game crash, overlay restart), replace the stale session instead of failing to start.
    args.push("--session_name".to_string());
    args.push(PRESENTMON_SESSION_NAME.to_string());
    args.push("--stop_existing_session".to_string());
    args
}

// ---------------- Upscaler & frame generation module detection ----------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModuleTech {
    pub upscalers: Vec<String>,
    pub frame_gen: Vec<String>,
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|v| v == value) {
        list.push(value.to_string());
    }
}

/// Classify loaded DLL names from the game process into upscaler and frame generation labels.
pub fn classify_module_names(names: &[String]) -> ModuleTech {
    let mut out = ModuleTech::default();
    for raw in names {
        let n = raw.trim().to_ascii_lowercase();
        if n.is_empty() {
            continue;
        }

        // NVIDIA / Streamline
        if n == "nvngx_dlssg.dll"
            || n == "sl.dlss_g.dll"
            || (n.contains("dlssg") && !n.contains("fsr"))
        {
            push_unique(&mut out.frame_gen, "NVIDIA DLSS Frame Generation");
        }
        if n == "nvngx_dlss.dll" || n == "sl.dlss.dll" {
            push_unique(&mut out.upscalers, "NVIDIA DLSS");
        }
        if n == "nvngx_dlssd.dll" || n == "sl.dlss_d.dll" {
            push_unique(&mut out.upscalers, "NVIDIA DLSS Ray Reconstruction");
        }

        // AMD FSR (including FSR 3.1 unified DLLs and DLSS-G to FSR 3 mods)
        if n.contains("dlssg_to_fsr3") {
            push_unique(&mut out.frame_gen, "AMD FSR Frame Generation (DLSS-G mod)");
            push_unique(&mut out.upscalers, "AMD FSR 3");
        } else {
            let is_fg_vendor = n.contains("fsr")
                || n.contains("ffx")
                || n.contains("fidelityfx")
                || n.contains("amd")
                || n.contains("dlss")
                || n.contains("xess");
            if (is_fg_vendor && n.contains("framegeneration"))
                || (n.contains("fsr") && n.contains("framegen"))
            {
                push_unique(&mut out.frame_gen, "AMD FSR Frame Generation");
            }
            if n.contains("fsr4") {
                push_unique(&mut out.upscalers, "AMD FSR 4");
            } else if n.contains("fsr3upscaler")
                || n.contains("ffx_fsr3")
                || n.contains("fsr3_upscaler")
            {
                push_unique(&mut out.upscalers, "AMD FSR 3");
            } else if n == "amd_fidelityfx_dx12.dll" || n == "amd_fidelityfx_vk.dll" {
                push_unique(&mut out.upscalers, "AMD FSR 3.1");
            } else if n.contains("amd_fidelityfx_upscaler") {
                push_unique(&mut out.upscalers, "AMD FSR (FidelityFX upscaler)");
            } else if n.contains("ffx_fsr2") || n.contains("fsr2") {
                push_unique(&mut out.upscalers, "AMD FSR 2");
            } else if n.contains("amd_fidelityfx_fsr") && !n.contains("framegen") {
                push_unique(&mut out.upscalers, "AMD FSR");
            }
        }

        // Intel XeSS / XeSS-FG
        if n.contains("xess_fg") || n.contains("xefg") {
            push_unique(&mut out.frame_gen, "Intel XeSS-FG");
        }
        if n == "libxess.dll"
            || n == "libxess_dx11.dll"
            || (n.contains("libxess") && !n.contains("_fg"))
        {
            push_unique(&mut out.upscalers, "Intel XeSS");
        }
    }
    out
}

// ---------------- PresentMon helper discovery & verified download ----------------

pub fn parse_presentmon_release(json: &Value) -> Option<PresentMonRelease> {
    let tag = json.get("tag_name")?.as_str()?.trim();
    let assets = json.get("assets")?.as_array()?;
    for asset in assets {
        let Some(name) = asset.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if !(lower.starts_with("presentmon-") && lower.ends_with("-x64.exe")) {
            continue;
        }
        let Some(url) = asset.get("browser_download_url").and_then(|v| v.as_str()) else {
            continue;
        };
        if !url.starts_with("https://github.com/GameTechDev/PresentMon/") {
            continue;
        }
        let sha256 = asset
            .get("digest")
            .and_then(|v| v.as_str())
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| h.len() == 64)
            .map(|h| h.to_ascii_lowercase());
        return Some(PresentMonRelease {
            version: tag.trim_start_matches('v').to_string(),
            url: url.to_string(),
            sha256,
            size: asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
        });
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentMonRelease {
    pub version: String,
    pub url: String,
    pub sha256: Option<String>,
    pub size: u64,
}

pub fn fetch_presentmon_release() -> PresentMonRelease {
    let fallback = PresentMonRelease {
        version: PRESENTMON_FALLBACK_VERSION.to_string(),
        url: PRESENTMON_FALLBACK_URL.to_string(),
        sha256: Some(PRESENTMON_FALLBACK_SHA256.to_string()),
        size: 957 * 1024,
    };
    match get_json(PRESENTMON_RELEASES_API, None) {
        Ok((200, json)) => parse_presentmon_release(&json)
            .filter(|r| r.sha256.is_some())
            .unwrap_or(fallback),
        _ => fallback,
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Download the free Intel PresentMon console helper from its official GitHub release,
/// verify the SHA-256 checksum, and store it as `<tools_dir>/PresentMon.exe`.
pub fn download_presentmon(tools_dir: &Path) -> Result<(PathBuf, String), String> {
    let release = fetch_presentmon_release();
    std::fs::create_dir_all(tools_dir).map_err(|e| format!("Failed creating tools folder: {e}"))?;
    let tmp = tools_dir.join("PresentMon.download");
    let res = (|| -> Result<PathBuf, String> {
        download_to_file(&release.url, &tmp, 16 * 1024 * 1024)
            .map_err(|e| format!("PresentMon download failed: {e}"))?;
        let bytes = std::fs::read(&tmp).map_err(|e| format!("Failed reading download: {e}"))?;
        if bytes.len() < 2 || &bytes[..2] != b"MZ" {
            return Err("Downloaded file is not a Windows executable.".to_string());
        }
        let actual = sha256_hex(&bytes);
        let expected = release.sha256.as_deref().ok_or_else(|| {
            "PresentMon release has no SHA-256 checksum. The file was discarded.".to_string()
        })?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!(
                "PresentMon checksum mismatch. Expected {expected}, got {actual}. The file was discarded."
            ));
        }
        let dest = tools_dir.join("PresentMon.exe");
        let bak = tools_dir.join("PresentMon.exe.old");
        let had_dest = dest.exists();
        if had_dest {
            let _ = std::fs::remove_file(&bak);
            std::fs::rename(&dest, &bak).map_err(|e| {
                if e.kind() == std::io::ErrorKind::PermissionDenied {
                    "PresentMon.exe is currently in use. Hide the overlay briefly and try again."
                        .to_string()
                } else {
                    format!("Failed preparing PresentMon.exe update: {e}")
                }
            })?;
        }
        if let Err(e) = std::fs::rename(&tmp, &dest) {
            if had_dest {
                let _ = std::fs::rename(&bak, &dest);
            }
            return Err(format!("Failed saving PresentMon.exe: {e}"));
        }
        if had_dest {
            let _ = std::fs::remove_file(&bak);
        }
        Ok(dest)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res.map(|path| (path, release.version))
}

/// Find the PresentMon helper: explicit config path, app folders, OLauncher tools folder, PATH.
pub fn find_presentmon(override_path: &str, tools_dir: &Path) -> Option<PathBuf> {
    let trimmed = override_path.trim().trim_matches('"');
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Some(p);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("PresentMon.exe"));
        candidates.push(dir.join("tools").join("PresentMon.exe"));
        if let Ok(rd) = std::fs::read_dir(dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name.starts_with("presentmon") && name.ends_with(".exe") {
                    candidates.push(entry.path());
                }
            }
        }
    }
    candidates.push(tools_dir.join("PresentMon.exe"));
    if let Ok(rd) = std::fs::read_dir(tools_dir) {
        let mut found: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                name.starts_with("presentmon") && name.ends_with(".exe")
            })
            .map(|e| e.path())
            .collect();
        found.sort();
        candidates.extend(found);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("OLauncher").join("tools");
        candidates.push(dir.join("PresentMon.exe"));
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            candidates.push(dir.join("PresentMon.exe"));
            candidates.push(dir.join("presentmon.exe"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

// ---------------- Free game tips & quick lookups ----------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverlayTip {
    pub text: String,
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverlayLink {
    pub label: String,
    pub url: String,
    pub hint: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct OverlayTips {
    pub game_id: String,
    pub title: String,
    pub appid: Option<String>,
    pub items: Vec<OverlayTip>,
    pub links: Vec<OverlayLink>,
    pub pcgw_url: Option<String>,
    pub note: String,
    pub fetched_epoch: u64,
}

fn encode_query(text: &str) -> String {
    url_encode_segment(text.trim()).replace("%20", "+")
}

pub fn build_lookup_links(
    title: &str,
    appid: Option<&str>,
    pcgw_url: Option<&str>,
) -> Vec<OverlayLink> {
    let q = encode_query(title);
    let mut links = Vec::new();
    if let Some(url) = pcgw_url.filter(|u| u.starts_with("https://www.pcgamingwiki.com/")) {
        links.push(OverlayLink {
            label: "PCGamingWiki page".to_string(),
            url: url.to_string(),
            hint: "Fixes, widescreen and performance notes".to_string(),
        });
    } else {
        links.push(OverlayLink {
            label: "PCGamingWiki search".to_string(),
            url: format!("https://www.pcgamingwiki.com/w/index.php?search={q}"),
            hint: "Fixes, widescreen and performance notes".to_string(),
        });
    }
    if let Some(id) = appid.filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())) {
        links.push(OverlayLink {
            label: "Steam Community Guides".to_string(),
            url: format!("https://steamcommunity.com/app/{id}/guides/"),
            hint: "Player-written tips and walkthroughs".to_string(),
        });
        links.push(OverlayLink {
            label: "Steam Discussions".to_string(),
            url: format!("https://steamcommunity.com/app/{id}/discussions/"),
            hint: "Player questions, fixes and settings".to_string(),
        });
        links.push(OverlayLink {
            label: "Steam News".to_string(),
            url: format!("https://steamcommunity.com/app/{id}/news/"),
            hint: "Patch notes and updates".to_string(),
        });
    }
    links.push(OverlayLink {
        label: "GameFAQs".to_string(),
        url: format!("https://gamefaqs.gamespot.com/search?game={q}"),
        hint: "Guides and FAQs".to_string(),
    });
    links.push(OverlayLink {
        label: "Reddit tips".to_string(),
        url: format!("https://www.reddit.com/search/?q={q}+tips"),
        hint: "Community tips and threads".to_string(),
    });
    links.push(OverlayLink {
        label: "HowLongToBeat".to_string(),
        url: format!("https://howlongtobeat.com/?q={q}"),
        hint: "Main story and completion times".to_string(),
    });
    links.push(OverlayLink {
        label: "YouTube tips".to_string(),
        url: format!("https://www.youtube.com/results?search_query={q}+tips+and+tricks"),
        hint: "Video guides and tricks".to_string(),
    });
    links
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let cut: String = s.chars().take(max_chars).collect();
    format!("{}...", cut.trim_end())
}

fn fetch_steam_news_tips(appid: Option<&str>, language: AppLanguage) -> Vec<OverlayTip> {
    let Some(appid) = appid.filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
    else {
        return Vec::new();
    };
    let lang_param = language.steam_api_name();
    let url = format!(
        "https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid={appid}&count=12&maxlength=320&l={lang_param}&format=json"
    );
    let Ok((200, val)) = get_json(&url, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(arr) = val
        .get("appnews")
        .and_then(|a| a.get("newsitems"))
        .and_then(|n| n.as_array())
    {
        for item in arr {
            if out.len() >= 2 {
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
            let feed = item.get("feedlabel").and_then(|v| v.as_str()).unwrap_or("");
            let body = item.get("contents").and_then(|v| v.as_str()).unwrap_or("");
            let summary = crate::game_info::strip_html_to_text(body)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !text_matches_language(title, language)
                || !text_matches_language(&summary, language)
                || !text_matches_language(feed, language)
            {
                continue;
            }
            let text = if summary.is_empty() {
                format!("Latest update: {title}")
            } else {
                format!("Latest update: {title}. {}", truncate_chars(&summary, 150))
            };
            out.push(OverlayTip {
                text,
                source: "Steam News".to_string(),
            });
        }
    }
    out
}

/// Build offline quick-lookup links without making any external HTTP requests.
pub fn fetch_overlay_tips_offline(
    game_id: &str,
    title: &str,
    known_appid: Option<&str>,
) -> OverlayTips {
    let clean_title = crate::game_info::clean_query_title(title);
    let appid = known_appid
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()));
    let links = build_lookup_links(&clean_title, appid.as_deref(), None);
    OverlayTips {
        game_id: game_id.to_string(),
        title: title.to_string(),
        appid,
        items: Vec::new(),
        links,
        pcgw_url: None,
        note: "Online tips are turned off. Quick lookups below open free sources in your browser."
            .to_string(),
        fetched_epoch: now_epoch(),
    }
}

/// Fetch free tips and quick lookup links for a game, filtered to `language`.
/// Never fails: offline returns lookup links.
pub fn fetch_overlay_tips(
    game_id: &str,
    title: &str,
    known_appid: Option<&str>,
    language: AppLanguage,
) -> OverlayTips {
    let clean_title = crate::game_info::clean_query_title(title);
    let appid = known_appid
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
        .or_else(|| crate::backfill::search_steam_appid(&clean_title));

    let (pcgw, news) = std::thread::scope(|s| {
        let h_pcgw = s.spawn(|| crate::game_info::fetch_pcgamingwiki_tips(&clean_title));
        let h_news = s.spawn(|| fetch_steam_news_tips(appid.as_deref(), language));
        (
            h_pcgw.join().ok().flatten(),
            h_news.join().unwrap_or_default(),
        )
    });

    let mut items: Vec<OverlayTip> = Vec::new();
    let mut sources: Vec<String> = Vec::new();
    let mut pcgw_url = None;
    if let Some(p) = pcgw {
        pcgw_url = Some(p.page_url.clone());
        let mut added_pcgw = false;
        for tip in p.tips {
            if !text_matches_language(&tip, language) {
                continue;
            }
            added_pcgw = true;
            items.push(OverlayTip {
                text: tip,
                source: "PCGamingWiki".to_string(),
            });
        }
        if added_pcgw {
            let page_label = p.page_title.trim();
            if page_label.is_empty() {
                sources.push("PCGamingWiki".to_string());
            } else {
                sources.push(format!("PCGamingWiki ({page_label})"));
            }
        }
    }
    if !news.is_empty() {
        sources.push("Steam News".to_string());
        items.extend(news);
    }
    items.truncate(6);

    let links = build_lookup_links(&clean_title, appid.as_deref(), pcgw_url.as_deref());
    let lang_label = language.label();
    let note = if sources.is_empty() {
        format!(
            "No {lang_label} tips found yet. Quick lookups below open free sources in your browser."
        )
    } else {
        format!("Free {lang_label} tips from {}", sources.join(" + "))
    };

    OverlayTips {
        game_id: game_id.to_string(),
        title: title.to_string(),
        appid,
        items,
        links,
        pcgw_url,
        note,
        fetched_epoch: now_epoch(),
    }
}

// ---------------- Live tuning tips ----------------

/// Build context tips from live telemetry and detected modules.
pub fn build_live_tips(
    metrics: &OverlayMetrics,
    tech: &TechInfo,
    hw: &OverlayHardware,
    source: FpsSourceState,
    source_detail: &str,
) -> Vec<String> {
    let mut tips: Vec<String> = Vec::new();
    let refresh = hw.refresh_hz as f32;
    match source {
        FpsSourceState::Live if metrics.fps > 0.0 => {
            let fps = metrics.fps;
            if refresh >= 30.0 {
                if fps < refresh * 0.90 {
                    tips.push(format!(
                        "FPS is under your {} Hz display. Try FSR, DLSS or XeSS upscaling, or lower shadows and textures.",
                        hw.refresh_hz
                    ));
                } else if fps > refresh * 1.06 {
                    tips.push(format!(
                        "Rendering above {} Hz. Cap FPS near {} for cooler, steadier frame times.",
                        hw.refresh_hz, hw.refresh_hz
                    ));
                }
            }
            if metrics.low_1pct > 0.0 && metrics.low_1pct < fps * 0.72 {
                tips.push(
                    "1% lows trail the average. Close background apps or cap FPS to reduce stutter."
                        .to_string(),
                );
            }
            if metrics.frame_gen_active {
                let kind = if metrics.frame_gen_kind.is_empty() {
                    "Frame generation"
                } else {
                    &metrics.frame_gen_kind
                };
                tips.push(format!(
                    "Frame generation is active ({kind}). Keep FPS capped below refresh so input lag stays low."
                ));
            }
            if metrics.dropped_recent >= 3 {
                tips.push(
                    "Some frames are not reaching the display. Try fullscreen mode and turn off extra overlays or recording."
                        .to_string(),
                );
            }
            if metrics.present_mode.to_ascii_lowercase().contains("copy") {
                tips.push(
                    "The game uses a copy present path. Switch to fullscreen or flip-model for lower latency."
                        .to_string(),
                );
            }
            if tech.state == TechScanState::Ok
                && tech.upscalers.is_empty()
                && refresh >= 30.0
                && fps < refresh * 0.75
            {
                tips.push(
                    "No upscaler module is loaded. Turn on DLSS, FSR or XeSS in the game video settings if FPS is low."
                        .to_string(),
                );
            }
        }
        FpsSourceState::NotInstalled => {
            tips.push(
                "Install the free PresentMon helper on the Overlay page in OLauncher to unlock live FPS and frame generation data."
                    .to_string(),
            );
        }
        FpsSourceState::Error => {
            let detail = if source_detail.trim().is_empty() {
                "unknown error"
            } else {
                source_detail.trim()
            };
            tips.push(format!(
                "FPS helper reported an error: {}. Check the Overlay page in OLauncher.",
                truncate_chars(detail, 90)
            ));
        }
        FpsSourceState::NoFrames | FpsSourceState::Starting if !source_detail.trim().is_empty() => {
            tips.push(
                "Waiting for frames. Keep the game window in front so the overlay can read its presents."
                    .to_string(),
            );
        }
        _ => {}
    }
    if !metrics.frame_gen_active
        && let Some(first) = tech.frame_gen.first()
    {
        tips.push(format!(
            "{first} is loaded. Turn on frame generation in the game video settings to use it."
        ));
    }
    if tech.state == TechScanState::Denied && tips.len() < 2 {
        tips.push(
            "This game blocks module scans (anti-cheat), so upscaler and frame gen names are hidden. Frame data still works."
                .to_string(),
        );
    }
    tips.truncate(4);
    tips
}

// ---------------- HUD composition (pure, testable) ----------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudTone {
    Normal,
    Accent,
    Accent2,
    Good,
    Warn,
    Bad,
    Muted,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HudRow {
    pub label: String,
    pub value: String,
    pub tone: HudTone,
}

impl HudRow {
    fn new(label: impl Into<String>, value: impl Into<String>, tone: HudTone) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            tone,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum HudBlock {
    Rows(Vec<HudRow>),
    Graph {
        samples: Vec<f32>,
        target_ms: Option<f32>,
        caption: String,
    },
    Tips(Vec<String>),
    Separator,
}

#[derive(Debug, Clone, Default)]
pub struct EffectiveFlags {
    pub fps: bool,
    pub frametime: bool,
    pub lows: bool,
    pub graph: bool,
    pub session: bool,
    pub worst_best: bool,
    pub frame_gen: bool,
    pub upscaler: bool,
    pub present_mode: bool,
    pub hardware: bool,
    pub hardware_full: bool,
    pub cpu_gpu: bool,
    pub vram_ram: bool,
    pub clock: bool,
    pub session_timer: bool,
    pub pinned_note: bool,
    pub horizontal_strip: bool,
    pub tips: bool,
    pub width_logical: f32,
    pub font_scale: f32,
    pub tips_count: usize,
}

pub fn effective_flags(config: &OverlayConfig) -> EffectiveFlags {
    let tips_on = config.show_tips;
    match config.preset {
        OverlayPreset::Minimal => EffectiveFlags {
            fps: true,
            frametime: true,
            width_logical: 188.0,
            font_scale: 1.0,
            ..Default::default()
        },
        OverlayPreset::Simple => EffectiveFlags {
            fps: true,
            frametime: true,
            frame_gen: true,
            upscaler: true,
            hardware: true,
            cpu_gpu: true,
            tips: tips_on,
            width_logical: 316.0,
            font_scale: 1.0,
            tips_count: if tips_on { 1 } else { 0 },
            ..Default::default()
        },
        OverlayPreset::Advanced => EffectiveFlags {
            fps: true,
            frametime: true,
            lows: true,
            graph: true,
            session: true,
            frame_gen: true,
            upscaler: true,
            present_mode: true,
            hardware: true,
            hardware_full: true,
            cpu_gpu: true,
            vram_ram: true,
            clock: true,
            session_timer: true,
            tips: tips_on,
            width_logical: 366.0,
            font_scale: 1.0,
            tips_count: if tips_on { 2 } else { 0 },
            ..Default::default()
        },
        OverlayPreset::Benchmark => EffectiveFlags {
            fps: true,
            frametime: true,
            lows: true,
            graph: true,
            session: true,
            worst_best: true,
            frame_gen: true,
            upscaler: true,
            present_mode: true,
            hardware: true,
            hardware_full: true,
            cpu_gpu: true,
            vram_ram: true,
            clock: true,
            session_timer: true,
            tips: tips_on,
            width_logical: 404.0,
            font_scale: 1.0,
            tips_count: if tips_on { 2 } else { 0 },
            ..Default::default()
        },
        OverlayPreset::Strip => EffectiveFlags {
            fps: true,
            frametime: true,
            lows: true,
            cpu_gpu: true,
            vram_ram: true,
            clock: true,
            session_timer: true,
            horizontal_strip: true,
            width_logical: 560.0,
            font_scale: 1.0,
            ..Default::default()
        },
        OverlayPreset::Custom => {
            let c = &config.custom;
            EffectiveFlags {
                fps: c.show_fps,
                frametime: c.show_frametime,
                lows: c.show_lows,
                graph: c.show_graph && !c.horizontal_strip,
                session: c.show_session,
                worst_best: c.show_worst_best,
                frame_gen: c.show_frame_gen,
                upscaler: c.show_upscaler,
                present_mode: c.show_present_mode,
                hardware: c.show_hardware,
                hardware_full: c.show_hardware && c.show_hardware_full,
                cpu_gpu: c.show_cpu_gpu,
                vram_ram: c.show_vram_ram,
                clock: c.show_clock,
                session_timer: c.show_session_timer,
                pinned_note: c.show_pinned_note,
                horizontal_strip: c.horizontal_strip,
                tips: c.show_tips && !c.horizontal_strip,
                width_logical: if c.horizontal_strip {
                    c.width.clamp(380.0, 960.0)
                } else {
                    c.width.clamp(250.0, 480.0)
                },
                font_scale: c.font_scale.clamp(0.8, 1.4),
                tips_count: if c.show_tips {
                    c.tips_count.clamp(1, 3) as usize
                } else {
                    0
                },
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct HudPalette {
    pub accent: [u8; 3],
    pub accent2: [u8; 3],
    pub bg: [u8; 3],
    pub text: [u8; 3],
    pub muted: [u8; 3],
}

impl Default for HudPalette {
    fn default() -> Self {
        Self {
            accent: [136, 192, 208],
            accent2: [139, 154, 212],
            bg: [14, 18, 22],
            text: [226, 234, 242],
            muted: [134, 150, 166],
        }
    }
}

/// Decide whether a foreground process belongs to a tracked game that has no known PID
/// (for example, a Steam URI launch). Avoids hijacking browsers, chat apps, or editors.
pub fn match_target_foreground(
    target: &OverlayTarget,
    fg_pid: u32,
    fg_exe: &str,
    fg_path: Option<&str>,
    self_pid: u32,
) -> bool {
    if fg_pid == 0 || fg_pid == self_pid || fg_exe.eq_ignore_ascii_case("olauncher.exe") {
        return false;
    }
    if !target.exe_name.trim().is_empty() && fg_exe.eq_ignore_ascii_case(target.exe_name.trim()) {
        return true;
    }
    if !target.install_dir.trim().is_empty()
        && let Some(path) = fg_path
    {
        let dir = target
            .install_dir
            .trim()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase();
        let full = path.trim().replace('/', "\\").to_ascii_lowercase();
        if !dir.is_empty() && (full == dir || full.starts_with(&format!("{dir}\\"))) {
            return true;
        }
    }
    false
}

/// Clamp an overlay rectangle so it always remains reachable within the monitor bounds.
#[allow(clippy::too_many_arguments)]
pub fn clamp_overlay_rect(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    mon_l: i32,
    mon_t: i32,
    mon_r: i32,
    mon_b: i32,
) -> (i32, i32) {
    let max_x = (mon_r - w).max(mon_l);
    let max_y = (mon_b - h).max(mon_t);
    (x.clamp(mon_l, max_x), y.clamp(mon_t, max_y))
}

#[derive(Debug, Clone)]
pub struct HudContent {
    pub header: String,
    pub game: String,
    pub fps_value: String,
    pub fps_unit: String,
    pub fps_tone: HudTone,
    pub status_state: FpsSourceState,
    pub hero_badge: Option<(String, HudTone)>,
    pub tip_progress: Option<(usize, usize)>,
    pub blocks: Vec<HudBlock>,
    pub strip_items: Vec<(String, String, HudTone)>,
    pub footer: String,
    pub flags: EffectiveFlags,
    pub palette: HudPalette,
    pub opacity: f32,
    pub anchor: OverlayAnchor,
    pub offset_x: i32,
    pub offset_y: i32,
    pub user_scale: f32,
}

pub fn local_clock_hhmm() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        unsafe extern "system" {
            fn GetLocalTime(lp: *mut SystemTime);
        }
        let mut st = SystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        unsafe { GetLocalTime(&mut st) };
        format!("{:02}:{:02}", st.hour, st.minute)
    }
    #[cfg(not(windows))]
    {
        let secs = now_epoch() % 86400;
        format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60)
    }
}

pub fn format_session_timer(secs: f32) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn pinned_note_lines(note: &str) -> Vec<String> {
    note.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .take(2)
        .map(|l| truncate_chars(l, 72))
        .collect()
}

pub fn compose_hud(
    config: &OverlayConfig,
    _accent: [u8; 3],
    palette: &HudPalette,
    hw: &OverlayHardware,
    status: &OverlayStatus,
    tip_pool: &[String],
    tip_slot: usize,
) -> HudContent {
    let flags = effective_flags(config);
    let m = &status.metrics;
    let tech = &status.tech;
    let refresh = hw.refresh_hz as f32;

    let fps_tone = if status.source != FpsSourceState::Live || m.fps <= 0.0 {
        HudTone::Muted
    } else if refresh > 0.0 {
        let ratio = m.fps / refresh;
        if ratio >= 0.95 {
            HudTone::Good
        } else if ratio >= 0.75 {
            HudTone::Accent
        } else if ratio >= 0.5 {
            HudTone::Warn
        } else {
            HudTone::Bad
        }
    } else if m.fps >= 60.0 {
        HudTone::Good
    } else if m.fps >= 30.0 {
        HudTone::Accent
    } else {
        HudTone::Warn
    };
    let fps_value = if status.source == FpsSourceState::Live && m.fps > 0.0 {
        format!("{:.0}", m.fps.round())
    } else {
        "--".to_string()
    };

    let hero_badge = if m.frame_gen_active && flags.width_logical >= 220.0 {
        let label = if m.frame_gen_x >= 1.05 {
            format!("FG {:.1}x", m.frame_gen_x)
        } else {
            "FG ON".to_string()
        };
        Some((label, HudTone::Accent2))
    } else if status.source == FpsSourceState::Live {
        if hw.refresh_hz > 0 && flags.width_logical >= 220.0 {
            Some((format!("{} Hz", hw.refresh_hz), HudTone::Muted))
        } else {
            Some(("LIVE".to_string(), HudTone::Good))
        }
    } else {
        match status.source {
            FpsSourceState::Starting => Some(("WAIT".to_string(), HudTone::Warn)),
            FpsSourceState::NoFrames => Some(("IDLE".to_string(), HudTone::Warn)),
            FpsSourceState::NotInstalled => Some(("NO PM".to_string(), HudTone::Warn)),
            FpsSourceState::Error => Some(("ERR".to_string(), HudTone::Bad)),
            _ => None,
        }
    };

    let mut blocks: Vec<HudBlock> = Vec::new();
    let mut core: Vec<HudRow> = Vec::new();

    if flags.frametime {
        let v = if m.frametime_ms > 0.0 {
            format!("{:.2} ms", m.frametime_ms)
        } else {
            "--".to_string()
        };
        core.push(HudRow::new("Frame time", v, HudTone::Normal));
    }
    if flags.lows {
        let low_tone = if m.low_1pct > 0.0 && m.fps > 0.0 && m.low_1pct < m.fps * 0.72 {
            HudTone::Warn
        } else {
            HudTone::Normal
        };
        core.push(HudRow::new(
            "1% low",
            if m.low_1pct > 0.0 {
                format!("{:.0} FPS", m.low_1pct.round())
            } else {
                "--".to_string()
            },
            low_tone,
        ));
        core.push(HudRow::new(
            "0.1% low",
            if m.low_01pct > 0.0 {
                format!("{:.0} FPS", m.low_01pct.round())
            } else {
                "--".to_string()
            },
            low_tone,
        ));
    }
    if flags.session {
        core.push(HudRow::new(
            "Avg FPS",
            if m.fps_avg > 0.0 {
                format!("{:.0}", m.fps_avg.round())
            } else {
                "--".to_string()
            },
            HudTone::Normal,
        ));
        core.push(HudRow::new(
            "Frames",
            if m.sample_count > 0 {
                format!("{} · {:.0}s", m.sample_count, m.session_secs)
            } else {
                "--".to_string()
            },
            HudTone::Normal,
        ));
        if flags.worst_best {
            core.push(HudRow::new(
                "Worst / best",
                if m.worst_ms > 0.0 {
                    format!("{:.1} / {:.1} ms", m.worst_ms, m.best_ms)
                } else {
                    "--".to_string()
                },
                HudTone::Normal,
            ));
        }
    }
    if flags.cpu_gpu && (hw.cpu_usage_pct.is_some() || hw.gpu_usage_pct.is_some()) {
        if let Some(gpu_pct) = hw.gpu_usage_pct {
            let tone = if gpu_pct >= 96.0 {
                HudTone::Warn
            } else {
                HudTone::Accent
            };
            core.push(HudRow::new("GPU load", format!("{gpu_pct:.0}%"), tone));
        }
        if let Some(cpu_pct) = hw.cpu_usage_pct {
            let tone = if cpu_pct >= 92.0 {
                HudTone::Warn
            } else {
                HudTone::Normal
            };
            core.push(HudRow::new("CPU load", format!("{cpu_pct:.0}%"), tone));
        }
    }
    if flags.vram_ram && hw.vram_used_gb.is_some() {
        let used = hw.vram_used_gb.unwrap_or(0.0);
        let label = if !hw.vram.trim().is_empty() {
            format!("{used:.1} GB / {}", hw.vram)
        } else {
            format!("{used:.1} GB")
        };
        core.push(HudRow::new("VRAM used", label, HudTone::Normal));
    }
    let effective_session_secs = if m.session_secs > 0.0 {
        m.session_secs
    } else if let Some(started) = status.session_started_epoch {
        now_epoch().saturating_sub(started) as f32
    } else {
        0.0
    };
    if flags.session_timer && effective_session_secs > 0.0 {
        core.push(HudRow::new(
            "Session",
            format_session_timer(effective_session_secs),
            HudTone::Muted,
        ));
    }
    if flags.clock {
        core.push(HudRow::new("Clock", local_clock_hhmm(), HudTone::Muted));
    }
    if flags.frame_gen {
        let (value, tone) = if m.frame_gen_active {
            let kind = if m.frame_gen_kind.is_empty() {
                "Generated frames"
            } else {
                m.frame_gen_kind.as_str()
            };
            let text = if m.frame_gen_x >= 1.05 {
                format!("{kind} · {:.1}x", m.frame_gen_x)
            } else {
                kind.to_string()
            };
            (text, HudTone::Accent2)
        } else if let Some(first) = tech.frame_gen.first() {
            (format!("{first} (loaded)"), HudTone::Normal)
        } else {
            let fallback = match tech.state {
                TechScanState::Ok | TechScanState::NotScanned => "Not detected",
                TechScanState::Denied => "Blocked by anti-cheat",
                TechScanState::Unavailable => "Unknown",
            };
            (fallback.to_string(), HudTone::Muted)
        };
        core.push(HudRow::new("Frame gen", value, tone));
    }
    if flags.upscaler {
        let (value, tone) = if !tech.upscalers.is_empty() {
            (tech.upscalers.join(" + "), HudTone::Accent)
        } else {
            let fallback = match tech.state {
                TechScanState::Ok | TechScanState::NotScanned => "Not detected",
                TechScanState::Denied => "Blocked by anti-cheat",
                TechScanState::Unavailable => "Unknown",
            };
            (fallback.to_string(), HudTone::Muted)
        };
        core.push(HudRow::new("Upscaler", value, tone));
    }
    if flags.present_mode && !m.present_mode.is_empty() {
        core.push(HudRow::new(
            "Present mode",
            m.present_mode.clone(),
            HudTone::Muted,
        ));
        core.push(HudRow::new(
            "Dropped (5s)",
            m.dropped_recent.to_string(),
            if m.dropped_recent > 0 {
                HudTone::Warn
            } else {
                HudTone::Muted
            },
        ));
    }
    if !core.is_empty() {
        blocks.push(HudBlock::Rows(core));
    }

    if flags.graph {
        let target_ms = if refresh > 0.0 {
            Some(1000.0 / refresh)
        } else {
            None
        };
        let caption = match target_ms {
            Some(t) => format!("FRAME TIME · {:.1} ms frame cap", t),
            None => "FRAME TIME".to_string(),
        };
        blocks.push(HudBlock::Graph {
            samples: m.graph.clone(),
            target_ms,
            caption,
        });
    }

    if flags.hardware {
        let mut hw_rows: Vec<HudRow> = Vec::new();
        hw_rows.push(HudRow::new(
            "GPU",
            if hw.gpu.trim().is_empty() {
                "Unknown".to_string()
            } else {
                short_gpu_name(&hw.gpu)
            },
            HudTone::Normal,
        ));
        let cpu_short = if hw.cpu.trim().is_empty() {
            "Unknown".to_string()
        } else {
            short_cpu_name(&hw.cpu)
        };
        hw_rows.push(HudRow::new(
            "CPU",
            if flags.hardware_full && hw.cpu_threads > 0 {
                format!("{cpu_short} · {} threads", hw.cpu_threads)
            } else {
                cpu_short
            },
            HudTone::Normal,
        ));
        hw_rows.push(HudRow::new("RAM", hw.ram_line(), HudTone::Normal));
        if flags.hardware_full {
            if !hw.vram.trim().is_empty() {
                hw_rows.push(HudRow::new("VRAM", hw.vram.clone(), HudTone::Normal));
            }
            if !hw.gpu_driver.trim().is_empty() {
                hw_rows.push(HudRow::new(
                    "GPU driver",
                    hw.gpu_driver.clone(),
                    HudTone::Normal,
                ));
            }
            hw_rows.push(HudRow::new("Display", hw.display_line(), HudTone::Normal));
            if !hw.os.trim().is_empty() {
                hw_rows.push(HudRow::new("OS", hw.os.clone(), HudTone::Normal));
            }
        }
        if !blocks.is_empty() {
            blocks.push(HudBlock::Separator);
        }
        blocks.push(HudBlock::Rows(hw_rows));
    }

    let mut tip_progress: Option<(usize, usize)> = None;
    if flags.pinned_note
        && let Some(ref note) = status.pinned_note
    {
        let lines = pinned_note_lines(note);
        if !lines.is_empty() {
            if !blocks.is_empty() {
                blocks.push(HudBlock::Separator);
            }
            let note_rows = lines
                .into_iter()
                .enumerate()
                .map(|(i, l)| HudRow::new(if i == 0 { "Note" } else { "" }, l, HudTone::Accent))
                .collect();
            blocks.push(HudBlock::Rows(note_rows));
        }
    }
    if flags.tips && flags.tips_count > 0 && !tip_pool.is_empty() {
        let mut picked: Vec<String> = Vec::new();
        for i in 0..flags.tips_count.min(tip_pool.len()) {
            let tip = tip_pool[(tip_slot + i) % tip_pool.len()].clone();
            if !tip.trim().is_empty() && !picked.iter().any(|t| t == &tip) {
                picked.push(tip);
            }
        }
        if !picked.is_empty() {
            if tip_pool.len() > 1 {
                tip_progress = Some(((tip_slot % tip_pool.len()) + 1, tip_pool.len()));
            }
            if !blocks.is_empty() {
                blocks.push(HudBlock::Separator);
            }
            blocks.push(HudBlock::Tips(picked));
        }
    }

    let hotkey_lbl = if config.hotkey.trim().is_empty() {
        OVERLAY_HOTKEY_LABEL
    } else {
        config.hotkey.trim()
    };
    let source_short = match status.source {
        FpsSourceState::Live => "FPS via PresentMon",
        FpsSourceState::NotInstalled => "FPS helper missing · see Overlay page",
        FpsSourceState::Starting => "FPS: starting PresentMon",
        FpsSourceState::NoFrames => "FPS: waiting for frames",
        FpsSourceState::Error => "FPS source error · see Overlay page",
        FpsSourceState::Idle => "FPS: idle",
    };
    let footer = if flags.width_logical < 240.0 {
        format!("Beta · {hotkey_lbl}")
    } else {
        format!("Beta · {hotkey_lbl} · {source_short}")
    };

    let mut strip_items: Vec<(String, String, HudTone)> = Vec::new();
    if flags.horizontal_strip {
        if flags.fps {
            strip_items.push(("FPS".to_string(), fps_value.clone(), fps_tone));
        }
        if flags.frametime {
            strip_items.push((
                "FT".to_string(),
                if m.frametime_ms > 0.0 {
                    format!("{:.1}ms", m.frametime_ms)
                } else {
                    "--".to_string()
                },
                HudTone::Normal,
            ));
        }
        if flags.lows {
            strip_items.push((
                "1%".to_string(),
                if m.low_1pct > 0.0 {
                    format!("{:.0}", m.low_1pct.round())
                } else {
                    "--".to_string()
                },
                HudTone::Normal,
            ));
        }
        if flags.cpu_gpu {
            if let Some(gpu_pct) = hw.gpu_usage_pct {
                strip_items.push(("GPU".to_string(), format!("{gpu_pct:.0}%"), HudTone::Accent));
            }
            if let Some(cpu_pct) = hw.cpu_usage_pct {
                strip_items.push(("CPU".to_string(), format!("{cpu_pct:.0}%"), HudTone::Normal));
            }
        }
        if flags.vram_ram {
            if let Some(vram) = hw.vram_used_gb {
                strip_items.push(("VRAM".to_string(), format!("{vram:.1}G"), HudTone::Normal));
            } else if hw.ram_used_gb > 0.0 {
                strip_items.push((
                    "RAM".to_string(),
                    format!("{:.1}G", hw.ram_used_gb),
                    HudTone::Normal,
                ));
            }
        }
        if flags.session_timer && effective_session_secs > 0.0 {
            strip_items.push((
                "TIME".to_string(),
                format_session_timer(effective_session_secs),
                HudTone::Muted,
            ));
        }
        if flags.clock {
            strip_items.push(("CLK".to_string(), local_clock_hhmm(), HudTone::Muted));
        }
    }

    HudContent {
        header: format!(
            "OLauncher · BETA · {}",
            config.preset.label().to_uppercase()
        ),
        game: if status.target_label.trim().is_empty() {
            "No game detected".to_string()
        } else {
            status.target_label.clone()
        },
        fps_value,
        fps_unit: "FPS".to_string(),
        fps_tone,
        status_state: status.source,
        hero_badge,
        tip_progress,
        blocks,
        strip_items,
        footer,
        flags,
        palette: palette.clone(),
        opacity: config.opacity.clamp(0.4, 1.0),
        anchor: config.anchor,
        offset_x: config.offset_x.clamp(-4000, 4000),
        offset_y: config.offset_y.clamp(-4000, 4000),
        user_scale: config.scale.clamp(0.7, 1.8),
    }
}

#[cfg(test)]
pub fn build_tip_pool(live: &[String], fetched: &[String]) -> Vec<String> {
    build_tip_pool_with_hotkey(live, fetched, OVERLAY_HOTKEY_LABEL)
}

pub fn build_tip_pool_with_hotkey(live: &[String], fetched: &[String], hotkey: &str) -> Vec<String> {
    let mut pool: Vec<String> = Vec::new();
    let hk = if hotkey.trim().is_empty() {
        OVERLAY_HOTKEY_LABEL
    } else {
        hotkey.trim()
    };
    let defaults = [
        format!("Press {hk} to show or hide this overlay."),
        "Quick lookups for this game: PCGamingWiki, Steam Guides, Reddit, HowLongToBeat and more in OLauncher > Overlay.".to_string(),
    ];
    for tip in live.iter().chain(fetched.iter()).chain(defaults.iter()) {
        let t = tip.trim();
        if !t.is_empty() && !pool.iter().any(|p| p == t) {
            pool.push(t.to_string());
        }
    }
    pool
}

// ---------------- Controller ----------------

pub struct OverlayController {
    #[cfg(windows)]
    stop: Arc<AtomicBool>,
    #[cfg(windows)]
    handle: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl OverlayController {
    pub fn start(shared: Arc<Mutex<OverlayShared>>, tools_dir: PathBuf) -> Self {
        #[cfg(windows)]
        {
            let stop = Arc::new(AtomicBool::new(false));
            let stop_thread = stop.clone();
            let shared_thread = shared.clone();
            let handle = std::thread::Builder::new()
                .name("olauncher-overlay".to_string())
                .spawn(move || {
                    win::run_overlay_thread(shared_thread, tools_dir, stop_thread);
                })
                .ok();
            let _ = &shared;
            Self {
                stop,
                handle: Mutex::new(handle),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (shared, tools_dir);
            Self {}
        }
    }

    pub fn shutdown(&self) {
        #[cfg(windows)]
        {
            self.stop.store(true, Ordering::SeqCst);
            if let Ok(mut guard) = self.handle.lock()
                && let Some(handle) = guard.take()
            {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for OverlayController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ---------------- Windows implementation ----------------

#[cfg(windows)]
mod win {
    use super::*;
    use crossbeam_channel::{Receiver, Sender, unbounded};
    use std::ffi::OsStr;
    use std::hash::{Hash, Hasher};
    use std::io::{BufRead, BufReader};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use windows_sys::Win32::Foundation::{
        CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
        BLENDFUNCTION, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC,
        CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DEVMODEW, DIB_RGB_COLORS,
        DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC,
        DeleteObject, DrawTextW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, FF_DONTCARE,
        GdiFlush, GetDC, GetDeviceCaps, GetMonitorInfoW, GetTextExtentPoint32W, HDC, HFONT,
        HGDIOBJ, HMONITOR, LOGPIXELSX, MONITORINFOEXW, MonitorFromPoint, MonitorFromWindow,
        OUT_DEFAULT_PRECIS, ReleaseDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::ProcessStatus::{
        K32EnumProcessModules, K32EnumProcessModulesEx, K32GetModuleBaseNameW, LIST_MODULES_ALL,
    };
    use windows_sys::Win32::System::Threading::{
        GetSystemTimes, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_VM_READ, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GWLP_USERDATA, GetForegroundWindow,
        GetWindowThreadProcessId, HWND_TOPMOST, IsWindow, IsWindowVisible, MSG, PM_REMOVE,
        PeekMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
        UpdateLayeredWindow, WM_ERASEBKGND, WM_HOTKEY, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    const HOTKEY_ID: i32 = 0x4F4C;
    const VK_O: u32 = 0x4F;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const HTTRANSPARENT: isize = -1;

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn colorref(rgb: [u8; 3]) -> u32 {
        (rgb[0] as u32) | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16)
    }

    fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
        let t = t.clamp(0.0, 1.0);
        [
            (a[0] as f32 * (1.0 - t) + b[0] as f32 * t).round() as u8,
            (a[1] as f32 * (1.0 - t) + b[1] as f32 * t).round() as u8,
            (a[2] as f32 * (1.0 - t) + b[2] as f32 * t).round() as u8,
        ]
    }

    fn tone_color(tone: HudTone, palette: &HudPalette) -> [u8; 3] {
        match tone {
            HudTone::Normal => palette.text,
            HudTone::Accent => palette.accent,
            HudTone::Accent2 => palette.accent2,
            HudTone::Good => [106, 240, 178],
            HudTone::Warn => [246, 198, 86],
            HudTone::Bad => [246, 108, 108],
            HudTone::Muted => palette.muted,
        }
    }

    // ---------- Hardware probe helpers ----------

    pub fn fill_hardware(hw: &mut OverlayHardware) {
        // Display mode (primary display, current resolution and refresh rate).
        unsafe {
            let mut dm: DEVMODEW = std::mem::zeroed();
            dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) != 0 {
                hw.display_w = dm.dmPelsWidth;
                hw.display_h = dm.dmPelsHeight;
                hw.refresh_hz = dm.dmDisplayFrequency;
            }
        }
        // GPU VRAM and driver version from the display adapter registry class.
        if let Some((vram, driver)) = probe_gpu_registry(&hw.gpu) {
            if !vram.is_empty() {
                hw.vram = vram;
            }
            if !driver.is_empty() {
                hw.gpu_driver = driver;
            }
        }
    }

    fn probe_gpu_registry(gpu_name: &str) -> Option<(String, String)> {
        use winreg::RegKey;
        use winreg::enums::*;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let class = hklm
            .open_subkey(
                r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
            )
            .ok()?;
        let wanted = gpu_name.trim().to_ascii_lowercase();
        let mut best_match: Option<(u64, u64, String, String)> = None;
        let mut best_any: Option<(u64, u64, String, String)> = None;
        for name in class.enum_keys().flatten() {
            if !name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let Ok(sub) = class.open_subkey(&name) else {
                continue;
            };
            let desc: String = sub.get_value("DriverDesc").unwrap_or_default();
            if desc.trim().is_empty() {
                continue;
            }
            let driver: String = sub.get_value("DriverVersion").unwrap_or_default();
            let mut bytes: u64 = 0;
            if let Ok(raw) = sub.get_raw_value("HardwareInformation.qwMemorySize") {
                if raw.bytes.len() >= 8 {
                    let mut arr = [0u8; 8];
                    arr.copy_from_slice(&raw.bytes[..8]);
                    bytes = u64::from_le_bytes(arr);
                } else if raw.bytes.len() >= 4 {
                    let mut arr = [0u8; 4];
                    arr.copy_from_slice(&raw.bytes[..4]);
                    bytes = u32::from_le_bytes(arr) as u64;
                }
            }
            let dl = desc.to_ascii_lowercase();
            let is_match = !wanted.is_empty()
                && (dl == wanted
                    || dl.contains(&wanted)
                    || wanted.contains(&dl)
                    || gpu_model_key(&dl) == gpu_model_key(&wanted));
            let entry = (bytes, 0u64, desc.clone(), driver.clone());
            if is_match && best_match.as_ref().is_none_or(|b| bytes > b.0) {
                best_match = Some(entry.clone());
            }
            if best_any.as_ref().is_none_or(|b| bytes > b.0) {
                best_any = Some(entry);
            }
        }
        let chosen = best_match.or(best_any)?;
        let mut vram = format_vram(chosen.0);
        if vram.is_empty() && chosen.0 == 0 {
            // Integrated adapters report shared memory; leave VRAM blank.
            vram = String::new();
        }
        Some((vram, chosen.3))
    }

    fn gpu_model_key(desc: &str) -> String {
        // Pull the last two meaningful tokens, e.g. "rtx 5070 ti" or "rx 7900 xtx".
        let tokens: Vec<&str> = desc
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        let idx = tokens
            .iter()
            .position(|t| {
                let l = t.to_ascii_lowercase();
                l.chars().any(|c| c.is_ascii_digit())
            })
            .unwrap_or(0);
        tokens[idx..].join(" ")
    }

    // ---------- Process / module helpers ----------

    pub fn scan_process_modules(pid: u32) -> Result<Vec<String>, TechScanState> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
            if h.is_null() {
                return Err(TechScanState::Denied);
            }
            let mut modules: Vec<*mut std::ffi::c_void> = vec![std::ptr::null_mut(); 1536];
            let mut needed: u32 = 0;
            let buf_bytes = (modules.len() * std::mem::size_of::<*mut std::ffi::c_void>()) as u32;
            let mut ok = K32EnumProcessModulesEx(
                h,
                modules.as_mut_ptr(),
                buf_bytes,
                &mut needed,
                LIST_MODULES_ALL,
            );
            if ok == 0 {
                ok = K32EnumProcessModules(h, modules.as_mut_ptr(), buf_bytes, &mut needed);
            }
            if ok == 0 {
                let limited = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                let denied = limited.is_null();
                if !limited.is_null() {
                    CloseHandle(limited);
                }
                CloseHandle(h);
                return Err(if denied {
                    TechScanState::Denied
                } else {
                    TechScanState::Unavailable
                });
            }
            let count =
                (needed as usize / std::mem::size_of::<*mut std::ffi::c_void>()).min(modules.len());
            let mut names = Vec::with_capacity(count);
            let mut buf = [0u16; 260];
            for m in modules.iter().take(count) {
                let n = K32GetModuleBaseNameW(h, *m, buf.as_mut_ptr(), buf.len() as u32);
                if n > 0 {
                    names.push(String::from_utf16_lossy(&buf[..n as usize]));
                }
            }
            CloseHandle(h);
            Ok(names)
        }
    }

    // ---------- Non-admin live telemetry (CPU GetSystemTimes + GPU PDH English counters) ----------

    #[derive(Default)]
    struct CpuMonitor {
        prev_idle: u64,
        prev_total: u64,
        initialized: bool,
    }

    impl CpuMonitor {
        fn sample(&mut self) -> Option<f32> {
            use windows_sys::Win32::Foundation::FILETIME;
            let ft_u64 = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
            let mut idle = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
            if ok == 0 {
                return None;
            }
            let i = ft_u64(idle);
            let t = ft_u64(kernel).saturating_add(ft_u64(user));
            if !self.initialized {
                self.prev_idle = i;
                self.prev_total = t;
                self.initialized = true;
                return None;
            }
            let di = i.saturating_sub(self.prev_idle);
            let dt = t.saturating_sub(self.prev_total);
            self.prev_idle = i;
            self.prev_total = t;
            if dt == 0 {
                return None;
            }
            let busy = dt.saturating_sub(di) as f64 / dt as f64 * 100.0;
            Some(busy.clamp(0.0, 100.0) as f32)
        }
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct PdhFmtCounterValue {
        c_status: u32,
        _pad: u32,
        double_value: f64,
    }

    #[repr(C)]
    struct PdhFmtCounterValueItemW {
        sz_name: *mut u16,
        fmt_value: PdhFmtCounterValue,
    }

    type PdhOpenQueryWFn = unsafe extern "system" fn(*const u16, usize, *mut isize) -> u32;
    type PdhAddEnglishCounterWFn = unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> u32;
    type PdhCollectQueryDataFn = unsafe extern "system" fn(isize) -> u32;
    type PdhGetFormattedCounterArrayWFn =
        unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut PdhFmtCounterValueItemW) -> u32;
    type PdhCloseQueryFn = unsafe extern "system" fn(isize) -> u32;

    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
    const PDH_MORE_DATA: u32 = 0x8000_07D2;

    struct PdhGpuMonitor {
        query: isize,
        gpu_util_counter: isize,
        vram_used_counter: isize,
        collect: PdhCollectQueryDataFn,
        get_array: PdhGetFormattedCounterArrayWFn,
        close: PdhCloseQueryFn,
        primed: bool,
    }

    impl PdhGpuMonitor {
        fn try_new() -> Option<Self> {
            unsafe {
                let lib_name = wide("pdh.dll");
                let hmod = LoadLibraryW(lib_name.as_ptr());
                if hmod.is_null() {
                    return None;
                }
                let open: PdhOpenQueryWFn = std::mem::transmute(GetProcAddress(hmod, c"PdhOpenQueryW".as_ptr().cast())?);
                let add_en: PdhAddEnglishCounterWFn = std::mem::transmute(GetProcAddress(hmod, c"PdhAddEnglishCounterW".as_ptr().cast())?);
                let collect: PdhCollectQueryDataFn = std::mem::transmute(GetProcAddress(hmod, c"PdhCollectQueryData".as_ptr().cast())?);
                let get_array: PdhGetFormattedCounterArrayWFn = std::mem::transmute(GetProcAddress(hmod, c"PdhGetFormattedCounterArrayW".as_ptr().cast())?);
                let close: PdhCloseQueryFn = std::mem::transmute(GetProcAddress(hmod, c"PdhCloseQuery".as_ptr().cast())?);

                let mut query: isize = 0;
                if open(std::ptr::null(), 0, &mut query) != 0 || query == 0 {
                    return None;
                }
                let mut gpu_c: isize = 0;
                let gpu_path = wide(r"\GPU Engine(*engtype_3D)\Utilization Percentage");
                let _ = add_en(query, gpu_path.as_ptr(), 0, &mut gpu_c);
                let mut vram_c: isize = 0;
                let vram_path = wide(r"\GPU Adapter Memory(*)\Dedicated Usage");
                let _ = add_en(query, vram_path.as_ptr(), 0, &mut vram_c);
                if gpu_c == 0 && vram_c == 0 {
                    let _ = close(query);
                    return None;
                }
                Some(Self {
                    query,
                    gpu_util_counter: gpu_c,
                    vram_used_counter: vram_c,
                    collect,
                    get_array,
                    close,
                    primed: false,
                })
            }
        }

        fn sum_counter(&self, counter: isize) -> Option<f64> {
            if counter == 0 {
                return None;
            }
            unsafe {
                let mut buf_size: u32 = 0;
                let mut item_count: u32 = 0;
                let st = (self.get_array)(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    std::ptr::null_mut(),
                );
                if st != PDH_MORE_DATA || buf_size == 0 || buf_size > 2 * 1024 * 1024 {
                    return None;
                }
                let mut buf = vec![0u8; buf_size as usize];
                let st2 = (self.get_array)(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    buf.as_mut_ptr().cast(),
                );
                if st2 != 0 || item_count == 0 {
                    return None;
                }
                let items = std::slice::from_raw_parts(
                    buf.as_ptr() as *const PdhFmtCounterValueItemW,
                    item_count as usize,
                );
                let mut sum = 0.0f64;
                for it in items {
                    if it.fmt_value.c_status == 0 && it.fmt_value.double_value.is_finite() {
                        sum += it.fmt_value.double_value.max(0.0);
                    }
                }
                Some(sum)
            }
        }

        fn sample(&mut self) -> (Option<f32>, Option<f32>) {
            unsafe {
                if (self.collect)(self.query) != 0 {
                    return (None, None);
                }
            }
            if !self.primed {
                self.primed = true;
                return (None, None);
            }
            let gpu_pct = self
                .sum_counter(self.gpu_util_counter)
                .map(|v| v.clamp(0.0, 100.0) as f32);
            let vram_gb = self
                .sum_counter(self.vram_used_counter)
                .map(|bytes| (bytes / (1024.0 * 1024.0 * 1024.0)).max(0.0) as f32);
            (gpu_pct, vram_gb)
        }
    }

    impl Drop for PdhGpuMonitor {
        fn drop(&mut self) {
            if self.query != 0 {
                unsafe {
                    let _ = (self.close)(self.query);
                }
            }
        }
    }

    struct FontSet {
        scale_q: u32,
        translucent: bool,
        header: HFONT,
        game: HFONT,
        fps: HFONT,
        unit: HFONT,
        badge: HFONT,
        label: HFONT,
        value: HFONT,
        small: HFONT,
        tip: HFONT,
        graph_lbl: HFONT,
    }

    impl FontSet {
        unsafe fn new(scale: f32, translucent: bool) -> Self {
            let quality = if translucent {
                ANTIALIASED_QUALITY
            } else {
                CLEARTYPE_QUALITY
            };
            unsafe {
                Self {
                    scale_q: (scale * 100.0).round() as u32,
                    translucent,
                    header: make_font(9.0 * scale, 700, "Segoe UI", quality),
                    game: make_font(14.0 * scale, 600, "Segoe UI", quality),
                    fps: make_font(37.0 * scale, 700, "Segoe UI", quality),
                    unit: make_font(10.0 * scale, 600, "Segoe UI", quality),
                    badge: make_font(9.0 * scale, 700, "Segoe UI", quality),
                    label: make_font(10.8 * scale, 400, "Segoe UI", quality),
                    value: make_font(10.8 * scale, 600, "Segoe UI", quality),
                    small: make_font(8.8 * scale, 400, "Segoe UI", quality),
                    tip: make_font(10.3 * scale, 400, "Segoe UI", quality),
                    graph_lbl: make_font(8.2 * scale, 700, "Segoe UI", quality),
                }
            }
        }
    }

    impl Drop for FontSet {
        fn drop(&mut self) {
            unsafe {
                for f in [
                    self.header,
                    self.game,
                    self.fps,
                    self.unit,
                    self.badge,
                    self.label,
                    self.value,
                    self.small,
                    self.tip,
                    self.graph_lbl,
                ] {
                    if !f.is_null() {
                        DeleteObject(f);
                    }
                }
            }
        }
    }

    fn process_image_path(pid: u32) -> Option<String> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            if ok == 0 {
                return None;
            }
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    fn process_exe_name(pid: u32) -> Option<String> {
        let path = process_image_path(pid)?;
        Path::new(&path)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
    }

    fn foreground_process() -> Option<(HWND, u32, String, Option<String>)> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return None;
            }
            let path = process_image_path(pid);
            let exe = path
                .as_deref()
                .and_then(|p| Path::new(p).file_name())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            Some((hwnd, pid, exe, path))
        }
    }

    fn find_window_for_pid(target_pid: u32) -> HWND {
        struct Search {
            pid: u32,
            found: HWND,
        }
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
            unsafe {
                let s = &mut *(lparam as *mut Search);
                let mut pid: u32 = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid == s.pid && IsWindowVisible(hwnd) != 0 {
                    let mut rect: RECT = std::mem::zeroed();
                    if windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rect)
                        != 0
                        && (rect.right - rect.left) >= 200
                        && (rect.bottom - rect.top) >= 150
                    {
                        s.found = hwnd;
                        return 0;
                    }
                }
                1
            }
        }
        let mut search = Search {
            pid: target_pid,
            found: std::ptr::null_mut(),
        };
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::EnumWindows(
                Some(enum_cb),
                &mut search as *mut Search as LPARAM,
            );
        }
        search.found
    }

    fn is_shell_exe(exe: &str) -> bool {
        let e = exe.to_ascii_lowercase();
        matches!(
            e.as_str(),
            "explorer.exe"
                | "searchhost.exe"
                | "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "textinputhost.exe"
                | "lockapp.exe"
                | "applicationframehost.exe"
                | "taskmgr.exe"
                | "dwm.exe"
                | "nvcontainer.exe"
                | "gamebar.exe"
                | "gamebarpresencewriter.exe"
                | "olauncher-setup.exe"
                | ""
        )
    }

    fn pretty_exe_label(exe: &str) -> String {
        let base = exe
            .strip_suffix(".exe")
            .or_else(|| exe.strip_suffix(".EXE"))
            .unwrap_or(exe);
        base.replace(['_', '-'], " ")
    }

    // ---------- Overlay thread runtime ----------

    enum WorkerMsg {
        Frame { id: u64, frame: PresentFrame },
        Note { id: u64, line: String, is_err: bool },
        Header { id: u64 },
    }

    struct FpsWorker {
        id: u64,
        child: Child,
        stderr_thread: Option<std::thread::JoinHandle<()>>,
    }

    struct Runtime {
        manual_on: bool,
        manual_off: bool,
        hotkey_pending: bool,
        last_toggle_req: u32,
        hotkey_registered: bool,
        hotkey_wanted: bool,
        hotkey_spec: String,
        last_hotkey_retry: Instant,
        pm: Option<PathBuf>,
        pm_key: String,
        last_pm_scan: Option<Instant>,
        worker: Option<FpsWorker>,
        worker_id: u64,
        tx: Sender<WorkerMsg>,
        rx: Receiver<WorkerMsg>,
        worker_key: String,
        worker_notes: Vec<String>,
        worker_had_error: bool,
        worker_header: bool,
        worker_cooldown: Option<Instant>,
        etw_access_denied: bool,
        aggregator: FrameAggregator,
        tech: TechInfo,
        last_tech_scan: Option<Instant>,
        tech_pid: Option<u32>,
        hardware: OverlayHardware,
        cpu_mon: CpuMonitor,
        gpu_mon: Option<PdhGpuMonitor>,
        last_ram_poll: Instant,
        last_sys_poll: Instant,
        font_cache: Option<FontSet>,
        last_draw: Option<Instant>,
        last_draw_sig: u64,
        last_topmost_assert: Instant,
        last_geometry: (i32, i32, i32, i32),
        last_mon: Option<RECT>,
        tips_started: Instant,
        visible: bool,
        crosshair_visible: bool,
        last_crosshair_sig: u64,
        start: Instant,
        last_worker_error: Option<String>,
    }

    struct SharedSnap {
        config: OverlayConfig,
        accent: [u8; 3],
        accent2: [u8; 3],
        bg: [u8; 3],
        text: [u8; 3],
        muted: [u8; 3],
        hardware: OverlayHardware,
        target: Option<OverlayTarget>,
        auto_game_running: bool,
        tips: Vec<String>,
        toggle_request: u32,
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_ERASEBKGND => 1,
            WM_NCHITTEST => HTTRANSPARENT as LRESULT,
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn send_worker_msg(tx: &Sender<WorkerMsg>, id: u64, frame: PresentFrame) {
        let _ = tx.send(WorkerMsg::Frame { id, frame });
    }

    fn start_worker(
        pm_path: &Path,
        pid: Option<u32>,
        exe: &str,
        id: u64,
        key: &str,
        tx: &Sender<WorkerMsg>,
    ) -> Result<FpsWorker, String> {
        let mut cmd = Command::new(pm_path);
        cmd.args(build_presentmon_args(pid, exe));
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed starting PresentMon: {e}"))?;
        if let Some(stdout) = child.stdout.take() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                let mut header: Option<CsvHeader> = None;
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if header.is_none() {
                        if let Some(h) = parse_csv_header(trimmed) {
                            header = Some(h);
                            let _ = tx.send(WorkerMsg::Header { id });
                            continue;
                        }
                        if presentmon_line_is_error(trimmed) {
                            let _ = tx.send(WorkerMsg::Note {
                                id,
                                line: trimmed.chars().take(240).collect(),
                                is_err: true,
                            });
                        }
                        continue;
                    }
                    if let Some(h) = header.as_ref()
                        && let Some(frame) = parse_present_row(h, trimmed)
                    {
                        send_worker_msg(&tx, id, frame);
                    }
                }
            });
        }
        let stderr_thread = if let Some(mut stderr) = child.stderr.take() {
            let tx = tx.clone();
            Some(std::thread::spawn(move || {
                use std::io::Read;
                let mut raw: Vec<u8> = Vec::with_capacity(512);
                let mut chunk = [0u8; 1024];
                let mut mode_utf16: Option<bool> = None;
                let mut pending = String::new();
                let flush_lines = |text: &str, pending: &mut String, tx: &Sender<WorkerMsg>| {
                    pending.push_str(text);
                    if pending.len() > 8192 {
                        let target_cut = pending.len().saturating_sub(4096);
                        let cut = pending.floor_char_boundary(target_cut);
                        if let Some(pos) = pending[cut..].find('\n') {
                            pending.drain(..cut + pos + 1);
                        } else {
                            pending.clear();
                        }
                    }
                    while let Some(nl) = pending.find('\n') {
                        let line = pending[..nl].trim().to_string();
                        pending.drain(..=nl);
                        if !line.is_empty() && presentmon_line_is_error(&line) {
                            let _ = tx.send(WorkerMsg::Note {
                                id,
                                line: line.chars().take(240).collect(),
                                is_err: true,
                            });
                        }
                    }
                };
                loop {
                    match stderr.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&chunk[..n]);
                            if mode_utf16.is_none() {
                                if raw.len() < 2 {
                                    continue;
                                }
                                mode_utf16 = Some(
                                    raw.starts_with(&[0xFF, 0xFE])
                                        || raw
                                            .iter()
                                            .skip(1)
                                            .step_by(2)
                                            .take(16)
                                            .filter(|b| **b == 0)
                                            .count()
                                            >= 3,
                                );
                            }
                            let is_u16 = mode_utf16.unwrap_or(false);
                            if is_u16 {
                                let even = raw.len() & !1;
                                if even >= 2 {
                                    let decoded = decode_presentmon_console(&raw[..even]);
                                    raw.drain(..even);
                                    flush_lines(&decoded, &mut pending, &tx);
                                }
                            } else {
                                let decoded = decode_presentmon_console(&raw);
                                raw.clear();
                                flush_lines(&decoded, &mut pending, &tx);
                            }
                        }
                        Err(_) => break,
                    }
                }
                if !raw.is_empty() {
                    let decoded = decode_presentmon_console(&raw);
                    pending.push_str(&decoded);
                }
                let tail = pending.trim();
                if !tail.is_empty() && presentmon_line_is_error(tail) {
                    let _ = tx.send(WorkerMsg::Note {
                        id,
                        line: tail.chars().take(240).collect(),
                        is_err: true,
                    });
                }
            }))
        } else {
            None
        };
        let _ = key;
        Ok(FpsWorker {
            id,
            child,
            stderr_thread,
        })
    }

    fn stop_worker(rt: &mut Runtime) {
        if let Some(mut w) = rt.worker.take() {
            let _ = w.child.kill();
            let _ = w.child.wait();
            if let Some(t) = w.stderr_thread.take() {
                let _ = t.join();
            }
        }
        // Keep worker_key and worker_cooldown: the caller decides whether the
        // cooldown still applies (it must survive an unexpected worker exit).
        rt.worker_header = false;
        rt.worker_had_error = false;
        rt.worker_notes.clear();
        rt.aggregator.clear();
    }

    pub fn run_overlay_thread(
        shared: Arc<Mutex<OverlayShared>>,
        tools_dir: PathBuf,
        stop: Arc<AtomicBool>,
    ) {
        unsafe {
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name = wide("OLauncherOverlayHud");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);
            let title = wide("OLauncher Overlay (Beta)");
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 1);

            let ch_title = wide("OLauncher Crosshair");
            let ch_hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                ch_title.as_ptr(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if !ch_hwnd.is_null() {
                SetWindowLongPtrW(ch_hwnd, GWLP_USERDATA, 1);
            }

            let (tx, rx) = unbounded();
            let mut rt = Runtime {
                manual_on: false,
                manual_off: false,
                hotkey_pending: false,
                last_toggle_req: 0,
                hotkey_registered: false,
                hotkey_wanted: false,
                hotkey_spec: String::new(),
                last_hotkey_retry: Instant::now() - Duration::from_secs(10),
                pm: None,
                pm_key: String::new(),
                last_pm_scan: None,
                worker: None,
                worker_id: 0,
                tx,
                rx,
                worker_key: String::new(),
                worker_notes: Vec::new(),
                worker_had_error: false,
                worker_header: false,
                worker_cooldown: None,
                etw_access_denied: false,
                aggregator: FrameAggregator::default(),
                tech: TechInfo::default(),
                last_tech_scan: None,
                tech_pid: None,
                hardware: OverlayHardware::default(),
                cpu_mon: CpuMonitor::default(),
                gpu_mon: PdhGpuMonitor::try_new(),
                last_ram_poll: Instant::now() - Duration::from_secs(10),
                last_sys_poll: Instant::now() - Duration::from_secs(10),
                font_cache: None,
                last_draw: None,
                last_draw_sig: 0,
                last_topmost_assert: Instant::now() - Duration::from_secs(10),
                last_geometry: (0, 0, 0, 0),
                last_mon: None,
                tips_started: Instant::now(),
                visible: false,
                crosshair_visible: false,
                last_crosshair_sig: 0,
                start: Instant::now(),
                last_worker_error: None,
            };

            let mut msg: MSG = std::mem::zeroed();
            while !stop.load(Ordering::Relaxed) {
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_HOTKEY && msg.wParam as i32 == HOTKEY_ID {
                        rt.hotkey_pending = true;
                    } else {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                if IsWindow(hwnd) == 0 {
                    break;
                }
                tick(&shared, &tools_dir, hwnd, ch_hwnd, &mut rt);
                let sleep_ms = if rt.visible { 50 } else { 200 };
                std::thread::sleep(Duration::from_millis(sleep_ms));
            }

            stop_worker(&mut rt);
            rt.font_cache = None;
            if rt.hotkey_registered {
                UnregisterHotKey(hwnd, HOTKEY_ID);
            }
            if !ch_hwnd.is_null() {
                if rt.crosshair_visible {
                    ShowWindow(ch_hwnd, SW_HIDE);
                }
                SetWindowLongPtrW(ch_hwnd, GWLP_USERDATA, 0);
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(ch_hwnd);
            }
            if rt.visible {
                ShowWindow(hwnd, SW_HIDE);
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
    }

    fn snapshot_shared(shared: &Arc<Mutex<OverlayShared>>) -> SharedSnap {
        let g = shared.lock().unwrap_or_else(|e| e.into_inner());
        SharedSnap {
            config: g.config.clone(),
            accent: g.accent,
            accent2: g.accent_secondary,
            bg: g.bg,
            text: g.text,
            muted: g.muted,
            hardware: g.hardware.clone(),
            target: g.target.clone(),
            auto_game_running: g.auto_game_running,
            tips: g.tips.clone(),
            toggle_request: g.toggle_request,
        }
    }

    fn write_status(shared: &Arc<Mutex<OverlayShared>>, rt: &Runtime, status: OverlayStatus) {
        let mut g = shared.lock().unwrap_or_else(|e| e.into_inner());
        g.hardware = rt.hardware.clone();
        g.status = status;
    }

    #[allow(unused_assignments)]
    fn tick(
        shared: &Arc<Mutex<OverlayShared>>,
        tools_dir: &Path,
        hwnd: HWND,
        ch_hwnd: HWND,
        rt: &mut Runtime,
    ) {
        let now = Instant::now();
        let snap = snapshot_shared(shared);

        // If the master switch is disabled, clear any latched manual-on state so toggling
        // back on never pops up unexpectedly.
        if !snap.config.enabled {
            rt.manual_on = false;
            rt.manual_off = false;
            rt.hotkey_pending = false;
        }

        // A finished auto-show session (game exited or option off) clears any manual hide.
        if !snap.config.auto_show_in_games || !snap.auto_game_running {
            rt.manual_off = false;
        }

        let mut toggle = rt.hotkey_pending;
        rt.hotkey_pending = false;
        if snap.toggle_request != rt.last_toggle_req {
            let diff = snap.toggle_request.wrapping_sub(rt.last_toggle_req);
            rt.last_toggle_req = snap.toggle_request;
            if diff % 2 == 1 {
                toggle = !toggle;
            }
        }
        if toggle && snap.config.enabled {
            let auto_show =
                snap.config.auto_show_in_games && snap.auto_game_running && !rt.manual_off;
            let visible_now = snap.config.enabled && (rt.manual_on || auto_show);
            if visible_now {
                // Hide: also suppress auto-show until the current game session ends.
                rt.manual_on = false;
                rt.manual_off = true;
            } else {
                rt.manual_on = true;
                rt.manual_off = false;
            }
            rt.etw_access_denied = false;
            rt.last_draw = None;
        }

        // Hotkey registration follows config; retry every 5 s if it failed.
        let want_hotkey = snap.config.hotkey_enabled;
        if want_hotkey != rt.hotkey_wanted || snap.config.hotkey != rt.hotkey_spec {
            if rt.hotkey_registered {
                unsafe {
                    UnregisterHotKey(hwnd, HOTKEY_ID);
                }
                rt.hotkey_registered = false;
            }
            rt.hotkey_wanted = want_hotkey;
            rt.hotkey_spec = snap.config.hotkey.clone();
            rt.last_hotkey_retry = now - Duration::from_secs(10);
        }
        if rt.hotkey_wanted
            && !rt.hotkey_registered
            && rt.last_hotkey_retry.elapsed() >= Duration::from_secs(5)
        {
            let (mods, vk) = crate::hotkey::parse_hotkey(&rt.hotkey_spec).unwrap_or((
                crate::hotkey::MOD_CTRL_BIT | crate::hotkey::MOD_SHIFT_BIT,
                VK_O,
            ));
            let ok = unsafe { RegisterHotKey(hwnd, HOTKEY_ID, mods | MOD_NOREPEAT, vk) };
            rt.hotkey_registered = ok != 0;
            rt.last_hotkey_retry = now;
        }

        // Merge hardware probes (keep live RAM usage).
        if rt.hardware.gpu != snap.hardware.gpu
            || rt.hardware.cpu != snap.hardware.cpu
            || rt.hardware.display_w != snap.hardware.display_w
            || rt.hardware.refresh_hz != snap.hardware.refresh_hz
        {
            let used = rt.hardware.ram_used_gb;
            rt.hardware = snap.hardware.clone();
            if rt.hardware.ram_used_gb <= 0.0 {
                rt.hardware.ram_used_gb = used;
            }
        }
        if rt.last_ram_poll.elapsed() > Duration::from_secs(2)
            && let Some((used, total)) = live_ram_used_gb()
        {
            rt.hardware.ram_used_gb = used;
            if rt.hardware.ram_total_gb <= 0.0 {
                rt.hardware.ram_total_gb = total;
            }
            rt.last_ram_poll = Instant::now();
        }
        if (rt.visible || snap.config.enabled)
            && rt.last_sys_poll.elapsed() >= Duration::from_millis(1500)
        {
            if let Some(cpu_pct) = rt.cpu_mon.sample() {
                rt.hardware.cpu_usage_pct = Some(cpu_pct);
            }
            if let Some(ref mut gpu_mon) = rt.gpu_mon {
                let (gpu_pct, vram_gb) = gpu_mon.sample();
                if gpu_pct.is_some() {
                    rt.hardware.gpu_usage_pct = gpu_pct;
                }
                if vram_gb.is_some() {
                    rt.hardware.vram_used_gb = vram_gb;
                }
            }
            rt.last_sys_poll = now;
        }

        let auto_show = snap.config.auto_show_in_games && snap.auto_game_running && !rt.manual_off;
        let visible = snap.config.enabled && (rt.manual_on || auto_show);
        let pm_key = format!("{}|{}", snap.config.presentmon_path, tools_dir.display());
        if rt.pm_key != pm_key
            || rt
                .last_pm_scan
                .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(5))
        {
            rt.pm = find_presentmon(&snap.config.presentmon_path, tools_dir);
            rt.pm_key = pm_key;
            rt.last_pm_scan = Some(now);
        }
        let pm = rt.pm.clone();
        let pm_display = pm
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        if !visible {
            if rt.visible {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                }
                rt.visible = false;
            }
            if rt.crosshair_visible && !ch_hwnd.is_null() {
                unsafe {
                    ShowWindow(ch_hwnd, SW_HIDE);
                }
                rt.crosshair_visible = false;
            }
            if rt.worker.is_some() {
                stop_worker(rt);
            }
            rt.worker_key.clear();
            rt.worker_cooldown = None;
            rt.etw_access_denied = false;
            rt.last_worker_error = None;
            rt.aggregator.clear();
            write_status(
                shared,
                rt,
                OverlayStatus {
                    visible: false,
                    hotkey_ok: rt.hotkey_registered,
                    etw_access_denied: false,
                    source: FpsSourceState::Idle,
                    source_detail: "Overlay is hidden".to_string(),
                    presentmon_path: pm_display,
                    target_label: "Overlay hidden".to_string(),
                    ..Default::default()
                },
            );
            return;
        }

        // Resolve the active target: tracked game first, otherwise the foreground process.
        let fg = foreground_process();
        let fg_pid = fg.as_ref().map(|(_, p, _, _)| *p).unwrap_or(0);
        let self_pid = std::process::id();
        let (label, pid, exe, tracked_game, target_hwnd) = if let Some(ref t) = snap.target {
            if let Some(tpid) = t.pid {
                let exe_name = if !t.exe_name.is_empty() {
                    t.exe_name.clone()
                } else {
                    process_exe_name(tpid).unwrap_or_default()
                };
                let hwnd_hint = fg
                    .as_ref()
                    .filter(|(_, fp, _, _)| *fp == tpid)
                    .map(|(h, _, _, _)| *h)
                    .unwrap_or_else(|| find_window_for_pid(tpid));
                (t.title.clone(), Some(tpid), exe_name, true, hwnd_hint)
            } else if let Some((fh, fp, fe, fpath)) = fg.as_ref()
                && !is_shell_exe(fe)
                && match_target_foreground(t, *fp, fe, fpath.as_deref(), self_pid)
            {
                (t.title.clone(), Some(*fp), fe.clone(), true, *fh)
            } else {
                (
                    t.title.clone(),
                    None,
                    t.exe_name.clone(),
                    true,
                    std::ptr::null_mut(),
                )
            }
        } else {
            match fg {
                Some((fh, fp, ref fe, _)) if !is_shell_exe(fe) && !fe.is_empty() => {
                    let label = if fp == self_pid || fe.eq_ignore_ascii_case("olauncher.exe") {
                        "OLauncher (preview)".to_string()
                    } else {
                        pretty_exe_label(fe)
                    };
                    (label, Some(fp), fe.clone(), false, fh)
                }
                _ => (
                    "No game detected".to_string(),
                    None,
                    String::new(),
                    false,
                    std::ptr::null_mut(),
                ),
            }
        };

        // Update monitor resolution & refresh rate dynamically for the target game's monitor.
        let (mon_rect, mon_mode) = active_monitor_info(target_hwnd, rt.last_mon);
        rt.last_mon = Some(mon_rect);
        if let Some((mw, mh, mhz)) = mon_mode
            && mw > 0
            && mh > 0
        {
            rt.hardware.display_w = mw;
            rt.hardware.display_h = mh;
            if mhz > 0 {
                rt.hardware.refresh_hz = mhz;
            }
        }

        // Hide temporarily if the user enabled hide_when_unfocused and alt-tabbed away from the tracked game.
        let unfocused_hide = snap.config.hide_when_unfocused
            && tracked_game
            && !rt.manual_on
            && pid.is_some_and(|p| fg_pid != 0 && fg_pid != p && fg_pid != self_pid);
        if unfocused_hide {
            if rt.visible {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                }
                rt.visible = false;
            }
            if rt.crosshair_visible && !ch_hwnd.is_null() {
                unsafe {
                    ShowWindow(ch_hwnd, SW_HIDE);
                }
                rt.crosshair_visible = false;
            }
            return;
        }

        // Never spawn PresentMon against OLauncher itself.
        let is_self_target = pid == Some(self_pid) || exe.eq_ignore_ascii_case("olauncher.exe");

        let key = if is_self_target {
            String::new()
        } else if let Some(p) = pid {
            format!("pid:{p}|{}", exe)
        } else if !exe.is_empty() {
            format!("exe:{}", exe.to_ascii_lowercase())
        } else {
            String::new()
        };
        if key != rt.worker_key {
            stop_worker(rt);
            rt.worker_key = key.clone();
            rt.worker_cooldown = None;
            rt.etw_access_denied = false;
            rt.last_worker_error = None;
            rt.tech_pid = None;
            rt.last_tech_scan = None;
        }

        // Anti-cheat-safe single process module scan per tracked game PID (never re-scan every 12s,
        // never scan non-game foreground apps, never retry after Denied).
        if !snap.config.scan_game_modules {
            rt.tech = TechInfo {
                state: TechScanState::NotScanned,
                note: "Module scan disabled in Overlay settings.".to_string(),
                ..Default::default()
            };
        } else if tracked_game && !is_self_target {
            let need_tech = match (pid, rt.tech_pid) {
                (Some(p), Some(prev)) => p != prev,
                (Some(_), None) => true,
                (None, _) => rt.tech.state != TechScanState::Unavailable,
            };
            if need_tech {
                if let Some(p) = pid {
                    match scan_process_modules(p) {
                        Ok(names) => {
                            let cls = classify_module_names(&names);
                            rt.tech = TechInfo {
                                state: TechScanState::Ok,
                                upscalers: cls.upscalers,
                                frame_gen: cls.frame_gen,
                                modules_scanned: names.len(),
                                note: String::new(),
                                scanned_pid: Some(p),
                            };
                        }
                        Err(state) => {
                            rt.tech = TechInfo {
                                state,
                                note: if state == TechScanState::Denied {
                                    "The process blocks module scans (anti-cheat or higher integrity level).".to_string()
                                } else {
                                    "Could not read the module list for this process.".to_string()
                                },
                                scanned_pid: Some(p),
                                ..Default::default()
                            };
                        }
                    }
                } else {
                    rt.tech = TechInfo {
                        state: TechScanState::Unavailable,
                        note: "No active game process".to_string(),
                        ..Default::default()
                    };
                }
                rt.last_tech_scan = Some(now);
                rt.tech_pid = pid;
            }
        } else {
            rt.tech = TechInfo {
                state: TechScanState::NotScanned,
                note: "Waiting for tracked game process".to_string(),
                ..Default::default()
            };
            rt.tech_pid = None;
        }

        // PresentMon worker lifecycle + FPS source state.
        let mut source = FpsSourceState::Idle;
        let mut source_detail = String::new();
        if key.is_empty() {
            stop_worker(rt);
            rt.worker_cooldown = None;
            rt.last_worker_error = None;
            if pm.is_none() {
                source = FpsSourceState::NotInstalled;
                source_detail =
                    "PresentMon helper is not installed. Install it free on the Overlay page."
                        .to_string();
            } else if is_self_target {
                source = FpsSourceState::NoFrames;
                source_detail = "Previewing overlay over OLauncher. Launch a game for live FPS."
                    .to_string();
            } else {
                source = FpsSourceState::NoFrames;
                source_detail = "Waiting for a game window.".to_string();
            }
        } else if rt.etw_access_denied {
            source = FpsSourceState::Error;
            source_detail = rt.last_worker_error.clone().unwrap_or_else(|| {
                "ETW access denied. Add your account to Performance Log Users or see Overlay > Telemetry."
                    .to_string()
            });
        } else if let Some(ref pm_path) = pm {
            let can_start = rt.worker.is_none() && rt.worker_cooldown.is_none_or(|t| now >= t);
            if can_start {
                rt.worker_id = rt.worker_id.wrapping_add(1);
                let id = rt.worker_id;
                rt.worker_notes.clear();
                rt.worker_had_error = false;
                rt.worker_header = false;
                rt.last_worker_error = None;
                rt.aggregator.clear();
                match start_worker(pm_path, pid, &exe, id, &key, &rt.tx) {
                    Ok(w) => {
                        rt.worker = Some(w);
                        source = FpsSourceState::Starting;
                        source_detail = format!(
                            "Starting {} for {}",
                            pm_path
                                .file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| "PresentMon".to_string()),
                            if exe.is_empty() { "game" } else { &exe }
                        );
                    }
                    Err(e) => {
                        source = FpsSourceState::Error;
                        source_detail = e.clone();
                        rt.last_worker_error = Some(e);
                        rt.worker_cooldown = Some(now + Duration::from_secs(15));
                    }
                }
            }

            // Drain worker messages for the current worker.
            let current_id = rt.worker.as_ref().map(|w| w.id).unwrap_or(0);
            loop {
                match rt.rx.try_recv() {
                    Ok(WorkerMsg::Frame { id, frame }) if id == current_id => {
                        let t_ms = rt.start.elapsed().as_secs_f64() * 1000.0;
                        rt.aggregator.push(t_ms, &frame);
                    }
                    Ok(WorkerMsg::Header { id }) if id == current_id => {
                        rt.worker_header = true;
                    }
                    Ok(WorkerMsg::Note { id, line, is_err }) if id == current_id => {
                        if is_err {
                            rt.worker_had_error = true;
                            rt.worker_notes.push(line);
                            if rt.worker_notes.len() > 4 {
                                rt.worker_notes.remove(0);
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }

            if let Some(w) = rt.worker.as_mut() {
                match w.child.try_wait() {
                    Ok(Some(exit)) => {
                        let code = exit.code().unwrap_or(-1);
                        // Wait for stderr thread and drain any final error messages so diagnostics
                        // are never lost to a race with child exit.
                        if let Some(t) = w.stderr_thread.take() {
                            let _ = t.join();
                        }
                        while let Ok(msg) = rt.rx.try_recv() {
                            if let WorkerMsg::Note { id, line, is_err } = msg
                                && id == current_id
                                && is_err
                            {
                                rt.worker_had_error = true;
                                rt.worker_notes.push(line);
                                if rt.worker_notes.len() > 4 {
                                    rt.worker_notes.remove(0);
                                }
                            }
                        }
                        let had_err = rt.worker_had_error || code != 0;
                        let last_note = rt.worker_notes.last().cloned().unwrap_or_default();
                        stop_worker(rt);
                        if had_err {
                            let low_note = last_note.to_ascii_lowercase();
                            if low_note.contains("access is denied")
                                || low_note.contains("performance log users")
                                || low_note.contains("administrator")
                            {
                                rt.etw_access_denied = true;
                            }
                            let detail = if !last_note.is_empty() {
                                format!("PresentMon: {}", last_note)
                            } else if code != 0 {
                                format!("PresentMon exited with code {code}.")
                            } else {
                                "PresentMon stopped with an error.".to_string()
                            };
                            source = FpsSourceState::Error;
                            source_detail = detail.clone();
                            rt.last_worker_error = Some(detail);
                            rt.worker_cooldown = Some(now + Duration::from_secs(15));
                        } else {
                            source = FpsSourceState::NoFrames;
                            source_detail = "Capture ended. Waiting for new frames.".to_string();
                            rt.worker_cooldown = Some(now + Duration::from_secs(3));
                        }
                    }
                    Ok(None) => {
                        if rt.worker_had_error && rt.aggregator.samples.is_empty() {
                            source = FpsSourceState::Error;
                            source_detail = rt
                                .worker_notes
                                .last()
                                .map(|n| format!("PresentMon: {n}"))
                                .unwrap_or_else(|| "PresentMon reported an error.".to_string());
                        } else if !rt.aggregator.samples.is_empty() {
                            source = FpsSourceState::Live;
                            source_detail = format!(
                                "{} for {}",
                                pm_path
                                    .file_name()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "PresentMon".to_string()),
                                if exe.is_empty() { "game" } else { &exe }
                            );
                        } else {
                            source = FpsSourceState::Starting;
                            source_detail = format!(
                                "Waiting for frames from {}",
                                if exe.is_empty() { "game" } else { &exe }
                            );
                        }
                    }
                    Err(e) => {
                        stop_worker(rt);
                        let detail = format!("PresentMon wait failed: {e}");
                        source = FpsSourceState::Error;
                        source_detail = detail.clone();
                        rt.last_worker_error = Some(detail);
                        rt.worker_cooldown = Some(now + Duration::from_secs(15));
                    }
                }
            } else {
                // No worker right now (cooldown after an error or normal capture end).
                if rt.worker_cooldown.is_some_and(|t| now < t) {
                    if let Some(err) = &rt.last_worker_error {
                        source = FpsSourceState::Error;
                        source_detail = err.clone();
                    } else {
                        source = FpsSourceState::NoFrames;
                        source_detail = "Restarting PresentMon capture...".to_string();
                    }
                } else {
                    source = FpsSourceState::Starting;
                    source_detail = "Starting PresentMon...".to_string();
                }
            }
        } else {
            // PresentMon missing; no sampling.
            stop_worker(rt);
            source = FpsSourceState::NotInstalled;
            source_detail =
                "PresentMon helper is not installed. Install it free on the Overlay page."
                    .to_string();
        }

        let now_ms = rt.start.elapsed().as_secs_f64() * 1000.0;
        let mut metrics = rt.aggregator.snapshot(now_ms);
        if source != FpsSourceState::Live {
            // Stale live values should not linger while the helper is not running.
            metrics.fps = 0.0;
        } else if metrics.fps <= 0.0 && metrics.sample_count > 0 {
            source = FpsSourceState::NoFrames;
            source_detail = format!(
                "No new frames in the last 3.5 s ({}). Focus the game.",
                if exe.is_empty() { "game window" } else { &exe }
            );
        }
        let live_tips = build_live_tips(&metrics, &rt.tech, &rt.hardware, source, &source_detail);

        let status = OverlayStatus {
            visible: true,
            hotkey_ok: rt.hotkey_registered,
            etw_access_denied: rt.etw_access_denied,
            source,
            source_detail,
            presentmon_path: pm_display,
            target_label: label,
            target_exe: exe,
            target_pid: pid,
            tracked_game,
            session_started_epoch: snap.target.as_ref().and_then(|t| t.session_started_epoch),
            pinned_note: snap.target.as_ref().and_then(|t| t.pinned_note.clone()),
            metrics,
            tech: rt.tech.clone(),
            live_tips: live_tips.clone(),
        };

        let accent = match snap.config.preset {
            OverlayPreset::Custom if !snap.config.custom.use_theme_accent => {
                snap.config.custom.accent
            }
            _ => snap.accent,
        };
        let palette = HudPalette {
            accent,
            accent2: snap.accent2,
            bg: snap.bg,
            text: snap.text,
            muted: snap.muted,
        };
        let pool = build_tip_pool_with_hotkey(&live_tips, &snap.tips, &snap.config.hotkey);
        let rotate = snap.config.tips_rotate_secs.clamp(3, 120) as u64;
        let slot = ((now - rt.tips_started).as_secs() / rotate) as usize;
        let content = compose_hud(
            &snap.config,
            accent,
            &palette,
            &rt.hardware,
            &status,
            &pool,
            slot,
        );

        let dpi = dpi_scale_for_hwnd(target_hwnd, mon_rect);
        let draw_sig = compute_hud_signature(&content, mon_rect, dpi);
        let sig_changed = draw_sig != rt.last_draw_sig;
        let elapsed_ok = rt
            .last_draw
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(100));
        let need_draw = rt.last_draw.is_none() || (sig_changed && elapsed_ok);
        if need_draw {
            rt.last_draw = Some(now);
            rt.last_draw_sig = draw_sig;
            if let Some((x, y, w, h)) =
                unsafe { paint_and_show(hwnd, &content, mon_rect, dpi, &mut rt.font_cache) }
            {
                rt.last_geometry = (x, y, w, h);
            }
            if !rt.visible {
                unsafe {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                rt.visible = true;
            }
        }
        // Decoupled topmost assertion every 2 s even while live frames draw at 10 Hz.
        if rt.visible && rt.last_topmost_assert.elapsed() >= Duration::from_secs(2) {
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                if rt.crosshair_visible && !ch_hwnd.is_null() {
                    SetWindowPos(
                        ch_hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            rt.last_topmost_assert = now;
        }
        // Opt-in click-through custom crosshair window (OFF by default).
        if !ch_hwnd.is_null() {
            let ch_cfg = &snap.config.crosshair;
            let show_ch = rt.visible && snap.config.enabled && ch_cfg.enabled;
            if show_ch {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (ch_cfg.style as u8).hash(&mut h);
                ch_cfg.size.to_bits().hash(&mut h);
                ch_cfg.thickness.to_bits().hash(&mut h);
                ch_cfg.gap.to_bits().hash(&mut h);
                ch_cfg.opacity.to_bits().hash(&mut h);
                ch_cfg.color.hash(&mut h);
                ch_cfg.outline.hash(&mut h);
                (mon_rect.left, mon_rect.top, mon_rect.right, mon_rect.bottom).hash(&mut h);
                (dpi * 100.0).round().to_bits().hash(&mut h);
                let sig = h.finish();
                if sig != rt.last_crosshair_sig || !rt.crosshair_visible {
                    rt.last_crosshair_sig = sig;
                    unsafe {
                        paint_crosshair(ch_hwnd, ch_cfg, mon_rect, dpi);
                        if !rt.crosshair_visible {
                            ShowWindow(ch_hwnd, SW_SHOWNOACTIVATE);
                            rt.crosshair_visible = true;
                        }
                    }
                }
            } else if rt.crosshair_visible {
                unsafe {
                    ShowWindow(ch_hwnd, SW_HIDE);
                }
                rt.crosshair_visible = false;
            }
        }
        write_status(shared, rt, status);
    }

    // ---------- GDI HUD drawing ----------

    unsafe fn make_font(px: f32, weight: i32, face: &str, quality: u8) -> HFONT {
        let face_w = wide(face);
        let height = -(px.round().max(6.0) as i32);
        unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                quality as u32,
                (DEFAULT_PITCH | FF_DONTCARE) as u32,
                face_w.as_ptr(),
            )
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_text(
        hdc: HDC,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        font: HFONT,
        color: u32,
        align: u32,
    ) {
        if w <= 1 || h <= 0 || text.is_empty() {
            return;
        }
        let wtext: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let old = SelectObject(hdc, font);
            SetTextColor(hdc, color);
            let mut rect = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            DrawTextW(
                hdc,
                wtext.as_ptr(),
                wtext.len() as i32,
                &mut rect,
                align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(hdc, old);
        }
    }

    unsafe fn text_width(hdc: HDC, font: HFONT, text: &str) -> i32 {
        let wtext: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        unsafe {
            let old = SelectObject(hdc, font);
            GetTextExtentPoint32W(hdc, wtext.as_ptr(), wtext.len() as i32, &mut size);
            SelectObject(hdc, old);
        }
        size.cx
    }

    unsafe fn wrap_text(hdc: HDC, font: HFONT, text: &str, max_w: i32) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        unsafe {
            let old = SelectObject(hdc, font);
            for word in text.split_whitespace() {
                let candidate = if cur.is_empty() {
                    word.to_string()
                } else {
                    format!("{cur} {word}")
                };
                let wtext: Vec<u16> = candidate.encode_utf16().collect();
                let mut size = SIZE { cx: 0, cy: 0 };
                GetTextExtentPoint32W(hdc, wtext.as_ptr(), wtext.len() as i32, &mut size);
                if size.cx > max_w && !cur.is_empty() {
                    lines.push(std::mem::take(&mut cur));
                    cur = word.to_string();
                } else {
                    cur = candidate;
                }
            }
            SelectObject(hdc, old);
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }

    fn compute_hud_signature(c: &HudContent, mon: RECT, dpi: f32) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        c.header.hash(&mut h);
        c.game.hash(&mut h);
        c.fps_value.hash(&mut h);
        (c.fps_tone as u8).hash(&mut h);
        (c.status_state as u8).hash(&mut h);
        c.hero_badge
            .as_ref()
            .map(|(s, t)| (s.as_str(), *t as u8))
            .hash(&mut h);
        c.tip_progress.hash(&mut h);
        c.footer.hash(&mut h);
        c.palette.accent.hash(&mut h);
        c.palette.accent2.hash(&mut h);
        c.palette.bg.hash(&mut h);
        c.palette.text.hash(&mut h);
        c.palette.muted.hash(&mut h);
        (c.opacity * 255.0).round().to_bits().hash(&mut h);
        (c.anchor as u8).hash(&mut h);
        c.offset_x.hash(&mut h);
        c.offset_y.hash(&mut h);
        c.user_scale.to_bits().hash(&mut h);
        c.flags.width_logical.to_bits().hash(&mut h);
        c.flags.font_scale.to_bits().hash(&mut h);
        c.flags.fps.hash(&mut h);
        c.flags.horizontal_strip.hash(&mut h);
        for (lbl, val, tone) in &c.strip_items {
            lbl.hash(&mut h);
            val.hash(&mut h);
            (*tone as u8).hash(&mut h);
        }
        (mon.left, mon.top, mon.right, mon.bottom).hash(&mut h);
        (dpi * 100.0).round().to_bits().hash(&mut h);
        for b in &c.blocks {
            match b {
                HudBlock::Rows(rows) => {
                    0u8.hash(&mut h);
                    for r in rows {
                        r.label.hash(&mut h);
                        r.value.hash(&mut h);
                        (r.tone as u8).hash(&mut h);
                    }
                }
                HudBlock::Graph {
                    samples,
                    target_ms,
                    caption,
                } => {
                    1u8.hash(&mut h);
                    caption.hash(&mut h);
                    target_ms.map(|t| (t * 10.0).round() as i32).hash(&mut h);
                    samples.len().hash(&mut h);
                    for s in samples {
                        (s * 10.0).round().to_bits().hash(&mut h);
                    }
                }
                HudBlock::Tips(tips) => {
                    2u8.hash(&mut h);
                    tips.hash(&mut h);
                }
                HudBlock::Separator => 3u8.hash(&mut h),
            }
        }
        h.finish()
    }

    fn dpi_scale_for_hwnd(target_hwnd: HWND, mon_rect: RECT) -> f32 {
        type GetDpiForMonitorFn =
            unsafe extern "system" fn(HMONITOR, u32, *mut u32, *mut u32) -> i32;
        type GetDpiForWindowFn = unsafe extern "system" fn(HWND) -> u32;
        unsafe {
            // 1. Prefer GetDpiForMonitor (shcore.dll) for exact per-monitor DPI scaling.
            let shcore_name = wide("shcore.dll");
            let shcore = LoadLibraryW(shcore_name.as_ptr());
            if !shcore.is_null()
                && let Some(p) = GetProcAddress(shcore, c"GetDpiForMonitor".as_ptr().cast())
            {
                let f: GetDpiForMonitorFn = std::mem::transmute(p);
                let mon = MonitorFromPoint(
                    POINT {
                        x: (mon_rect.left + mon_rect.right) / 2,
                        y: (mon_rect.top + mon_rect.bottom) / 2,
                    },
                    windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
                );
                if !mon.is_null() {
                    let mut dpi_x: u32 = 0;
                    let mut dpi_y: u32 = 0;
                    if f(mon, 0, &mut dpi_x, &mut dpi_y) == 0 && dpi_x > 0 {
                        return (dpi_x as f32 / 96.0).clamp(0.75, 3.0);
                    }
                }
            }
            // 2. Fallback to GetDpiForWindow (user32.dll).
            let hwnd = if !target_hwnd.is_null() {
                target_hwnd
            } else {
                GetForegroundWindow()
            };
            if !hwnd.is_null() {
                let user32 = wide("user32.dll");
                let hmod = GetModuleHandleW(user32.as_ptr());
                if !hmod.is_null() {
                    let proc = GetProcAddress(hmod, c"GetDpiForWindow".as_ptr().cast());
                    if let Some(p) = proc {
                        let f: GetDpiForWindowFn = std::mem::transmute(p);
                        let dpi = f(hwnd);
                        if dpi > 0 {
                            return (dpi as f32 / 96.0).clamp(0.75, 3.0);
                        }
                    }
                }
            }
            // 3. Fallback to system DC LOGPIXELSX.
            let dc = GetDC(std::ptr::null_mut());
            if dc.is_null() {
                return 1.0;
            }
            let dpi = GetDeviceCaps(dc, LOGPIXELSX as i32);
            ReleaseDC(std::ptr::null_mut(), dc);
            if dpi > 0 {
                (dpi as f32 / 96.0).clamp(0.75, 3.0)
            } else {
                1.0
            }
        }
    }

    unsafe fn paint_crosshair(
        hwnd: HWND,
        cfg: &crate::models::OverlayCrosshairConfig,
        mon: RECT,
        dpi: f32,
    ) {
        let half_px = ((cfg.size + cfg.gap + cfg.thickness + 6.0) * dpi).ceil() as i32;
        let dim = (half_px * 2 + 1).clamp(17, 161);
        let cx = dim as f32 * 0.5;
        let cy = dim as f32 * 0.5;
        let size = cfg.size * dpi;
        let thick = (cfg.thickness * dpi).max(1.0);
        let gap = cfg.gap * dpi;
        let op = cfg.opacity.clamp(0.1, 1.0);

        let mut pixels = vec![0u32; (dim as usize) * (dim as usize)];
        let stride = dim as usize;
        let put = |buf: &mut [u32], x: i32, y: i32, col: [u8; 3], alpha: f32| {
            if x >= 0 && y >= 0 && x < dim && y < dim {
                let a = (alpha * op).clamp(0.0, 1.0);
                let idx = y as usize * stride + x as usize;
                let dst = buf[idx];
                let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
                let dr = ((dst >> 16) & 0xFF) as f32;
                let dg = ((dst >> 8) & 0xFF) as f32;
                let db = (dst & 0xFF) as f32;
                let out_a = (a + da * (1.0 - a)).clamp(0.0, 1.0);
                let nr = (col[0] as f32 * a + dr * (1.0 - a)).round().clamp(0.0, 255.0) as u32;
                let ng = (col[1] as f32 * a + dg * (1.0 - a)).round().clamp(0.0, 255.0) as u32;
                let nb = (col[2] as f32 * a + db * (1.0 - a)).round().clamp(0.0, 255.0) as u32;
                let na = (out_a * 255.0).round().clamp(0.0, 255.0) as u32;
                buf[idx] = nb | (ng << 8) | (nr << 16) | (na << 24);
            }
        };

        let draw_bar = |buf: &mut [u32], x0: f32, y0: f32, x1: f32, y1: f32, col: [u8; 3], pad: f32| {
            let ix0 = (x0 - pad).floor() as i32;
            let iy0 = (y0 - pad).floor() as i32;
            let ix1 = (x1 + pad).ceil() as i32;
            let iy1 = (y1 + pad).ceil() as i32;
            for py in iy0..=iy1 {
                for px in ix0..=ix1 {
                    put(buf, px, py, col, 1.0);
                }
            }
        };

        let draw_dot = |buf: &mut [u32], r: f32, col: [u8; 3]| {
            let bound = r.ceil() as i32 + 1;
            let ci = cx.floor() as i32;
            let cj = cy.floor() as i32;
            for py in (cj - bound)..=(cj + bound) {
                for px in (ci - bound)..=(ci + bound) {
                    let dx = px as f32 + 0.5 - cx;
                    let dy = py as f32 + 0.5 - cy;
                    let cov = (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        put(buf, px, py, col, cov);
                    }
                }
            }
        };

        let ht = thick * 0.5;
        let pass = |buf: &mut [u32], col: [u8; 3], pad: f32| {
            use crate::models::CrosshairStyle;
            match cfg.style {
                CrosshairStyle::Dot => draw_dot(buf, (thick * 0.85).max(1.5) + pad, col),
                CrosshairStyle::CircleDot => {
                    let rad = size.max(4.0);
                    let bound = (rad + thick + pad).ceil() as i32 + 2;
                    let ci = cx.floor() as i32;
                    let cj = cy.floor() as i32;
                    for py in (cj - bound)..=(cj + bound) {
                        for px in (ci - bound)..=(ci + bound) {
                            let dx = px as f32 + 0.5 - cx;
                            let dy = py as f32 + 0.5 - cy;
                            let d = ((dx * dx + dy * dy).sqrt() - rad).abs();
                            let cov = (ht + pad + 0.5 - d).clamp(0.0, 1.0);
                            if cov > 0.0 {
                                put(buf, px, py, col, cov);
                            }
                        }
                    }
                    draw_dot(buf, (thick * 0.6).max(1.2) + pad, col);
                }
                CrosshairStyle::Cross | CrosshairStyle::TCross => {
                    draw_bar(buf, cx - gap - size, cy - ht, cx - gap, cy + ht, col, pad);
                    draw_bar(buf, cx + gap, cy - ht, cx + gap + size, cy + ht, col, pad);
                    draw_bar(buf, cx - ht, cy + gap, cx + ht, cy + gap + size, col, pad);
                    if cfg.style == CrosshairStyle::Cross {
                        draw_bar(buf, cx - ht, cy - gap - size, cx + ht, cy - gap, col, pad);
                    }
                }
            }
        };
        if cfg.outline {
            pass(&mut pixels, [0, 0, 0], 1.0);
        }
        pass(&mut pixels, cfg.color, 0.0);

        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: dim,
                    biHeight: -dim,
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
            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                std::ptr::null_mut(),
                0,
            );
            if !bmp.is_null() && !bits_ptr.is_null() {
                let old_bmp = SelectObject(mem_dc, bmp);
                std::ptr::copy_nonoverlapping(
                    pixels.as_ptr(),
                    bits_ptr as *mut u32,
                    pixels.len(),
                );
                let mon_cx = (mon.left + mon.right) / 2;
                let mon_cy = (mon.top + mon.bottom) / 2;
                let pt_dst = POINT {
                    x: mon_cx - dim / 2,
                    y: mon_cy - dim / 2,
                };
                let pt_src = POINT { x: 0, y: 0 };
                let sz = SIZE { cx: dim, cy: dim };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(
                    hwnd, screen_dc, &pt_dst, &sz, mem_dc, &pt_src, 0, &blend, ULW_ALPHA,
                );
                SelectObject(mem_dc, old_bmp);
                DeleteObject(bmp);
            } else if !bmp.is_null() {
                DeleteObject(bmp);
            }
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
        }
    }

    fn active_monitor_info(
        target_hwnd: HWND,
        fallback_mon: Option<RECT>,
    ) -> (RECT, Option<(u32, u32, u32)>) {
        unsafe {
            let hwnd = if !target_hwnd.is_null() {
                target_hwnd
            } else {
                GetForegroundWindow()
            };
            let mon: HMONITOR = if !hwnd.is_null() {
                MonitorFromWindow(
                    hwnd,
                    windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
                )
            } else if let Some(prev) = fallback_mon {
                MonitorFromPoint(
                    POINT {
                        x: (prev.left + prev.right) / 2,
                        y: (prev.top + prev.bottom) / 2,
                    },
                    windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
                )
            } else {
                MonitorFromPoint(
                    POINT { x: 0, y: 0 },
                    windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY,
                )
            };
            if !mon.is_null() {
                let mut info: MONITORINFOEXW = std::mem::zeroed();
                info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
                if GetMonitorInfoW(mon, &mut info as *mut _ as *mut _) != 0 {
                    let mut dm: DEVMODEW = std::mem::zeroed();
                    dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
                    let mode = if EnumDisplaySettingsW(
                        info.szDevice.as_ptr(),
                        ENUM_CURRENT_SETTINGS,
                        &mut dm,
                    ) != 0
                    {
                        Some((dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency))
                    } else {
                        None
                    };
                    return (info.monitorInfo.rcMonitor, mode);
                }
            }
            (
                fallback_mon.unwrap_or(RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                }),
                None,
            )
        }
    }

    #[inline]
    fn pack_rgb(rgb: [u8; 3]) -> u32 {
        (rgb[2] as u32) | ((rgb[1] as u32) << 8) | ((rgb[0] as u32) << 16) | 0xFF00_0000
    }

    #[inline]
    fn blend_pixel(dst: &mut u32, src: [u8; 3], cov: f32) {
        let a = cov.clamp(0.0, 1.0);
        if a <= 0.001 {
            return;
        }
        let db = (*dst & 0xFF) as f32;
        let dg = ((*dst >> 8) & 0xFF) as f32;
        let dr = ((*dst >> 16) & 0xFF) as f32;
        let nb = (db * (1.0 - a) + src[2] as f32 * a)
            .round()
            .clamp(0.0, 255.0) as u32;
        let ng = (dg * (1.0 - a) + src[1] as f32 * a)
            .round()
            .clamp(0.0, 255.0) as u32;
        let nr = (dr * (1.0 - a) + src[0] as f32 * a)
            .round()
            .clamp(0.0, 255.0) as u32;
        *dst = nb | (ng << 8) | (nr << 16) | 0xFF00_0000;
    }

    #[inline]
    fn rounded_rect_sdf(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
        let rad = r.min(hw).min(hh).max(0.0);
        let qx = (px - cx).abs() - (hw - rad);
        let qy = (py - cy).abs() - (hh - rad);
        let ox = qx.max(0.0);
        let oy = qy.max(0.0);
        (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rad
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rounded_rect_rgb(
        pixels: &mut [u32],
        stride: usize,
        h_buf: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        r: f32,
        fill: [u8; 3],
        fill_alpha: f32,
        border: Option<([u8; 3], f32)>,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let cx = x as f32 + w as f32 * 0.5;
        let cy = y as f32 + h as f32 * 0.5;
        let hw = w as f32 * 0.5;
        let hh = h as f32 * 0.5;
        let x0 = (x - 1).max(0) as usize;
        let y0 = (y - 1).max(0) as usize;
        let x1 = (x + w + 1).min(stride as i32) as usize;
        let y1 = (y + h + 1).min(h_buf as i32) as usize;
        for py in y0..y1 {
            let row = py * stride;
            let fy = py as f32 + 0.5;
            for px in x0..x1 {
                let d = rounded_rect_sdf(px as f32 + 0.5, fy, cx, cy, hw, hh, r);
                if d > 1.0 {
                    continue;
                }
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 && fill_alpha > 0.0 {
                    blend_pixel(&mut pixels[row + px], fill, cov * fill_alpha);
                }
                if let Some((bcol, balpha)) = border {
                    // Subtle 1px stroke centered near the edge (d around -0.5).
                    let ring = (1.0 - (d + 0.5).abs() * 1.15).clamp(0.0, 1.0);
                    if ring > 0.0 {
                        blend_pixel(&mut pixels[row + px], bcol, ring * balpha);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_glow_dot(
        pixels: &mut [u32],
        stride: usize,
        h_buf: usize,
        cx: f32,
        cy: f32,
        r: f32,
        color: [u8; 3],
        glow: bool,
    ) {
        let halo = if glow { r * 2.5 } else { r + 1.0 };
        let x0 = (cx - halo - 1.0).floor().max(0.0) as usize;
        let y0 = (cy - halo - 1.0).floor().max(0.0) as usize;
        let x1 = (cx + halo + 1.0).ceil().min(stride as f32) as usize;
        let y1 = (cy + halo + 1.0).ceil().min(h_buf as f32) as usize;
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            let row = py * stride;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let dist = (dx * dx + dy * dy).sqrt();
                if glow && dist > r * 0.6 && dist < halo {
                    let g = (1.0 - (dist - r * 0.6) / (halo - r * 0.6)).clamp(0.0, 1.0);
                    blend_pixel(&mut pixels[row + px], color, g * g * 0.34);
                }
                let core = (r + 0.5 - dist).clamp(0.0, 1.0);
                if core > 0.0 {
                    blend_pixel(&mut pixels[row + px], color, core);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rect_rgb(
        pixels: &mut [u32],
        stride: usize,
        h_buf: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: [u8; 3],
        alpha: f32,
    ) {
        if w <= 0 || h <= 0 || alpha <= 0.0 {
            return;
        }
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = (x + w).min(stride as i32) as usize;
        let y1 = (y + h).min(h_buf as i32) as usize;
        for py in y0..y1 {
            let row = py * stride;
            for px in x0..x1 {
                blend_pixel(&mut pixels[row + px], color, alpha);
            }
        }
    }

    /// Draw the HUD into a 32-bit top-down premultiplied BGRA DIB with SDF anti-aliased
    /// rounded corners and soft drop shadow, then push atomically via `UpdateLayeredWindow`.
    unsafe fn paint_and_show(
        hwnd: HWND,
        c: &HudContent,
        mon: RECT,
        dpi: f32,
        font_cache: &mut Option<FontSet>,
    ) -> Option<(i32, i32, i32, i32)> {
        let scale = (c.user_scale * c.flags.font_scale * dpi).clamp(0.6, 4.0);
        let scale_q = (scale * 100.0).round() as u32;
        let translucent = c.opacity < 0.98;
        if font_cache
            .as_ref()
            .is_none_or(|fc| fc.scale_q != scale_q || fc.translucent != translucent)
        {
            *font_cache = Some(unsafe { FontSet::new(scale, translucent) });
        }
        let fonts = font_cache.as_ref()?;
        let font_header = fonts.header;
        let font_game = fonts.game;
        let font_fps = fonts.fps;
        let font_unit = fonts.unit;
        let font_badge = fonts.badge;
        let font_label = fonts.label;
        let font_value = fonts.value;
        let font_small = fonts.small;
        let font_tip = fonts.tip;
        let font_graph_lbl = fonts.graph_lbl;

        if c.flags.horizontal_strip && !c.strip_items.is_empty() {
            return unsafe { paint_strip_and_show(hwnd, c, mon, dpi, scale, fonts) };
        }

        let pad = (14.0 * scale).round() as i32;
        let gap = ((7.0 * scale).round() as i32).max(3);
        let radius = (11.0 * scale).round();
        let inner_w = (c.flags.width_logical * scale).round().max(170.0) as i32;
        let card_w = inner_w + pad * 2;
        let shadow_pad = (10.0 * scale).round().clamp(6.0, 20.0) as i32;
        let shadow_off_y = (2.0 * scale).round();

        let f_header = 9.0 * scale;
        let f_game = 14.0 * scale;
        let f_fps = 37.0 * scale;
        let f_unit = 10.0 * scale;
        let f_badge = 9.0 * scale;
        let f_row = 10.8 * scale;
        let f_small = 8.8 * scale;
        let f_tip = 10.3 * scale;
        let f_graph_lbl = 8.2 * scale;
        let cell = |px: f32| -> i32 { (px * 1.38).ceil() as i32 };

        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return None;
            }
            let measure_dc = CreateCompatibleDC(screen_dc);
            if measure_dc.is_null() {
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return None;
            }

            // Pre-wrap tips using the measure DC.
            let tip_indent = (9.0 * scale).round() as i32;
            let mut wrapped_tips: HashMap<usize, Vec<String>> = HashMap::new();
            for (bi, block) in c.blocks.iter().enumerate() {
                if let HudBlock::Tips(tips) = block {
                    let mut lines = Vec::new();
                    for (ti, tip) in tips.iter().enumerate() {
                        if ti > 0 {
                            lines.push(String::new());
                        }
                        lines.extend(wrap_text(
                            measure_dc,
                            font_tip,
                            tip,
                            (inner_w - tip_indent - 2).max(60),
                        ));
                    }
                    wrapped_tips.insert(bi, lines);
                }
            }

            // Measure card height.
            let row_h = cell(f_row) + (2.0 * scale).ceil() as i32;
            let mut ch = pad;
            ch += cell(f_header) + 2;
            ch += cell(f_game) + gap;
            if c.flags.fps {
                ch += cell(f_fps) + gap;
            }
            let graph_h = (38.0 * scale).round() as i32;
            let tip_line_h = cell(f_tip) + 1;
            for (bi, block) in c.blocks.iter().enumerate() {
                match block {
                    HudBlock::Rows(rows) => {
                        ch += rows.len() as i32 * row_h + gap / 2;
                    }
                    HudBlock::Graph { .. } => {
                        ch += cell(f_graph_lbl) + 3 + graph_h + gap;
                    }
                    HudBlock::Separator => {
                        ch += gap + 2;
                    }
                    HudBlock::Tips(_) => {
                        let mut th = 0i32;
                        if let Some(lines) = wrapped_tips.get(&bi) {
                            for l in lines {
                                th += if l.is_empty() {
                                    tip_line_h / 2
                                } else {
                                    tip_line_h
                                };
                            }
                        }
                        ch += cell(f_graph_lbl) + 3 + th + gap;
                    }
                }
            }
            if !c.footer.is_empty() {
                ch += cell(f_small) + 1;
            }
            ch += pad;
            let card_h = ch.max(40);

            let win_w = card_w + shadow_pad * 2;
            let win_h = card_h + shadow_pad * 2;
            let ox_card = shadow_pad;
            let oy_card = shadow_pad;

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: win_w,
                    biHeight: -win_h, // top-down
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
            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                DeleteDC(measure_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return None;
            }
            let bmp = CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                std::ptr::null_mut(),
                0,
            );
            if bmp.is_null() || bits_ptr.is_null() {
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                DeleteDC(mem_dc);
                DeleteDC(measure_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return None;
            }
            let old_bmp: HGDIOBJ = SelectObject(mem_dc, bmp);
            let pixels = std::slice::from_raw_parts_mut(
                bits_ptr as *mut u32,
                (win_w as usize) * (win_h as usize),
            );
            pixels.fill(0);

            // Step 1: Fill card rectangle with subtle obsidian vertical gradient (opaque before text).
            let bg_top = mix(c.palette.bg, [255, 255, 255], 0.045);
            let bg_bot = mix(c.palette.bg, [0, 0, 0], 0.14);
            let stride = win_w as usize;
            let buf_h = win_h as usize;
            for py in 0..card_h {
                let t = py as f32 / (card_h.max(1) as f32);
                let row_col = pack_rgb(mix(bg_top, bg_bot, t));
                let start = (oy_card + py) as usize * stride + ox_card as usize;
                for px in 0..card_w as usize {
                    pixels[start + px] = row_col;
                }
            }

            // Very subtle accent wash along the very top edge of the card.
            let wash_h = (card_h as f32 * 0.22).round().max(16.0) as i32;
            for py in 0..wash_h.min(card_h) {
                let fade = (1.0 - py as f32 / wash_h as f32).powi(2) * 0.09;
                let row = (oy_card + py) as usize * stride;
                for px in 0..card_w {
                    blend_pixel(
                        &mut pixels[row + (ox_card + px) as usize],
                        c.palette.accent,
                        fade,
                    );
                }
            }

            // Step 2: Paint non-text vector primitives directly with AA.
            let status_rgb = match c.status_state {
                FpsSourceState::Live => [106, 240, 178],
                FpsSourceState::Starting
                | FpsSourceState::NoFrames
                | FpsSourceState::NotInstalled => [246, 198, 86],
                FpsSourceState::Error => [246, 108, 108],
                FpsSourceState::Idle => c.palette.muted,
            };
            let dot_r = (3.2 * scale).max(2.5);
            let dot_cx = ox_card as f32 + pad as f32 + dot_r;
            let dot_cy = oy_card as f32 + pad as f32 + cell(f_header) as f32 * 0.5;
            draw_glow_dot(
                pixels,
                stride,
                buf_h,
                dot_cx,
                dot_cy,
                dot_r,
                status_rgb,
                c.status_state == FpsSourceState::Live,
            );

            // Pre-compute layout of hero badge, separators, graphs, and tip bars.
            let mut cur = oy_card + pad;
            cur += cell(f_header) + 2;
            cur += cell(f_game) + gap;
            let hero_y = cur;
            let hero_h = cell(f_fps);
            let badge_layout: Option<(i32, i32, i32, i32, [u8; 3], String)> = if c.flags.fps
                && let Some((ref label, tone)) = c.hero_badge
            {
                let bcol = tone_color(tone, &c.palette);
                let tw = text_width(measure_dc, font_badge, label);
                let bh = (cell(f_badge) + (6.0 * scale).round() as i32).max(16);
                let bw = tw + (14.0 * scale).round() as i32;
                let bx = ox_card + pad + inner_w - bw;
                let by = hero_y + (hero_h - bh) / 2;
                fill_rounded_rect_rgb(
                    pixels,
                    stride,
                    buf_h,
                    bx,
                    by,
                    bw,
                    bh,
                    bh as f32 * 0.5,
                    bcol,
                    0.16,
                    Some((bcol, 0.55)),
                );
                Some((bx, by, bw, bh, bcol, label.clone()))
            } else {
                None
            };
            if c.flags.fps {
                cur += hero_h + gap;
            }

            // Pre-draw vector shapes for blocks (separators, graphs, tip accent bars) BEFORE text.
            let mut block_ys: Vec<i32> = Vec::with_capacity(c.blocks.len());
            for (bi, block) in c.blocks.iter().enumerate() {
                block_ys.push(cur);
                match block {
                    HudBlock::Rows(rows) => {
                        cur += rows.len() as i32 * row_h + gap / 2;
                    }
                    HudBlock::Separator => {
                        let line_y = cur + gap / 2;
                        fill_rect_rgb(
                            pixels,
                            stride,
                            buf_h,
                            ox_card + pad,
                            line_y,
                            inner_w,
                            1,
                            c.palette.muted,
                            0.24,
                        );
                        cur += gap + 2;
                    }
                    HudBlock::Graph {
                        samples, target_ms, ..
                    } => {
                        let gy = cur + cell(f_graph_lbl) + 3;
                        draw_graph_rgb(
                            pixels,
                            stride,
                            buf_h,
                            ox_card + pad,
                            gy,
                            inner_w,
                            graph_h,
                            samples,
                            *target_ms,
                            scale,
                            c,
                        );
                        cur = gy + graph_h + gap;
                    }
                    HudBlock::Tips(_) => {
                        let mut ty = cur + cell(f_graph_lbl) + 3;
                        let bar_w = (2.2 * scale).round().max(2.0) as i32;
                        if let Some(lines) = wrapped_tips.get(&bi) {
                            let mut seg_start: Option<i32> = None;
                            let mut seg_end = ty;
                            for line in lines {
                                if line.is_empty() {
                                    if let Some(s) = seg_start.take() {
                                        fill_rounded_rect_rgb(
                                            pixels,
                                            stride,
                                            buf_h,
                                            ox_card + pad,
                                            s + (2.0 * scale).round() as i32,
                                            bar_w,
                                            (seg_end - s - (4.0 * scale).round() as i32).max(2),
                                            bar_w as f32 * 0.5,
                                            c.palette.accent,
                                            0.8,
                                            None,
                                        );
                                    }
                                    ty += tip_line_h / 2;
                                } else {
                                    if seg_start.is_none() {
                                        seg_start = Some(ty);
                                    }
                                    ty += tip_line_h;
                                    seg_end = ty;
                                }
                            }
                            if let Some(s) = seg_start {
                                fill_rounded_rect_rgb(
                                    pixels,
                                    stride,
                                    buf_h,
                                    ox_card + pad,
                                    s + (2.0 * scale).round() as i32,
                                    bar_w,
                                    (seg_end - s - (4.0 * scale).round() as i32).max(2),
                                    bar_w as f32 * 0.5,
                                    c.palette.accent,
                                    0.8,
                                    None,
                                );
                            }
                        }
                        cur = ty + gap;
                    }
                }
            }

            // Step 3: Draw crisp GDI text over the opaque interior gradient.
            SetBkMode(mem_dc, TRANSPARENT as i32);
            let text_c = colorref(c.palette.text);
            let muted_c = colorref(c.palette.muted);
            let accent_c = colorref(c.palette.accent);

            let left = ox_card + pad;
            let header_indent = (dot_r * 2.0 + 6.0 * scale).round() as i32;
            draw_text(
                mem_dc,
                &c.header,
                left + header_indent,
                oy_card + pad,
                (inner_w - header_indent).max(10),
                cell(f_header),
                font_header,
                accent_c,
                DT_LEFT,
            );
            draw_text(
                mem_dc,
                &c.game,
                left,
                oy_card + pad + cell(f_header) + 2,
                inner_w,
                cell(f_game),
                font_game,
                text_c,
                DT_LEFT,
            );

            if c.flags.fps {
                let num_col = colorref(tone_color(c.fps_tone, &c.palette));
                let num_w = text_width(measure_dc, font_fps, &c.fps_value);
                let badge_reserve = badge_layout
                    .as_ref()
                    .map(|(_, _, bw, _, _, _)| *bw + (8.0 * scale).round() as i32)
                    .unwrap_or(0);
                let hero_avail = (inner_w - badge_reserve).max(40);
                draw_text(
                    mem_dc,
                    &c.fps_value,
                    left,
                    hero_y,
                    (num_w + (6.0 * scale) as i32).min(hero_avail),
                    hero_h,
                    font_fps,
                    num_col,
                    DT_LEFT,
                );
                let unit_x = left + num_w + (7.0 * scale).round() as i32;
                let unit_h = cell(f_unit);
                let unit_max_w = (left + hero_avail) - unit_x;
                if unit_max_w > 10 {
                    draw_text(
                        mem_dc,
                        &c.fps_unit,
                        unit_x,
                        hero_y + hero_h - unit_h - (5.0 * scale).round() as i32,
                        unit_max_w,
                        unit_h,
                        font_unit,
                        muted_c,
                        DT_LEFT,
                    );
                }
                if let Some((bx, by, bw, bh, bcol, ref blabel)) = badge_layout {
                    draw_text(
                        mem_dc,
                        blabel,
                        bx,
                        by,
                        bw,
                        bh,
                        font_badge,
                        colorref(bcol),
                        windows_sys::Win32::Graphics::Gdi::DT_CENTER,
                    );
                }
            }

            let gutter = (10.0 * scale).round() as i32;
            for (bi, block) in c.blocks.iter().enumerate() {
                let mut by = block_ys[bi];
                match block {
                    HudBlock::Rows(rows) => {
                        for row in rows {
                            let lw = text_width(measure_dc, font_label, &row.label)
                                .min((inner_w as f32 * 0.46).round() as i32)
                                .max(24);
                            let val_x = left + lw + gutter;
                            let val_w = (left + inner_w - val_x).max(20);
                            draw_text(
                                mem_dc,
                                &row.label,
                                left,
                                by,
                                lw + 2,
                                row_h - 2,
                                font_label,
                                muted_c,
                                DT_LEFT,
                            );
                            draw_text(
                                mem_dc,
                                &row.value,
                                val_x,
                                by,
                                val_w,
                                row_h - 2,
                                font_value,
                                colorref(tone_color(row.tone, &c.palette)),
                                DT_RIGHT,
                            );
                            by += row_h;
                        }
                    }
                    HudBlock::Separator => {}
                    HudBlock::Graph {
                        samples,
                        target_ms,
                        caption,
                    } => {
                        let peak_lbl = if !samples.is_empty() {
                            let target = target_ms.unwrap_or(16.7);
                            let max_ms = samples
                                .iter()
                                .cloned()
                                .fold(0.0f32, f32::max)
                                .max(target * 1.35)
                                .max(20.0);
                            let peak = samples.iter().cloned().fold(0.0f32, f32::max);
                            if inner_w < (290.0 * scale).round() as i32 {
                                format!("{peak:.1}/{max_ms:.0}ms")
                            } else {
                                format!("peak {peak:.1} / {max_ms:.0} ms")
                            }
                        } else {
                            String::new()
                        };
                        let peak_w = if peak_lbl.is_empty() {
                            0
                        } else {
                            text_width(measure_dc, font_graph_lbl, &peak_lbl)
                                .min((inner_w as f32 * 0.45).round() as i32)
                        };
                        let cap_w = if peak_w > 0 {
                            (inner_w - peak_w - gutter).max(20)
                        } else {
                            inner_w
                        };
                        draw_text(
                            mem_dc,
                            caption,
                            left,
                            by,
                            cap_w,
                            cell(f_graph_lbl),
                            font_graph_lbl,
                            muted_c,
                            DT_LEFT,
                        );
                        if peak_w > 0 {
                            draw_text(
                                mem_dc,
                                &peak_lbl,
                                left + inner_w - peak_w - 2,
                                by,
                                peak_w + 2,
                                cell(f_graph_lbl),
                                font_graph_lbl,
                                muted_c,
                                DT_RIGHT,
                            );
                        }
                    }
                    HudBlock::Tips(_) => {
                        draw_text(
                            mem_dc,
                            "TIPS",
                            left,
                            by,
                            inner_w / 2,
                            cell(f_graph_lbl),
                            font_graph_lbl,
                            accent_c,
                            DT_LEFT,
                        );
                        if let Some((idx, total)) = c.tip_progress {
                            let prog = format!("{idx}/{total}");
                            draw_text(
                                mem_dc,
                                &prog,
                                left + inner_w / 2,
                                by,
                                inner_w / 2,
                                cell(f_graph_lbl),
                                font_graph_lbl,
                                muted_c,
                                DT_RIGHT,
                            );
                        }
                        by += cell(f_graph_lbl) + 3;
                        if let Some(lines) = wrapped_tips.get(&bi) {
                            for line in lines {
                                if line.is_empty() {
                                    by += tip_line_h / 2;
                                    continue;
                                }
                                draw_text(
                                    mem_dc,
                                    line,
                                    left + tip_indent,
                                    by,
                                    inner_w - tip_indent,
                                    tip_line_h,
                                    font_tip,
                                    text_c,
                                    DT_LEFT,
                                );
                                by += tip_line_h;
                            }
                        }
                    }
                }
            }

            if !c.footer.is_empty() {
                draw_text(
                    mem_dc,
                    &c.footer,
                    left,
                    oy_card + card_h - pad - cell(f_small),
                    inner_w,
                    cell(f_small),
                    font_small,
                    muted_c,
                    DT_LEFT,
                );
            }

            // Flush GDI text commands before touching the DIB pixel buffer directly in Step 4.
            GdiFlush();

            // Step 4: Apply SDF rounded-corner clip, AA border, subtle inner top highlight,
            // soft drop shadow, and premultiplied BGRA alpha in a single pass.
            let card_cx = ox_card as f32 + card_w as f32 * 0.5;
            let card_cy = oy_card as f32 + card_h as f32 * 0.5;
            let hw = card_w as f32 * 0.5;
            let hh = card_h as f32 * 0.5;
            let user_op = c.opacity.clamp(0.4, 1.0);
            let border_col = mix(c.palette.accent, c.palette.bg, 0.42);
            let sheen_col = mix(c.palette.accent, [255, 255, 255], 0.38);
            let shadow_r = (shadow_pad as f32).max(4.0);

            for py in 0..win_h {
                let fy = py as f32 + 0.5;
                let row = py as usize * stride;
                let is_top = fy < card_cy - hh + 3.0;
                for px in 0..win_w {
                    let fx = px as f32 + 0.5;
                    let d = rounded_rect_sdf(fx, fy, card_cx, card_cy, hw, hh, radius);
                    let card_cov = (0.5 - d).clamp(0.0, 1.0);
                    let p = &mut pixels[row + px as usize];

                    if card_cov <= 0.001 {
                        // Outside card: soft drop shadow only (RGB=0 premultiplied).
                        let sd = rounded_rect_sdf(
                            fx,
                            fy - shadow_off_y,
                            card_cx,
                            card_cy,
                            hw,
                            hh,
                            radius,
                        )
                        .max(0.0);
                        let t = (1.0 - sd / shadow_r).clamp(0.0, 1.0);
                        let sa = (t * t * 0.44 * user_op).clamp(0.0, 1.0);
                        let a_u8 = (sa * 255.0).round() as u32;
                        *p = a_u8 << 24;
                        continue;
                    }

                    // Inside or on AA edge of rounded card.
                    let mut b = (*p & 0xFF) as f32;
                    let mut g = ((*p >> 8) & 0xFF) as f32;
                    let mut r = ((*p >> 16) & 0xFF) as f32;

                    // Subtle 1px AA border around perimeter.
                    if d > -1.6 {
                        let ring = (1.0 - (d + 0.5).abs() * 1.1).clamp(0.0, 1.0);
                        let ba = if is_top { ring * 0.62 } else { ring * 0.42 };
                        let bc = if is_top { sheen_col } else { border_col };
                        r = r * (1.0 - ba) + bc[0] as f32 * ba;
                        g = g * (1.0 - ba) + bc[1] as f32 * ba;
                        b = b * (1.0 - ba) + bc[2] as f32 * ba;
                    }

                    let card_a = card_cov * user_op;
                    let out_a = if card_cov < 1.0 {
                        let sd = rounded_rect_sdf(
                            fx,
                            fy - shadow_off_y,
                            card_cx,
                            card_cy,
                            hw,
                            hh,
                            radius,
                        )
                        .max(0.0);
                        let t = (1.0 - sd / shadow_r).clamp(0.0, 1.0);
                        let sa = t * t * 0.44 * user_op;
                        (card_a + sa * (1.0 - card_a)).clamp(0.0, 1.0)
                    } else {
                        card_a
                    };

                    // Premultiply card RGB by card_a (shadow RGB is 0).
                    let rb = (b * card_a).round().clamp(0.0, 255.0) as u32;
                    let rg = (g * card_a).round().clamp(0.0, 255.0) as u32;
                    let rr = (r * card_a).round().clamp(0.0, 255.0) as u32;
                    let ra = (out_a * 255.0).round().clamp(0.0, 255.0) as u32;
                    *p = rb | (rg << 8) | (rr << 16) | (ra << 24);
                }
            }

            // Anchor the *visible card edge* (ignoring shadow padding) to monitor corner,
            // scaling offsets by DPI for anchored corners.
            let (ox, oy) = match c.anchor {
                OverlayAnchor::Custom => (c.offset_x.clamp(0, 3840), c.offset_y.clamp(0, 3840)),
                _ => (
                    (c.offset_x as f32 * dpi).round() as i32,
                    (c.offset_y as f32 * dpi).round() as i32,
                ),
            };
            let (raw_cx, raw_cy) = match c.anchor {
                OverlayAnchor::TopLeft => (mon.left + ox, mon.top + oy),
                OverlayAnchor::TopRight => (mon.right - card_w - ox, mon.top + oy),
                OverlayAnchor::BottomLeft => (mon.left + ox, mon.bottom - card_h - oy),
                OverlayAnchor::BottomRight => (mon.right - card_w - ox, mon.bottom - card_h - oy),
                OverlayAnchor::Custom => (mon.left + ox, mon.top + oy),
            };
            let (card_x, card_y) = clamp_overlay_rect(
                raw_cx, raw_cy, card_w, card_h, mon.left, mon.top, mon.right, mon.bottom,
            );
            let win_x = card_x - ox_card;
            let win_y = card_y - oy_card;

            let pt_dst = POINT { x: win_x, y: win_y };
            let pt_src = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: win_w,
                cy: win_h,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd, screen_dc, &pt_dst, &size, mem_dc, &pt_src, 0, &blend, ULW_ALPHA,
            );

            SelectObject(mem_dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            DeleteDC(measure_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);

            Some((card_x, card_y, card_w, card_h))
        }
    }

    unsafe fn paint_strip_and_show(
        hwnd: HWND,
        c: &HudContent,
        mon: RECT,
        dpi: f32,
        scale: f32,
        fonts: &FontSet,
    ) -> Option<(i32, i32, i32, i32)> {
        let pad_x = (12.0 * scale).round() as i32;
        let pad_y = (7.0 * scale).round() as i32;
        let seg_gap = (12.0 * scale).round() as i32;
        let dot_r = (3.2 * scale).max(2.5);
        let shadow_pad = (8.0 * scale).round().clamp(5.0, 16.0) as i32;
        let card_h = (30.0 * scale).round().max(24.0) as i32;
        let radius = (card_h as f32 * 0.45).round();

        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return None;
            }
            let measure_dc = CreateCompatibleDC(screen_dc);
            if measure_dc.is_null() {
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return None;
            }
            let mut segs: Vec<(i32, i32, &str, &str, [u8; 3])> = Vec::with_capacity(c.strip_items.len());
            let mut inner_w = (dot_r * 2.0 + 8.0 * scale).round() as i32;
            for (i, (lbl, val, tone)) in c.strip_items.iter().enumerate() {
                if i > 0 {
                    inner_w += seg_gap;
                }
                let lw = text_width(measure_dc, fonts.graph_lbl, lbl);
                let vw = text_width(measure_dc, fonts.value, val);
                segs.push((lw, vw, lbl.as_str(), val.as_str(), tone_color(*tone, &c.palette)));
                inner_w += lw + (4.0 * scale).round() as i32 + vw;
            }
            let card_w = (inner_w + pad_x * 2).min((mon.right - mon.left - 16).max(120));
            let win_w = card_w + shadow_pad * 2;
            let win_h = card_h + shadow_pad * 2;
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                DeleteDC(measure_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return None;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: win_w,
                    biHeight: -win_h,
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
            let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                std::ptr::null_mut(),
                0,
            );
            if bmp.is_null() || bits_ptr.is_null() {
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                DeleteDC(mem_dc);
                DeleteDC(measure_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                return None;
            }
            let old_bmp = SelectObject(mem_dc, bmp);
            let pixels = std::slice::from_raw_parts_mut(
                bits_ptr as *mut u32,
                (win_w as usize) * (win_h as usize),
            );
            pixels.fill(0);
            let stride = win_w as usize;
            let buf_h = win_h as usize;
            let bg_col = pack_rgb(mix(c.palette.bg, [255, 255, 255], 0.03));
            for py in 0..card_h {
                let row = (shadow_pad + py) as usize * stride + shadow_pad as usize;
                for px in 0..card_w as usize {
                    pixels[row + px] = bg_col;
                }
            }
            let status_rgb = match c.status_state {
                FpsSourceState::Live => [106, 240, 178],
                FpsSourceState::Starting
                | FpsSourceState::NoFrames
                | FpsSourceState::NotInstalled => [246, 198, 86],
                FpsSourceState::Error => [246, 108, 108],
                FpsSourceState::Idle => c.palette.muted,
            };
            draw_glow_dot(
                pixels,
                stride,
                buf_h,
                shadow_pad as f32 + pad_x as f32 + dot_r,
                shadow_pad as f32 + card_h as f32 * 0.5,
                dot_r,
                status_rgb,
                c.status_state == FpsSourceState::Live,
            );

            SetBkMode(mem_dc, TRANSPARENT as i32);
            let mut x = shadow_pad + pad_x + (dot_r * 2.0 + 8.0 * scale).round() as i32;
            let ty = shadow_pad;
            let th = card_h;
            let muted_c = colorref(c.palette.muted);
            for (i, (lw, vw, lbl, val, col)) in segs.into_iter().enumerate() {
                if i > 0 {
                    fill_rect_rgb(
                        pixels,
                        stride,
                        buf_h,
                        x + seg_gap / 2,
                        shadow_pad + pad_y,
                        1,
                        (card_h - pad_y * 2).max(6),
                        c.palette.muted,
                        0.28,
                    );
                    x += seg_gap;
                }
                draw_text(mem_dc, lbl, x, ty, lw + 2, th, fonts.graph_lbl, muted_c, DT_LEFT);
                x += lw + (4.0 * scale).round() as i32;
                draw_text(mem_dc, val, x, ty, vw + 2, th, fonts.value, colorref(col), DT_LEFT);
                x += vw;
            }
            GdiFlush();

            let card_cx = shadow_pad as f32 + card_w as f32 * 0.5;
            let card_cy = shadow_pad as f32 + card_h as f32 * 0.5;
            let hw = card_w as f32 * 0.5;
            let hh = card_h as f32 * 0.5;
            let user_op = c.opacity.clamp(0.4, 1.0);
            let border_col = mix(c.palette.accent, c.palette.bg, 0.42);
            for py in 0..win_h {
                let fy = py as f32 + 0.5;
                let row = py as usize * stride;
                for px in 0..win_w {
                    let fx = px as f32 + 0.5;
                    let d = rounded_rect_sdf(fx, fy, card_cx, card_cy, hw, hh, radius);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    let p = &mut pixels[row + px as usize];
                    if cov <= 0.001 {
                        *p = 0;
                        continue;
                    }
                    let mut b = (*p & 0xFF) as f32;
                    let mut g = ((*p >> 8) & 0xFF) as f32;
                    let mut r = ((*p >> 16) & 0xFF) as f32;
                    if d > -1.4 {
                        let ring = (1.0 - (d + 0.5).abs() * 1.1).clamp(0.0, 1.0) * 0.55;
                        r = r * (1.0 - ring) + border_col[0] as f32 * ring;
                        g = g * (1.0 - ring) + border_col[1] as f32 * ring;
                        b = b * (1.0 - ring) + border_col[2] as f32 * ring;
                    }
                    let a = cov * user_op;
                    *p = ((b * a).round() as u32)
                        | (((g * a).round() as u32) << 8)
                        | (((r * a).round() as u32) << 16)
                        | (((a * 255.0).round() as u32) << 24);
                }
            }

            let (ox, oy) = match c.anchor {
                OverlayAnchor::Custom => (c.offset_x.clamp(0, 3840), c.offset_y.clamp(0, 3840)),
                _ => (
                    (c.offset_x as f32 * dpi).round() as i32,
                    (c.offset_y as f32 * dpi).round() as i32,
                ),
            };
            let (raw_cx, raw_cy) = match c.anchor {
                OverlayAnchor::TopLeft => (mon.left + ox, mon.top + oy),
                OverlayAnchor::TopRight => (mon.right - card_w - ox, mon.top + oy),
                OverlayAnchor::BottomLeft => (mon.left + ox, mon.bottom - card_h - oy),
                OverlayAnchor::BottomRight => (mon.right - card_w - ox, mon.bottom - card_h - oy),
                OverlayAnchor::Custom => (mon.left + ox, mon.top + oy),
            };
            let (card_x, card_y) = clamp_overlay_rect(
                raw_cx, raw_cy, card_w, card_h, mon.left, mon.top, mon.right, mon.bottom,
            );
            let pt_dst = POINT {
                x: card_x - shadow_pad,
                y: card_y - shadow_pad,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE {
                cx: win_w,
                cy: win_h,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd, screen_dc, &pt_dst, &sz, mem_dc, &pt_src, 0, &blend, ULW_ALPHA,
            );
            SelectObject(mem_dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            DeleteDC(measure_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            Some((card_x, card_y, card_w, card_h))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_graph_rgb(
        pixels: &mut [u32],
        stride: usize,
        buf_h: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        samples: &[f32],
        target_ms: Option<f32>,
        scale: f32,
        c: &HudContent,
    ) {
        let inset_bg = mix(c.palette.bg, c.palette.text, 0.055);
        let inset_border = mix(c.palette.muted, c.palette.bg, 0.55);
        fill_rounded_rect_rgb(
            pixels,
            stride,
            buf_h,
            x,
            y,
            w,
            h,
            (5.0 * scale).round(),
            inset_bg,
            0.95,
            Some((inset_border, 0.45)),
        );

        let pad_in = (2.0 * scale).round().max(1.0) as i32;
        let gx = x + pad_in;
        let gy = y + pad_in;
        let gw = (w - pad_in * 2).max(4);
        let gh = (h - pad_in * 2).max(4);

        let target = target_ms.unwrap_or(16.7);
        let max_ms = samples
            .iter()
            .cloned()
            .fold(0.0f32, f32::max)
            .max(target * 1.35)
            .max(20.0);

        // Subtle mid grid line at 50%.
        let mid_y = gy + gh / 2;
        for px in (gx..gx + gw).step_by(4) {
            fill_rect_rgb(
                pixels,
                stride,
                buf_h,
                px,
                mid_y,
                2,
                1,
                c.palette.muted,
                0.14,
            );
        }

        if !samples.is_empty() {
            let take = samples.len().min(96);
            let slice = &samples[samples.len() - take..];
            let step = gw as f32 / take as f32;
            let bar_w = (step * 0.78).floor().max(1.0) as i32;
            let good_c = tone_color(HudTone::Good, &c.palette);
            let warn_c = tone_color(HudTone::Warn, &c.palette);
            let bad_c = tone_color(HudTone::Bad, &c.palette);
            for (i, &ms) in slice.iter().enumerate() {
                let bh = ((ms / max_ms).clamp(0.0, 1.0) * (gh as f32 - 1.0))
                    .round()
                    .max(1.0) as i32;
                let bx = gx + (i as f32 * step).round() as i32;
                if bx >= gx + gw {
                    break;
                }
                let bw = bar_w.min(gx + gw - bx).max(1);
                let col = if ms <= target * 1.15 {
                    good_c
                } else if ms <= target * 2.0 {
                    warn_c
                } else {
                    bad_c
                };
                fill_rect_rgb(pixels, stride, buf_h, bx, gy + gh - bh, bw, bh, col, 0.88);
            }
        }

        // Dashed target frame-time line drawn on top so it remains readable through dense bars.
        if let Some(t) = target_ms {
            let ty = (gy + gh - ((t / max_ms).clamp(0.0, 1.0) * gh as f32).round() as i32)
                .clamp(gy, gy + gh - 1);
            let dash = (4.0 * scale).round().max(3.0) as usize;
            let step = dash * 2;
            let mut px = gx;
            while px < gx + gw {
                let dw = (dash as i32).min(gx + gw - px);
                fill_rect_rgb(pixels, stride, buf_h, px, ty, dw, 1, c.palette.accent, 0.72);
                px += step as i32;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::models::OverlayConfig;

    fn frame(ms: f32, frame_type: &str, displayed: bool, mode: &str) -> PresentFrame {
        PresentFrame {
            frame_time_ms: Some(ms),
            frame_type: frame_type.to_string(),
            displayed,
            present_mode: mode.to_string(),
        }
    }

    fn test_hw() -> OverlayHardware {
        OverlayHardware {
            gpu: "NVIDIA GeForce RTX 5070 Ti".to_string(),
            vram: "16 GB".to_string(),
            gpu_driver: "32.0.15.7602".to_string(),
            cpu: "AMD Ryzen 7 9800X3D 8-Core Processor".to_string(),
            cpu_threads: 16,
            ram_total_gb: 32.0,
            ram_used_gb: 12.5,
            display_w: 2560,
            display_h: 1440,
            refresh_hz: 60,
            os: "Windows 11 Pro 25H2".to_string(),
            ..Default::default()
        }
    }

    fn test_status() -> OverlayStatus {
        OverlayStatus {
            visible: true,
            hotkey_ok: true,
            source: FpsSourceState::Live,
            source_detail: "PresentMon.exe for game.exe".to_string(),
            target_label: "Test Game".to_string(),
            metrics: OverlayMetrics {
                fps: 60.0,
                fps_avg: 59.5,
                frametime_ms: 16.6,
                low_1pct: 48.0,
                low_01pct: 30.0,
                worst_ms: 33.0,
                best_ms: 12.0,
                sample_count: 1200,
                session_secs: 20.0,
                generated_pct: 0.0,
                frame_gen_kind: String::new(),
                frame_gen_active: false,
                frame_gen_x: 0.0,
                dropped_recent: 0,
                present_mode: "Hardware: Independent Flip".to_string(),
                graph: vec![16.0, 17.0, 16.5, 20.0],
            },
            tech: TechInfo {
                state: TechScanState::Ok,
                upscalers: vec!["NVIDIA DLSS".to_string()],
                frame_gen: Vec::new(),
                modules_scanned: 120,
                note: String::new(),
                scanned_pid: None,
            },
            ..Default::default()
        }
    }

    fn test_palette() -> HudPalette {
        HudPalette::default()
    }

    #[test]
    fn csv_header_and_rows_parse() {
        let header_line = "Application,ProcessID,PresentMode,DisplayedTime,FrameType,FrameTime";
        let header = parse_csv_header(header_line).expect("header must parse");
        assert!(parse_csv_header("some warning: no header here").is_none());
        let row = parse_present_row(
            &header,
            "game.exe,4242,Hardware: Independent Flip,16.0,Application,10.5",
        )
        .expect("row must parse");
        assert_eq!(row.frame_time_ms, Some(10.5));
        assert_eq!(row.frame_type, "Application");
        assert!(row.displayed);
        assert_eq!(row.present_mode, "Hardware: Independent Flip");
        let dropped = parse_present_row(
            &header,
            "game.exe,4242,Hardware: Independent Flip,NA,AMD AFMF,5.0",
        )
        .expect("row must parse");
        assert!(!dropped.displayed);
        assert_eq!(dropped.frame_type, "AMD AFMF");
        assert!(is_generated_frame_type(&dropped.frame_type));
        assert!(!is_generated_frame_type("Application"));
        assert!(!is_generated_frame_type(""));
        assert!(parse_present_row(&header, "garbage").is_none());
        assert!(parse_present_row(&header, "game.exe,1,mode,1.0,Application,NA").is_none());
    }

    #[test]
    fn presentmon_console_decoding_and_error_classification() {
        // Real PresentMon 2.6.1 stderr: UTF-16LE with BOM and CRLF.
        let msg = "warning: PresentMon requires elevated privilege in order to query processes\r\n  they can't be targeted by --process_name.\r\n";
        let mut bytes = vec![0xFFu8, 0xFE];
        for u in msg.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let decoded = decode_presentmon_console(&bytes);
        assert!(
            decoded.starts_with("warning: PresentMon requires elevated privilege"),
            "{decoded}"
        );
        assert!(decoded.contains("targeted by --process_name"));
        assert!(!presentmon_line_is_error(
            "warning: PresentMon requires elevated privilege"
        ));
        assert!(!presentmon_line_is_error(
            "warning: 8972 ETW events were lost."
        ));
        assert!(!presentmon_line_is_error(""));
        assert!(presentmon_line_is_error(
            "error: failed to start trace session"
        ));
        assert!(presentmon_line_is_error("Error: Access is denied."));
        assert!(presentmon_line_is_error("failed to open process"));
        assert!(!presentmon_line_is_error("Application,ProcessID,FrameTime"));
        // UTF-8 CSV with BOM stays intact.
        let mut csv = vec![0xEFu8, 0xBB, 0xBF];
        csv.extend_from_slice(b"Application,ProcessID\r\n");
        assert_eq!(decode_presentmon_console(&csv), "Application,ProcessID\r\n");
    }

    #[test]
    fn csv_header_parses_real_presentmon_2_6_stdout_columns() {
        let line = "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,AllowsTearing,PresentMode,FrameType,TimeInMs,MsBetweenSimulationStart,MsBetweenPresents,MsBetweenDisplayChange,MsInPresentAPI,MsRenderPresentLatency,MsUntilDisplayed,CPUStartTimeInMs";
        let header = parse_csv_header(line).expect("real v2.6 header must parse");
        assert_eq!(header.frame_time_idx, 11);
        assert_eq!(header.frame_type_idx, Some(8));
        assert_eq!(header.present_mode_idx, Some(7));
        assert_eq!(header.displayed_idx, Some(15));
        let row = "game.exe,4242,0x1,DXGI,1,0,0,Composed: Flip,Application,789.3,NA,16.6,20.1,0.2,1.3,8.5,290.2";
        let frame = parse_present_row(&header, row).expect("real v2.6 row must parse");
        assert!((frame.frame_time_ms.unwrap() - 16.6).abs() < 0.01);
        assert_eq!(frame.frame_type, "Application");
        assert!(frame.displayed);
        let dropped = "game.exe,4242,0x1,DXGI,1,0,0,Composed: Flip,Application,789.3,NA,16.6,NA,0.2,1.3,NA,290.2";
        let frame = parse_present_row(&header, dropped).unwrap();
        assert!(!frame.displayed);
        assert!(!is_generated_frame_type(&frame.frame_type));
    }

    #[test]
    fn csv_header_supports_legacy_column_names_and_quotes() {
        let header = parse_csv_header("\u{feff}Application,ProcessID,msBetweenPresents")
            .expect("legacy header");
        assert_eq!(header.frame_time_idx, 2);
        assert!(header.frame_type_idx.is_none());
        let row = parse_present_row(&header, "\"my,game.exe\",77,8.25").unwrap();
        assert_eq!(row.frame_time_ms, Some(8.25));
        assert!(row.displayed);
        let quoted = split_csv_line(r#""a,b",2,"say ""hi""""#);
        assert_eq!(quoted[0], "a,b");
        assert_eq!(quoted[1], "2");
        assert_eq!(quoted[2], "say \"hi\"");
    }

    #[test]
    fn aggregator_computes_fps_lows_and_generation() {
        let mut agg = FrameAggregator::default();
        let total = 300usize;
        for i in 0..total {
            // 5 ms frames (200 FPS), final frame is a 20 ms spike.
            let ms = if i == total - 1 { 20.0 } else { 5.0 };
            agg.push(
                i as f64 * 5.0,
                &frame(ms, "Application", true, "Hardware: Independent Flip"),
            );
        }
        let now = (total as f64 - 1.0) * 5.0 + 5.0;
        let m = agg.snapshot(now);
        assert_eq!(m.sample_count, 300);
        assert!((m.fps - 200.0).abs() < 12.0, "fps was {}", m.fps);
        assert!(
            (m.frametime_ms - 5.05).abs() < 0.2,
            "ft was {}",
            m.frametime_ms
        );
        assert_eq!(m.worst_ms, 20.0);
        assert_eq!(m.best_ms, 5.0);
        assert!(
            m.low_1pct < m.fps,
            "1% low {} should trail fps {}",
            m.low_1pct,
            m.fps
        );
        assert!(m.low_01pct <= m.low_1pct);
        assert!(!m.frame_gen_active);
        assert_eq!(m.present_mode, "Hardware: Independent Flip");
        assert_eq!(m.graph.len(), 96);
        // A stalled stream reports zero FPS.
        let stalled = agg.snapshot(now + 5000.0);
        assert_eq!(stalled.fps, 0.0);
    }

    #[test]
    fn aggregator_detects_frame_generation_and_drops() {
        let mut agg = FrameAggregator::default();
        for i in 0..10 {
            let ft = if i % 2 == 0 {
                "Application"
            } else {
                "Intel XeSS-FG"
            };
            agg.push(
                i as f64 * 8.0,
                &frame(8.0, ft, i != 9, "Hardware: Independent Flip"),
            );
        }
        let m = agg.snapshot(80.0);
        assert!(m.frame_gen_active);
        assert!((m.generated_pct - 50.0).abs() < 0.1);
        assert_eq!(m.frame_gen_kind, "Intel XeSS-FG");
        assert!((m.frame_gen_x - 2.0).abs() < 0.01);
        assert_eq!(m.dropped_recent, 1);
    }

    #[test]
    fn module_classifier_labels_all_upscalers_and_frame_gen() {
        let names: Vec<String> = [
            "game.exe",
            "nvngx_dlss.dll",
            "nvngx_dlssg.dll",
            "nvngx_dlssd.dll",
            "dlssg_to_fsr3_amd_is_better.dll",
            "amd_fidelityfx_upscaler_dx12.dll",
            "amd_fidelityfx_framegeneration_dx12.dll",
            "libxess.dll",
            "libxess_fg.dll",
            "ffx_fsr2_api_dx12_x64.dll",
            "fsr4upscaler.dll",
            "kernel32.dll",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let tech = classify_module_names(&names);
        for expected in [
            "NVIDIA DLSS",
            "NVIDIA DLSS Ray Reconstruction",
            "AMD FSR 3",
            "AMD FSR (FidelityFX upscaler)",
            "AMD FSR 2",
            "AMD FSR 4",
            "Intel XeSS",
        ] {
            assert!(
                tech.upscalers.iter().any(|u| u == expected),
                "missing {expected}: {:?}",
                tech.upscalers
            );
        }
        for expected in [
            "NVIDIA DLSS Frame Generation",
            "AMD FSR Frame Generation (DLSS-G mod)",
            "AMD FSR Frame Generation",
            "Intel XeSS-FG",
        ] {
            assert!(
                tech.frame_gen.iter().any(|g| g == expected),
                "missing {expected}: {:?}",
                tech.frame_gen
            );
        }
        assert_eq!(
            tech.frame_gen
                .iter()
                .filter(|g| g.contains("DLSS-G"))
                .count(),
            1
        );
        let none = classify_module_names(&["game.exe".to_string(), "d3d12.dll".to_string()]);
        assert!(none.upscalers.is_empty() && none.frame_gen.is_empty());
    }

    #[test]
    fn live_tips_react_to_metrics_and_hardware() {
        let mut m = OverlayMetrics::default();
        m.fps = 45.0;
        m.low_1pct = 20.0;
        m.frame_gen_active = true;
        m.frame_gen_kind = "AMD AFMF".to_string();
        m.dropped_recent = 5;
        m.present_mode = "Composed: Copy with GPU GDI".to_string();
        let tech = TechInfo {
            state: TechScanState::Ok,
            frame_gen: vec!["NVIDIA DLSS Frame Generation".to_string()],
            ..Default::default()
        };
        let tips = build_live_tips(&m, &tech, &test_hw(), FpsSourceState::Live, "ok");
        assert!(
            tips.iter().any(|t| t.contains("under your 60 Hz")),
            "{tips:?}"
        );
        assert!(tips.iter().any(|t| t.contains("1% lows trail")), "{tips:?}");
        assert!(tips.iter().any(|t| t.contains("AMD AFMF")), "{tips:?}");
        assert!(
            tips.iter().any(|t| t.contains("not reaching the display")),
            "{tips:?}"
        );
        assert!(tips.len() <= 4);

        let idle = build_live_tips(
            &OverlayMetrics::default(),
            &TechInfo::default(),
            &test_hw(),
            FpsSourceState::NotInstalled,
            "",
        );
        assert!(idle.iter().any(|t| t.contains("PresentMon")));

        let mut calm = OverlayMetrics::default();
        calm.fps = 60.0;
        let loaded = build_live_tips(&calm, &tech, &test_hw(), FpsSourceState::Live, "");
        assert!(loaded.iter().any(|t| t.contains("is loaded")));
    }

    #[test]
    fn lookup_links_are_https_and_scoped() {
        let links = build_lookup_links("Hades", Some("1145360"), None);
        assert!(links.iter().all(|l| l.url.starts_with("https://")));
        assert!(links[0].url.contains("pcgamingwiki.com"));
        assert!(links[0].url.contains("search=Hades"));
        assert!(
            links
                .iter()
                .any(|l| l.url == "https://steamcommunity.com/app/1145360/guides/")
        );
        assert!(
            links
                .iter()
                .any(|l| l.url == "https://steamcommunity.com/app/1145360/discussions/")
        );
        assert!(links.iter().any(|l| l.url.contains("howlongtobeat.com")));
        assert!(links.iter().any(|l| l.url.contains("reddit.com")));
        assert!(links.iter().any(|l| l.url.contains("youtube.com")));
        let no_id = build_lookup_links("A Game With Space", None, None);
        assert!(!no_id.iter().any(|l| l.url.contains("steamcommunity.com")));
        assert!(no_id[0].url.contains("search=A+Game+With+Space"));
        let mut resolved = build_lookup_links(
            "Hades",
            None,
            Some("https://www.pcgamingwiki.com/wiki/Hades"),
        );
        assert_eq!(resolved[0].label, "PCGamingWiki page");
        resolved.retain(|l| !l.url.starts_with("http://"));
        assert!(!resolved.is_empty());
    }

    #[test]
    fn presentmon_args_target_pid_or_name() {
        let by_pid = build_presentmon_args(Some(4242), "ignored.exe");
        assert_eq!(by_pid[0], "--process_id");
        assert_eq!(by_pid[1], "4242");
        for flag in [
            "--output_stdout",
            "--no_console_stats",
            "--track_frame_type",
            "--terminate_on_proc_exit",
            "--stop_existing_session",
        ] {
            assert!(by_pid.iter().any(|a| a == flag), "missing {flag}");
        }
        let session_pos = by_pid
            .iter()
            .position(|a| a == "--session_name")
            .expect("session name flag");
        assert_eq!(by_pid[session_pos + 1], PRESENTMON_SESSION_NAME);
        let by_name = build_presentmon_args(None, "game.exe");
        assert_eq!(by_name[0], "--process_name");
        assert_eq!(by_name[1], "game.exe");
        assert!(!by_name.iter().any(|a| a == "--process_id"));
        assert!(by_name.iter().any(|a| a == "--stop_existing_session"));
    }

    #[test]
    fn presentmon_release_picker_requires_official_x64_asset() {
        let json: Value = serde_json::from_str(
            r#"{
                "tag_name": "v2.6.1",
                "assets": [
                    {"name": "PresentMon-2.6.1-x64.msi", "browser_download_url": "https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/PresentMon-2.6.1-x64.msi", "size": 10},
                    {"name": "PresentMon-2.6.1-x64.exe", "browser_download_url": "https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/PresentMon-2.6.1-x64.exe", "size": 980000, "digest": "sha256:809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a"}
                ]
            }"#,
        )
        .unwrap();
        let rel = parse_presentmon_release(&json).expect("release must parse");
        assert_eq!(rel.version, "2.6.1");
        assert!(rel.url.ends_with("PresentMon-2.6.1-x64.exe"));
        assert_eq!(rel.sha256.as_deref(), Some(PRESENTMON_FALLBACK_SHA256));
        assert_eq!(rel.size, 980000);
        let bad: Value = serde_json::from_str(
            r#"{"tag_name":"v1","assets":[{"name":"PresentMon-1-x64.exe","browser_download_url":"https://evil.example/PresentMon-1-x64.exe"}]}"#,
        )
        .unwrap();
        assert!(parse_presentmon_release(&bad).is_none());
        let no_assets: Value = serde_json::from_str(r#"{"tag_name":"v1"}"#).unwrap();
        assert!(parse_presentmon_release(&no_assets).is_none());
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn short_names_and_vram_format() {
        assert_eq!(short_gpu_name("NVIDIA GeForce RTX 5070 Ti"), "RTX 5070 Ti");
        assert_eq!(short_gpu_name("AMD Radeon RX 7900 XTX"), "RX 7900 XTX");
        assert_eq!(
            short_gpu_name("Intel(R) Arc(TM) A770 Graphics"),
            "Arc A770 Graphics"
        );
        assert_eq!(
            short_cpu_name("AMD Ryzen 7 9800X3D 8-Core Processor @ 4.70GHz"),
            "AMD Ryzen 7 9800X3D 8-Core Processor"
        );
        assert_eq!(format_vram(16 * 1024 * 1024 * 1024), "16 GB");
        assert_eq!(format_vram(0), "");
    }

    #[test]
    fn preset_flags_match_expectations() {
        let mut cfg = OverlayConfig::default();
        assert_eq!(cfg.preset, OverlayPreset::Simple);
        let simple = effective_flags(&cfg);
        assert!(
            simple.fps
                && simple.frametime
                && simple.frame_gen
                && simple.upscaler
                && simple.hardware
                && simple.tips
        );
        assert!(!simple.graph && !simple.lows && !simple.session && !simple.hardware_full);

        cfg.preset = OverlayPreset::Minimal;
        let minimal = effective_flags(&cfg);
        assert!(minimal.fps && minimal.frametime);
        assert!(
            !minimal.frame_gen
                && !minimal.hardware
                && !minimal.tips
                && minimal.width_logical < 240.0
        );

        cfg.preset = OverlayPreset::Advanced;
        let adv = effective_flags(&cfg);
        assert!(adv.graph && adv.lows && adv.session && adv.hardware_full && adv.present_mode);
        assert!(adv.tips && adv.tips_count == 2);

        cfg.preset = OverlayPreset::Benchmark;
        let bench = effective_flags(&cfg);
        assert!(bench.hardware_full && bench.graph && bench.width_logical >= 400.0);

        cfg.preset = OverlayPreset::Custom;
        cfg.custom.show_graph = false;
        cfg.custom.show_fps = false;
        cfg.custom.show_hardware = false;
        cfg.custom.width = 999.0;
        cfg.custom.font_scale = 5.0;
        let custom = effective_flags(&cfg);
        assert!(!custom.graph && !custom.fps && !custom.hardware);
        assert_eq!(custom.width_logical, 480.0);
        assert_eq!(custom.font_scale, 1.4);
    }

    #[test]
    fn compose_hud_shapes_output_per_preset() {
        let status = test_status();
        let hw = test_hw();
        let palette = test_palette();
        let pool = vec![
            "Tip A".to_string(),
            "Tip B".to_string(),
            "Tip C".to_string(),
        ];

        let mut cfg = OverlayConfig::default();
        cfg.preset = OverlayPreset::Minimal;
        let minimal = compose_hud(&cfg, palette.accent, &palette, &hw, &status, &pool, 0);
        assert_eq!(minimal.fps_value, "60");
        assert_eq!(minimal.fps_tone, HudTone::Good);
        // Minimal shows only the frame time row under the FPS hero.
        assert_eq!(minimal.blocks.len(), 1);
        match &minimal.blocks[0] {
            HudBlock::Rows(rows) => {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].label, "Frame time");
                assert_eq!(rows[0].value, "16.60 ms");
            }
            other => panic!("unexpected minimal block: {other:?}"),
        }
        assert_eq!(minimal.footer, format!("Beta · {OVERLAY_HOTKEY_LABEL}"));
        assert_eq!(minimal.opacity, 0.9);

        cfg.preset = OverlayPreset::Simple;
        let simple = compose_hud(&cfg, palette.accent, &palette, &hw, &status, &pool, 0);
        assert!(
            simple
                .blocks
                .iter()
                .any(|b| matches!(b, HudBlock::Tips(t) if t == &vec!["Tip A".to_string()]))
        );
        assert!(
            !simple
                .blocks
                .iter()
                .any(|b| matches!(b, HudBlock::Graph { .. }))
        );
        let rows: Vec<&HudRow> = simple
            .blocks
            .iter()
            .filter_map(|b| match b {
                HudBlock::Rows(r) => Some(r),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(
            rows.iter()
                .any(|r| r.label == "Frame gen" && r.value == "Not detected")
        );
        assert!(
            rows.iter()
                .any(|r| r.label == "Upscaler" && r.value == "NVIDIA DLSS")
        );
        assert!(
            rows.iter()
                .any(|r| r.label == "GPU" && r.value == "RTX 5070 Ti")
        );
        assert!(!rows.iter().any(|r| r.label == "VRAM"));
        assert!(simple.footer.contains("FPS via PresentMon"));

        cfg.preset = OverlayPreset::Advanced;
        let adv = compose_hud(&cfg, palette.accent, &palette, &hw, &status, &pool, 1);
        assert!(
            adv.blocks
                .iter()
                .any(|b| matches!(b, HudBlock::Graph { .. }))
        );
        let adv_rows: Vec<&HudRow> = adv
            .blocks
            .iter()
            .filter_map(|b| match b {
                HudBlock::Rows(r) => Some(r),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(adv_rows.iter().any(|r| r.label == "1% low"));
        assert!(
            adv_rows
                .iter()
                .any(|r| r.label == "VRAM" && r.value == "16 GB")
        );
        assert!(
            adv_rows
                .iter()
                .any(|r| r.label == "Display" && r.value == "2560x1440 @ 60 Hz")
        );
        let tips = adv.blocks.iter().find_map(|b| match b {
            HudBlock::Tips(t) => Some(t.clone()),
            _ => None,
        });
        assert_eq!(tips, Some(vec!["Tip B".to_string(), "Tip C".to_string()]));

        cfg.preset = OverlayPreset::Benchmark;
        let bench = compose_hud(&cfg, palette.accent, &palette, &hw, &status, &pool, 0);
        let bench_rows: Vec<&HudRow> = bench
            .blocks
            .iter()
            .filter_map(|b| match b {
                HudBlock::Rows(r) => Some(r),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(bench_rows.iter().any(|r| r.label == "Worst / best"));
        assert!(bench_rows.iter().any(|r| r.label == "Present mode"));

        // Custom: everything off gives no blocks and a muted FPS color only when fps is shown.
        cfg.preset = OverlayPreset::Custom;
        cfg.custom.show_fps = false;
        cfg.custom.show_frametime = false;
        cfg.custom.show_lows = false;
        cfg.custom.show_graph = false;
        cfg.custom.show_session = false;
        cfg.custom.show_frame_gen = false;
        cfg.custom.show_upscaler = false;
        cfg.custom.show_present_mode = false;
        cfg.custom.show_hardware = false;
        cfg.custom.show_tips = false;
        cfg.custom.show_cpu_gpu = false;
        cfg.custom.show_vram_ram = false;
        cfg.custom.show_clock = false;
        cfg.custom.show_session_timer = false;
        cfg.custom.show_pinned_note = false;
        let empty = compose_hud(&cfg, palette.accent, &palette, &hw, &status, &pool, 0);
        assert!(empty.blocks.is_empty());
        assert!(!empty.flags.fps);

        // Frame gen active state shows kind and multiplier with the secondary accent.
        let mut gen_status = test_status();
        gen_status.metrics.frame_gen_active = true;
        gen_status.metrics.frame_gen_kind = "AMD AFMF".to_string();
        gen_status.metrics.frame_gen_x = 1.9;
        cfg.preset = OverlayPreset::Simple;
        let generated_hud = compose_hud(&cfg, palette.accent, &palette, &hw, &gen_status, &pool, 0);
        let gen_rows: Vec<&HudRow> = generated_hud
            .blocks
            .iter()
            .filter_map(|b| match b {
                HudBlock::Rows(r) => Some(r),
                _ => None,
            })
            .flatten()
            .collect();
        let row = gen_rows
            .iter()
            .find(|r| r.label == "Frame gen")
            .expect("frame gen row");
        assert_eq!(row.value, "AMD AFMF · 1.9x");
        assert_eq!(row.tone, HudTone::Accent2);

        // Hidden source shows dashes and muted tone.
        let mut loading = test_status();
        loading.source = FpsSourceState::Starting;
        loading.metrics.fps = 0.0;
        let loading_hud = compose_hud(&cfg, palette.accent, &palette, &hw, &loading, &pool, 0);
        assert_eq!(loading_hud.fps_value, "--");
        assert_eq!(loading_hud.fps_tone, HudTone::Muted);
    }

    #[test]
    fn tip_pool_dedupes_and_appends_defaults() {
        let live = vec!["Same tip".to_string()];
        let fetched = vec!["Same tip".to_string(), "Fetched tip".to_string()];
        let pool = build_tip_pool(&live, &fetched);
        assert_eq!(pool[0], "Same tip");
        assert_eq!(pool[1], "Fetched tip");
        assert_eq!(pool.iter().filter(|t| *t == "Same tip").count(), 1);
        assert!(pool.iter().any(|t| t.contains(OVERLAY_HOTKEY_LABEL)));
    }

    #[test]
    fn overlay_config_serde_roundtrip_and_defaults() {
        let mut cfg = OverlayConfig::default();
        cfg.preset = OverlayPreset::Benchmark;
        cfg.anchor = OverlayAnchor::BottomRight;
        cfg.opacity = 0.75;
        cfg.custom.show_graph = false;
        cfg.presentmon_path = "C:\\Tools\\PresentMon.exe".to_string();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: OverlayConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.preset, OverlayPreset::Benchmark);
        assert_eq!(back.anchor, OverlayAnchor::BottomRight);
        assert!((back.opacity - 0.75).abs() < 0.001);
        assert!(!back.custom.show_graph);
        assert_eq!(back.presentmon_path, "C:\\Tools\\PresentMon.exe");
        let partial: OverlayConfig = serde_json::from_str(r#"{"preset":"Advanced"}"#).unwrap();
        assert_eq!(partial.preset, OverlayPreset::Advanced);
        assert!(partial.enabled);
        assert!(partial.auto_show_in_games);
        assert_eq!(partial.tips_rotate_secs, 8);
        assert!(partial.custom.use_theme_accent);
    }

    #[test]
    fn pcgamingwiki_tip_extraction_skips_noise() {
        let wt = r#"
{{Infobox game}}
== Essential improvements ==
=== Skip intro videos ===
{{Fixbox|description=Delete or rename [[Intro video|intro videos]] to load faster|fix=Go to the Videos folder and remove logo files.}}
{{Fixbox
|description=Disable mouse smoothing in the config file for crisp aim
|fix=Set bSmoothMouse=false
}}
* Use the launcher option to skip the intro.
== Performance ==
* Enable borderless mode for better alt-tab.
* Limit FPS to your refresh rate.
== Save game data ==
* Saves live in Documents.
"#;
        let tips = crate::game_info::extract_pcgamingwiki_tips(wt);
        assert!(
            tips.iter()
                .any(|t| t.contains("Delete or rename intro videos to load faster")),
            "{tips:?}"
        );
        assert!(
            tips.iter()
                .any(|t| t.contains("Disable mouse smoothing in the config file")),
            "{tips:?}"
        );
        assert!(
            tips.iter().any(|t| t.contains("Enable borderless mode")),
            "{tips:?}"
        );
        assert!(tips.len() <= 4);
    }

    #[test]
    fn aggregator_handles_high_fps_and_fg_toggle_without_cap() {
        let mut agg = FrameAggregator::default();
        // 1000 FPS (1.0 ms per frame) delivered all at once (simulating stdout batching).
        for _ in 0..1000 {
            agg.push(
                500.0,
                &frame(1.0, "Application", true, "Hardware: Independent Flip"),
            );
        }
        let m = agg.snapshot(500.0);
        assert!(
            (m.fps - 1000.0).abs() < 1.0,
            "expected ~1000 fps, got {}",
            m.fps
        );
        assert!((m.fps_avg - 1000.0).abs() < 1.0);
        assert!((m.session_secs - 1.0).abs() < 0.01);

        // Turn FG on for 60 frames (50% generated), then off for 150 frames.
        for i in 0..60 {
            let ft = if i % 2 == 0 {
                "Application"
            } else {
                "AMD AFMF"
            };
            agg.push(600.0, &frame(4.0, ft, true, "Hardware: Independent Flip"));
        }
        let on = agg.snapshot(600.0);
        assert!(on.frame_gen_active);
        assert_eq!(on.frame_gen_kind, "AMD AFMF");
        for _ in 0..150 {
            agg.push(
                700.0,
                &frame(4.0, "Application", true, "Hardware: Independent Flip"),
            );
        }
        let off = agg.snapshot(700.0);
        assert!(
            !off.frame_gen_active,
            "FG should turn off after recent window clears"
        );

        // Unknown / NA / N/A frame types must not trigger FG.
        assert!(!is_generated_frame_type("NA"));
        assert!(!is_generated_frame_type("N/A"));
        assert!(!is_generated_frame_type("Unknown"));
    }

    #[test]
    fn target_foreground_matching_avoids_unrelated_apps() {
        let t = OverlayTarget {
            game_id: "steam:1".to_string(),
            title: "Cyberpunk 2077".to_string(),
            pid: None,
            exe_name: "Cyberpunk2077.exe".to_string(),
            appid: Some("1091500".to_string()),
            drive: "C:".to_string(),
            install_dir: r"C:\Steam\steamapps\common\Cyberpunk 2077".to_string(),
            ..Default::default()
        };
        assert!(!match_target_foreground(
            &t,
            100,
            "chrome.exe",
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            999
        ));
        assert!(!match_target_foreground(
            &t,
            999,
            "Cyberpunk2077.exe",
            None,
            999
        ));
        assert!(match_target_foreground(
            &t,
            200,
            "cyberpunk2077.exe",
            None,
            999
        ));
        assert!(match_target_foreground(
            &t,
            201,
            "REDprelauncher.exe",
            Some(r"c:/steam/steamapps/common/cyberpunk 2077/bin/x64/REDprelauncher.exe"),
            999
        ));
    }

    #[test]
    fn clamp_overlay_keeps_card_on_monitor() {
        assert_eq!(
            clamp_overlay_rect(-50, -20, 300, 200, 0, 0, 1920, 1080),
            (0, 0)
        );
        assert_eq!(
            clamp_overlay_rect(2000, 1200, 300, 200, 0, 0, 1920, 1080),
            (1620, 880)
        );
        assert_eq!(
            clamp_overlay_rect(100, 100, 300, 200, -1920, 0, 0, 1080),
            (-300, 100)
        );
    }

    #[test]
    fn language_filter_blocks_russian_and_non_latin_scripts() {
        let en = AppLanguage::English;
        assert!(text_matches_language(
            "Limit FPS to 165 Hz for cooler, steadier frame times.",
            en
        ));
        assert!(text_matches_language(
            "Pokemon and Brutal Legend run smoothly; try borderless mode.",
            en
        ));
        assert!(text_matches_language(
            "Café racer™ supports ultrawide 21:9 resolutions (60° FOV).",
            en
        ));
        assert!(text_matches_language("Set FOV to π radians?", en));
        assert!(!text_matches_language(
            "Патч 1.2 уже доступен для загрузки",
            en
        ));
        assert!(!text_matches_language("Обновление: Patch notes", en));
        assert!(!text_matches_language("大型更新现已上线", en));
        assert!(!text_matches_language("アップデートのお知らせ", en));
        assert!(!text_matches_language("새로운 패치 노트 안내", en));
        assert!(!text_matches_language("تحديث جديد للعبة", en));
        assert!(!text_matches_language("עדכון חדש זמין", en));
        assert!(!text_matches_language("อัปเดตใหม่พร้อมแล้ว", en));
        assert!(!text_matches_language("Νέα ενημέρωση διαθέσιμη", en));
        assert_eq!(AppLanguage::default(), AppLanguage::English);
        assert_eq!(AppLanguage::English.steam_api_name(), "english");
        let cfg: crate::models::AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.language, AppLanguage::English);
    }

    #[test]
    fn strip_preset_and_crosshair_defaults_and_user_hotkey() {
        let cfg = OverlayConfig {
            preset: OverlayPreset::Strip,
            hotkey: "Alt+Shift+F".to_string(),
            ..Default::default()
        };
        assert!(
            !cfg.crosshair.enabled,
            "Custom crosshair must stay OFF by default"
        );
        let flags = effective_flags(&cfg);
        assert!(flags.horizontal_strip);
        assert!(flags.fps && flags.cpu_gpu && flags.clock);

        let mut hw = test_hw();
        hw.cpu_usage_pct = Some(42.0);
        hw.gpu_usage_pct = Some(88.0);
        hw.vram_used_gb = Some(6.4);
        let hud = compose_hud(
            &cfg,
            [136, 192, 208],
            &test_palette(),
            &hw,
            &test_status(),
            &[],
            0,
        );
        assert!(!hud.strip_items.is_empty());
        assert!(hud.strip_items.iter().any(|(k, _, _)| k == "FPS"));
        assert!(hud.strip_items.iter().any(|(k, _, _)| k == "GPU"));
        assert!(hud.strip_items.iter().any(|(k, _, _)| k == "CPU"));
        assert!(hud.footer.contains("Alt+Shift+F"));

        let pool = build_tip_pool_with_hotkey(&[], &[], "Alt+Shift+F");
        assert!(pool.iter().any(|t| t.contains("Alt+Shift+F")));
    }

    #[test]
    fn module_classifier_streamline_fsr31_and_fg_false_positive_guard() {
        let names = vec![
            "sl.dlss_g.dll".to_string(),
            "sl.dlss.dll".to_string(),
            "amd_fidelityfx_dx12.dll".to_string(),
            "my_custom_framegeneration_helper.dll".to_string(),
        ];
        let cls = classify_module_names(&names);
        assert!(cls.upscalers.iter().any(|s| s == "NVIDIA DLSS"));
        assert!(cls.upscalers.iter().any(|s| s == "AMD FSR 3.1"));
        assert!(
            cls.frame_gen
                .iter()
                .any(|s| s == "NVIDIA DLSS Frame Generation")
        );
        assert!(
            !cls.frame_gen.iter().any(|s| s == "AMD FSR Frame Generation"),
            "generic framegeneration DLL must not false-positive as AMD FSR FG"
        );
    }

    #[test]
    fn fg_row_with_na_frametime_falls_back_to_display_change() {
        let header = parse_csv_header(
            "Application,ProcessID,PresentMode,FrameType,MsBetweenPresents,MsBetweenDisplayChange",
        )
        .unwrap();
        let row = parse_present_row(
            &header,
            "game.exe,100,Hardware: Independent Flip,NVIDIA DLSS-G,NA,8.2",
        )
        .expect("FG row with NA MsBetweenPresents should fall back to display change");
        assert!((row.frame_time_ms.unwrap() - 8.2).abs() < 0.01);
        assert!(is_generated_frame_type(&row.frame_type));
    }
}
