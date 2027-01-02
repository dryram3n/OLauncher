use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GameSource {
    Steam,
    Epic,
    Gog,
    Ubisoft,
    Ea,
    BattleNet,
    Riot,
    Xbox,
    Itch,
    Amazon,
    Minecraft,
    Emulator,
    Standalone,
    Custom,
}

impl GameSource {
    pub const ALL: &'static [GameSource] = &[
        GameSource::Steam,
        GameSource::Epic,
        GameSource::Gog,
        GameSource::Ubisoft,
        GameSource::Ea,
        GameSource::BattleNet,
        GameSource::Riot,
        GameSource::Xbox,
        GameSource::Itch,
        GameSource::Amazon,
        GameSource::Minecraft,
        GameSource::Emulator,
        GameSource::Standalone,
        GameSource::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            GameSource::Steam => "Steam",
            GameSource::Epic => "Epic Games",
            GameSource::Gog => "GOG Galaxy",
            GameSource::Ubisoft => "Ubisoft Connect",
            GameSource::Ea => "EA App",
            GameSource::BattleNet => "Battle.net",
            GameSource::Riot => "Riot Games",
            GameSource::Xbox => "Xbox / Store",
            GameSource::Itch => "itch.io",
            GameSource::Amazon => "Amazon Games",
            GameSource::Minecraft => "Minecraft",
            GameSource::Emulator => "Emulator",
            GameSource::Standalone => "Standalone",
            GameSource::Custom => "Custom",
        }
    }

    pub fn short_code(self) -> &'static str {
        match self {
            GameSource::Steam => "STM",
            GameSource::Epic => "EPC",
            GameSource::Gog => "GOG",
            GameSource::Ubisoft => "UBI",
            GameSource::Ea => "EA",
            GameSource::BattleNet => "BNET",
            GameSource::Riot => "RIOT",
            GameSource::Xbox => "XBOX",
            GameSource::Itch => "ITCH",
            GameSource::Amazon => "AMZN",
            GameSource::Minecraft => "MC",
            GameSource::Emulator => "EMU",
            GameSource::Standalone => "PC",
            GameSource::Custom => "USR",
        }
    }

    pub fn priority(self) -> u8 {
        match self {
            GameSource::Custom => 100,
            GameSource::Steam => 95,
            GameSource::Epic => 90,
            GameSource::Gog => 88,
            GameSource::Ubisoft => 86,
            GameSource::Ea => 84,
            GameSource::BattleNet => 82,
            GameSource::Riot => 80,
            GameSource::Xbox => 78,
            GameSource::Itch => 74,
            GameSource::Amazon => 72,
            GameSource::Minecraft => 70,
            GameSource::Emulator => 65,
            GameSource::Standalone => 40,
        }
    }

    pub fn badge_rgb(self) -> [u8; 3] {
        match self {
            GameSource::Steam => [102, 192, 244],
            GameSource::Epic => [225, 228, 234],
            GameSource::Gog => [168, 108, 240],
            GameSource::Ubisoft => [86, 152, 255],
            GameSource::Ea => [255, 110, 92],
            GameSource::BattleNet => [64, 178, 255],
            GameSource::Riot => [235, 74, 88],
            GameSource::Xbox => [72, 198, 108],
            GameSource::Itch => [250, 92, 112],
            GameSource::Amazon => [255, 172, 62],
            GameSource::Minecraft => [118, 204, 96],
            GameSource::Emulator => [210, 148, 255],
            GameSource::Standalone => [146, 162, 184],
            GameSource::Custom => [244, 194, 106],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EmulatorKind {
    RetroArch,
    Dolphin,
    Pcsx2,
    Rpcs3,
    DuckStation,
    Ppsspp,
    Cemu,
    Switch,
    ThreeDs,
    Xenia,
    Mgba,
    MelonDs,
    ScummVm,
    Other,
}

impl EmulatorKind {
    pub fn label(self) -> &'static str {
        match self {
            EmulatorKind::RetroArch => "RetroArch",
            EmulatorKind::Dolphin => "Dolphin",
            EmulatorKind::Pcsx2 => "PCSX2",
            EmulatorKind::Rpcs3 => "RPCS3",
            EmulatorKind::DuckStation => "DuckStation",
            EmulatorKind::Ppsspp => "PPSSPP",
            EmulatorKind::Cemu => "Cemu",
            EmulatorKind::Switch => "Switch Emu",
            EmulatorKind::ThreeDs => "3DS Emu",
            EmulatorKind::Xenia => "Xenia",
            EmulatorKind::Mgba => "mGBA",
            EmulatorKind::MelonDs => "melonDS",
            EmulatorKind::ScummVm => "ScummVM",
            EmulatorKind::Other => "Emulator",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum LaunchAction {
    Executable {
        path: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        cwd: Option<String>,
    },
    Uri {
        uri: String,
    },
    ShellApp {
        aumid: String,
    },
    EmulatorRom {
        emulator_exe: String,
        rom_path: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        cwd: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LaunchVariant {
    pub name: String,
    pub exe_path: String,
    pub args: String,
    pub cwd: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GameEntry {
    pub id: String,
    pub title: String,
    pub sort_title: String,
    pub source: GameSource,
    pub emulator: Option<EmulatorKind>,
    pub platform_tag: Option<String>,
    pub source_id: Option<String>,
    pub install_dir: Option<String>,
    pub exe_path: Option<String>,
    pub drive: String,
    pub size_bytes: u64,
    pub launch: LaunchAction,
    pub custom_args: String,
    pub custom_cwd: String,
    pub launch_variants: Vec<LaunchVariant>,
    pub active_variant: Option<usize>,
    pub cover_path: Option<String>,
    pub hero_path: Option<String>,
    pub icon_path: Option<String>,
    pub logo_path: Option<String>,
    pub favorite: bool,
    pub hidden: bool,
    pub pinned: bool,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
    pub playtime_secs: u64,
    pub launch_count: u32,
    pub last_played_epoch: u64,
    pub added_epoch: u64,
    pub confidence: u8,
    pub detection_reason: String,
    pub notes: String,
    pub user_modified: bool,
    pub installed: bool,
    pub completion_status: crate::smart_collections::CompletionStatus,
    pub user_rating: u8,
    pub hltb_hours_override: Option<f32>,
    pub launch_profile: crate::orchestrator::LaunchProfile,
    pub save_dir: String,
    pub save_dir_confirmed: bool,
    pub auto_backup_saves: bool,
}

impl Default for GameEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            sort_title: String::new(),
            source: GameSource::Standalone,
            emulator: None,
            platform_tag: None,
            source_id: None,
            install_dir: None,
            exe_path: None,
            drive: String::new(),
            size_bytes: 0,
            launch: LaunchAction::Uri { uri: String::new() },
            custom_args: String::new(),
            custom_cwd: String::new(),
            launch_variants: Vec::new(),
            active_variant: None,
            cover_path: None,
            hero_path: None,
            icon_path: None,
            logo_path: None,
            favorite: false,
            hidden: false,
            pinned: false,
            tags: Vec::new(),
            collections: Vec::new(),
            playtime_secs: 0,
            launch_count: 0,
            last_played_epoch: 0,
            added_epoch: 0,
            confidence: 80,
            detection_reason: String::new(),
            notes: String::new(),
            user_modified: false,
            installed: true,
            completion_status: crate::smart_collections::CompletionStatus::None,
            user_rating: 0,
            hltb_hours_override: None,
            launch_profile: crate::orchestrator::LaunchProfile::default(),
            save_dir: String::new(),
            save_dir_confirmed: false,
            auto_backup_saves: false,
        }
    }
}

impl GameEntry {
    pub fn primary_folder(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.install_dir
            && !dir.is_empty()
        {
            return Some(PathBuf::from(dir));
        }
        if let Some(exe) = &self.exe_path
            && let Some(parent) = PathBuf::from(exe).parent()
        {
            return Some(parent.to_path_buf());
        }
        if let LaunchAction::EmulatorRom { rom_path, .. } = &self.launch
            && let Some(parent) = PathBuf::from(rom_path).parent()
        {
            return Some(parent.to_path_buf());
        }
        None
    }

    pub fn format_playtime(&self) -> String {
        if self.playtime_secs == 0 {
            if self.last_played_epoch > 0 {
                return self.format_last_played();
            }
            return "Unplayed".to_string();
        }
        let mins = self.playtime_secs / 60;
        if mins < 1 {
            return "< 1m".to_string();
        }
        if mins < 60 {
            return format!("{mins}m");
        }
        let hrs = mins / 60;
        let rem = mins % 60;
        if rem == 0 {
            format!("{hrs}h")
        } else {
            format!("{hrs}h {rem}m")
        }
    }

    pub fn format_last_played(&self) -> String {
        let now = crate::storage::now_epoch();
        if self.last_played_epoch == 0 {
            return "Never".to_string();
        }
        let diff = now.saturating_sub(self.last_played_epoch);
        let days = diff / 86400;
        if days == 0 {
            "Played today".to_string()
        } else if days == 1 {
            "Yesterday".to_string()
        } else if days < 30 {
            format!("{days}d ago")
        } else if days < 365 {
            format!("{}mo ago", (days / 30).max(1))
        } else {
            format!("{}y ago", (days / 365).max(1))
        }
    }

    pub fn format_size(&self) -> String {
        if self.size_bytes == 0 {
            return "Unknown".to_string();
        }
        const KB: f64 = 1024.0;
        const MB: f64 = KB * 1024.0;
        const GB: f64 = MB * 1024.0;
        let b = self.size_bytes as f64;
        if b >= GB {
            format!("{:.1} GB", b / GB)
        } else if b >= MB {
            format!("{:.0} MB", b / MB)
        } else {
            format!("{:.0} KB", b / KB)
        }
    }

    pub fn normalized_sort_title(title: &str) -> String {
        let lower = title.trim().to_lowercase();
        if let Some(rest) = lower.strip_prefix("the ") {
            rest.to_string()
        } else if let Some(rest) = lower.strip_prefix("a ") {
            rest.to_string()
        } else if let Some(rest) = lower.strip_prefix("an ") {
            rest.to_string()
        } else {
            lower
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub color_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveInfo {
    pub letter: String,
    pub root: String,
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_removable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortMode {
    TitleAsc,
    TitleDesc,
    RecentlyPlayed,
    PlaytimeDesc,
    SizeDesc,
    DateAddedDesc,
    Source,
    Drive,
    ConfidenceDesc,
}

impl SortMode {
    pub const ALL: &'static [SortMode] = &[
        SortMode::TitleAsc,
        SortMode::TitleDesc,
        SortMode::RecentlyPlayed,
        SortMode::PlaytimeDesc,
        SortMode::SizeDesc,
        SortMode::DateAddedDesc,
        SortMode::Source,
        SortMode::Drive,
        SortMode::ConfidenceDesc,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortMode::TitleAsc => "Title (A to Z)",
            SortMode::TitleDesc => "Title (Z to A)",
            SortMode::RecentlyPlayed => "Recently Played",
            SortMode::PlaytimeDesc => "Most Played",
            SortMode::SizeDesc => "Largest Size",
            SortMode::DateAddedDesc => "Recently Added",
            SortMode::Source => "Launcher Source",
            SortMode::Drive => "Drive",
            SortMode::ConfidenceDesc => "Scan Confidence",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryViewTab {
    All,
    Favorites,
    Pinned,
    Recent,
    Emulators,
    Hidden,
    Source(GameSource),
    Collection(String),
    SmartPlaylist(String),
    PlayNext,
    Drive(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewDensity {
    Compact,
    Comfortable,
    Showcase,
    List,
}

impl ViewDensity {
    pub const ALL: &'static [ViewDensity] = &[
        ViewDensity::Compact,
        ViewDensity::Comfortable,
        ViewDensity::Showcase,
        ViewDensity::List,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ViewDensity::Compact => "Compact",
            ViewDensity::Comfortable => "Grid",
            ViewDensity::Showcase => "Showcase",
            ViewDensity::List => "List",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShaderStyle {
    Off,
    ObsidianGlow,
    AuroraDrift,
    CyberGrid,
    WarmPulse,
    LiquidMetal,
    VoidPulse,
    PrismWave,
    SignalLines,
}

impl ShaderStyle {
    pub const ALL: &'static [ShaderStyle] = &[
        ShaderStyle::ObsidianGlow,
        ShaderStyle::AuroraDrift,
        ShaderStyle::CyberGrid,
        ShaderStyle::WarmPulse,
        ShaderStyle::LiquidMetal,
        ShaderStyle::VoidPulse,
        ShaderStyle::PrismWave,
        ShaderStyle::SignalLines,
        ShaderStyle::Off,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ShaderStyle::Off => "Off (Solid)",
            ShaderStyle::ObsidianGlow => "Obsidian Glow",
            ShaderStyle::AuroraDrift => "Aurora Drift",
            ShaderStyle::CyberGrid => "Cyber Grid",
            ShaderStyle::WarmPulse => "Warm Pulse",
            ShaderStyle::LiquidMetal => "Liquid Metal",
            ShaderStyle::VoidPulse => "Void Pulse",
            ShaderStyle::PrismWave => "Prism Wave",
            ShaderStyle::SignalLines => "Signal Lines",
        }
    }

    pub fn id_key(self) -> &'static str {
        match self {
            ShaderStyle::Off => "off",
            ShaderStyle::ObsidianGlow => "obsidian_glow",
            ShaderStyle::AuroraDrift => "aurora_drift",
            ShaderStyle::CyberGrid => "cyber_grid",
            ShaderStyle::WarmPulse => "warm_pulse",
            ShaderStyle::LiquidMetal => "liquid_metal",
            ShaderStyle::VoidPulse => "void_pulse",
            ShaderStyle::PrismWave => "prism_wave",
            ShaderStyle::SignalLines => "signal_lines",
        }
    }

    pub fn index(self) -> u32 {
        match self {
            ShaderStyle::Off => 0,
            ShaderStyle::ObsidianGlow => 1,
            ShaderStyle::AuroraDrift => 2,
            ShaderStyle::CyberGrid => 3,
            ShaderStyle::WarmPulse => 4,
            ShaderStyle::LiquidMetal => 5,
            ShaderStyle::VoidPulse => 6,
            ShaderStyle::PrismWave => 7,
            ShaderStyle::SignalLines => 8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParticleStyle {
    Off,
    Dust,
    Embers,
    Stars,
    Fireflies,
    Rain,
    Snow,
    Sparks,
    Orbs,
}

impl ParticleStyle {
    pub const ALL: &'static [ParticleStyle] = &[
        ParticleStyle::Off,
        ParticleStyle::Dust,
        ParticleStyle::Embers,
        ParticleStyle::Stars,
        ParticleStyle::Fireflies,
        ParticleStyle::Rain,
        ParticleStyle::Snow,
        ParticleStyle::Sparks,
        ParticleStyle::Orbs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ParticleStyle::Off => "Off",
            ParticleStyle::Dust => "Ambient Dust",
            ParticleStyle::Embers => "Warm Embers",
            ParticleStyle::Stars => "Starfield",
            ParticleStyle::Fireflies => "Fireflies",
            ParticleStyle::Rain => "Digital Rain",
            ParticleStyle::Snow => "Drift Snow",
            ParticleStyle::Sparks => "Micro Sparks",
            ParticleStyle::Orbs => "Soft Orbs",
        }
    }

    pub fn id_key(self) -> &'static str {
        match self {
            ParticleStyle::Off => "off",
            ParticleStyle::Dust => "dust",
            ParticleStyle::Embers => "embers",
            ParticleStyle::Stars => "stars",
            ParticleStyle::Fireflies => "fireflies",
            ParticleStyle::Rain => "rain",
            ParticleStyle::Snow => "snow",
            ParticleStyle::Sparks => "sparks",
            ParticleStyle::Orbs => "orbs",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CursorShape {
    System,
    Dot,
    Ring,
    Reticle,
    Blade,
    Diamond,
    CrosshairNova,
    Hexagon,
    Orb,
}

impl CursorShape {
    pub const ALL: &'static [CursorShape] = &[
        CursorShape::System,
        CursorShape::Dot,
        CursorShape::Ring,
        CursorShape::Reticle,
        CursorShape::Blade,
        CursorShape::Diamond,
        CursorShape::CrosshairNova,
        CursorShape::Hexagon,
        CursorShape::Orb,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CursorShape::System => "System Default",
            CursorShape::Dot => "Pulse Dot",
            CursorShape::Ring => "Orbit Ring",
            CursorShape::Reticle => "Tactical Reticle",
            CursorShape::Blade => "Sleek Blade",
            CursorShape::Diamond => "Prism Diamond",
            CursorShape::CrosshairNova => "Crosshair Nova",
            CursorShape::Hexagon => "Hex Frame",
            CursorShape::Orb => "Halo Orb",
        }
    }

    pub fn id_key(self) -> &'static str {
        match self {
            CursorShape::System => "system",
            CursorShape::Dot => "dot",
            CursorShape::Ring => "ring",
            CursorShape::Reticle => "reticle",
            CursorShape::Blade => "blade",
            CursorShape::Diamond => "diamond",
            CursorShape::CrosshairNova => "crosshair_nova",
            CursorShape::Hexagon => "hexagon",
            CursorShape::Orb => "orb",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GpuBackend {
    #[default]
    Auto,
    Dx12,
    Vulkan,
}

impl GpuBackend {
    pub const ALL: &'static [GpuBackend] =
        &[GpuBackend::Auto, GpuBackend::Dx12, GpuBackend::Vulkan];

    pub fn label(self) -> &'static str {
        match self {
            GpuBackend::Auto => "Auto (DX12 / Vulkan)",
            GpuBackend::Dx12 => "DirectX 12",
            GpuBackend::Vulkan => "Vulkan",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StartupView {
    #[default]
    Library,
    Favorites,
    Pinned,
    Recent,
    Immersive,
}

impl StartupView {
    pub const ALL: &'static [StartupView] = &[
        StartupView::Library,
        StartupView::Favorites,
        StartupView::Pinned,
        StartupView::Recent,
        StartupView::Immersive,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StartupView::Library => "All Games",
            StartupView::Favorites => "Favorites",
            StartupView::Pinned => "Pinned",
            StartupView::Recent => "Recently Played",
            StartupView::Immersive => "Immersive Mode",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SoundProfile {
    #[default]
    #[serde(alias = "Obsidian")]
    Flat,
    #[serde(alias = "Warm")]
    SoftMatte,
    #[serde(alias = "Cyber")]
    Tactile,
    Crisp,
}

impl SoundProfile {
    pub const ALL: &'static [SoundProfile] = &[
        SoundProfile::Flat,
        SoundProfile::SoftMatte,
        SoundProfile::Tactile,
        SoundProfile::Crisp,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SoundProfile::Flat => "Flat UI",
            SoundProfile::SoftMatte => "Soft Matte",
            SoundProfile::Tactile => "Tactile Key",
            SoundProfile::Crisp => "Crisp Minimal",
        }
    }

    pub fn id_key(self) -> &'static str {
        match self {
            SoundProfile::Flat => "flat",
            SoundProfile::SoftMatte => "soft_matte",
            SoundProfile::Tactile => "tactile",
            SoundProfile::Crisp => "crisp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityMode {
    Eco,
    Balanced,
    Fluid,
}

impl QualityMode {
    pub const ALL: &'static [QualityMode] =
        &[QualityMode::Eco, QualityMode::Balanced, QualityMode::Fluid];

    pub fn label(self) -> &'static str {
        match self {
            QualityMode::Eco => "Eco (Low Power)",
            QualityMode::Balanced => "Balanced (60 FPS)",
            QualityMode::Fluid => "Fluid (Smooth)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub preset_name: String,
    pub bg: [u8; 3],
    pub surface: [u8; 3],
    pub surface_elevated: [u8; 3],
    pub text: [u8; 3],
    pub text_muted: [u8; 3],
    pub accent: [u8; 3],
    pub accent_secondary: [u8; 3],
    pub glow: [u8; 3],
    pub border: [u8; 3],
    pub card_radius: f32,
    pub ui_scale: f32,
    pub card_spacing: f32,
    pub border_opacity: f32,
    pub surface_opacity: f32,
    pub show_card_badges: bool,
    pub show_drive_badges: bool,
    pub show_hero_spotlight: bool,
    pub glow_intensity: f32,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        crate::theme::preset_obsidian()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectsConfig {
    pub shader_style: ShaderStyle,
    pub shader_speed: f32,
    pub shader_intensity: f32,
    pub vignette: f32,
    pub film_grain: f32,
    pub hero_tint_strength: f32,
    pub particle_style: ParticleStyle,
    pub particle_density: f32,
    pub particle_speed: f32,
    pub quality_mode: QualityMode,
    pub smooth_animations: bool,
    pub card_hover_lift: f32,
    pub pause_when_unfocused: bool,
}

impl Default for EffectsConfig {
    fn default() -> Self {
        Self {
            shader_style: ShaderStyle::ObsidianGlow,
            shader_speed: 0.65,
            shader_intensity: 0.72,
            vignette: 0.55,
            film_grain: 0.03,
            hero_tint_strength: 0.32,
            particle_style: ParticleStyle::Dust,
            particle_density: 0.45,
            particle_speed: 0.6,
            quality_mode: QualityMode::Balanced,
            smooth_animations: true,
            card_hover_lift: 6.0,
            pause_when_unfocused: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CursorConfig {
    pub shape: CursorShape,
    pub size: f32,
    pub smoothness: f32,
    pub trail_enabled: bool,
    pub trail_length: usize,
    pub glow_enabled: bool,
    pub click_ripple: bool,
    pub hover_morph: bool,
    pub use_theme_accent: bool,
    pub custom_color: [u8; 3],
    pub opacity: f32,
}

impl Default for CursorConfig {
    fn default() -> Self {
        Self {
            shape: CursorShape::Ring,
            size: 1.0,
            smoothness: 0.28,
            trail_enabled: true,
            trail_length: 14,
            glow_enabled: true,
            click_ripple: true,
            hover_morph: true,
            use_theme_accent: true,
            custom_color: [108, 224, 255],
            opacity: 0.92,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub enabled: bool,
    pub volume: f32,
    pub profile: SoundProfile,
    pub play_on_hover: bool,
    pub play_on_click: bool,
    pub play_on_launch: bool,
    pub play_on_achievement: bool,
    pub play_on_alerts: bool,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.42,
            profile: SoundProfile::Flat,
            play_on_hover: true,
            play_on_click: true,
            play_on_launch: true,
            play_on_achievement: true,
            play_on_alerts: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OverlayPreset {
    Minimal,
    #[default]
    Simple,
    Advanced,
    Benchmark,
    Strip,
    Custom,
}

impl OverlayPreset {
    pub const ALL: &'static [OverlayPreset] = &[
        OverlayPreset::Minimal,
        OverlayPreset::Simple,
        OverlayPreset::Advanced,
        OverlayPreset::Benchmark,
        OverlayPreset::Strip,
        OverlayPreset::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            OverlayPreset::Minimal => "Minimal",
            OverlayPreset::Simple => "Simple",
            OverlayPreset::Advanced => "Advanced",
            OverlayPreset::Benchmark => "Benchmark",
            OverlayPreset::Strip => "Strip",
            OverlayPreset::Custom => "Custom",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            OverlayPreset::Minimal => "FPS and frame time only",
            OverlayPreset::Simple => "FPS, frame gen, upscaler, core specs, one tip",
            OverlayPreset::Advanced => "Adds 1% lows, graph, session stats, full specs",
            OverlayPreset::Benchmark => "All metrics, graph, frame gen ratio, present mode",
            OverlayPreset::Strip => "Compact single-row horizontal performance bar",
            OverlayPreset::Custom => "Pick each metric and tune the layout",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CrosshairStyle {
    #[default]
    Dot,
    Cross,
    CircleDot,
    TCross,
}

impl CrosshairStyle {
    pub const ALL: &'static [CrosshairStyle] = &[
        CrosshairStyle::Dot,
        CrosshairStyle::Cross,
        CrosshairStyle::CircleDot,
        CrosshairStyle::TCross,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CrosshairStyle::Dot => "Center Dot",
            CrosshairStyle::Cross => "Classic Cross",
            CrosshairStyle::CircleDot => "Circle + Dot",
            CrosshairStyle::TCross => "T-Cross",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayCrosshairConfig {
    pub enabled: bool,
    pub style: CrosshairStyle,
    pub size: f32,
    pub thickness: f32,
    pub gap: f32,
    pub opacity: f32,
    pub color: [u8; 3],
    pub outline: bool,
}

impl Default for OverlayCrosshairConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            style: CrosshairStyle::Cross,
            size: 10.0,
            thickness: 2.0,
            gap: 4.0,
            opacity: 0.9,
            color: [106, 240, 178],
            outline: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OverlayAnchor {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Custom,
}

impl OverlayAnchor {
    pub const ALL: &'static [OverlayAnchor] = &[
        OverlayAnchor::TopLeft,
        OverlayAnchor::TopRight,
        OverlayAnchor::BottomLeft,
        OverlayAnchor::BottomRight,
        OverlayAnchor::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            OverlayAnchor::TopLeft => "Top Left",
            OverlayAnchor::TopRight => "Top Right",
            OverlayAnchor::BottomLeft => "Bottom Left",
            OverlayAnchor::BottomRight => "Bottom Right",
            OverlayAnchor::Custom => "Custom Offset",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayCustomConfig {
    pub show_fps: bool,
    pub show_frametime: bool,
    pub show_lows: bool,
    pub show_graph: bool,
    pub show_session: bool,
    pub show_frame_gen: bool,
    pub show_upscaler: bool,
    pub show_present_mode: bool,
    pub show_hardware: bool,
    pub show_hardware_full: bool,
    pub show_tips: bool,
    pub show_cpu_gpu: bool,
    pub show_vram_ram: bool,
    pub show_clock: bool,
    pub show_session_timer: bool,
    pub show_pinned_note: bool,
    pub horizontal_strip: bool,
    pub tips_count: u8,
    pub show_worst_best: bool,
    pub width: f32,
    pub font_scale: f32,
    pub use_theme_accent: bool,
    pub accent: [u8; 3],
}

impl Default for OverlayCustomConfig {
    fn default() -> Self {
        Self {
            show_fps: true,
            show_frametime: true,
            show_lows: true,
            show_graph: true,
            show_session: true,
            show_frame_gen: true,
            show_upscaler: true,
            show_present_mode: true,
            show_hardware: true,
            show_hardware_full: true,
            show_tips: true,
            show_cpu_gpu: true,
            show_vram_ram: true,
            show_clock: false,
            show_session_timer: true,
            show_pinned_note: false,
            horizontal_strip: false,
            tips_count: 1,
            show_worst_best: false,
            width: 348.0,
            font_scale: 1.0,
            use_theme_accent: true,
            accent: [136, 192, 208],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayConfig {
    pub enabled: bool,
    pub preset: OverlayPreset,
    pub auto_show_in_games: bool,
    pub hide_when_unfocused: bool,
    pub scan_game_modules: bool,
    pub hotkey_enabled: bool,
    /// Overlay toggle hotkey, e.g. "Ctrl+Shift+O".
    pub hotkey: String,
    pub show_tips: bool,
    pub online_tips: bool,
    pub tips_rotate_secs: u32,
    pub anchor: OverlayAnchor,
    pub offset_x: i32,
    pub offset_y: i32,
    pub opacity: f32,
    pub scale: f32,
    pub presentmon_path: String,
    pub custom: OverlayCustomConfig,
    pub crosshair: OverlayCrosshairConfig,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            preset: OverlayPreset::Simple,
            auto_show_in_games: true,
            hide_when_unfocused: true,
            scan_game_modules: true,
            hotkey_enabled: true,
            hotkey: "Ctrl+Shift+O".to_string(),
            show_tips: true,
            online_tips: true,
            tips_rotate_secs: 8,
            anchor: OverlayAnchor::TopLeft,
            offset_x: 24,
            offset_y: 24,
            opacity: 0.9,
            scale: 1.0,
            presentmon_path: String::new(),
            custom: OverlayCustomConfig::default(),
            crosshair: OverlayCrosshairConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScannerConfig {
    pub scan_steam: bool,
    pub scan_epic: bool,
    pub scan_gog: bool,
    pub scan_ubisoft: bool,
    pub scan_ea: bool,
    pub scan_battlenet: bool,
    pub scan_riot: bool,
    pub scan_xbox: bool,
    pub scan_other_launchers: bool,
    pub scan_emulators: bool,
    pub scan_standalone: bool,
    pub deep_drive_scan: bool,
    pub max_standalone_depth: usize,
    pub min_confidence: u8,
    pub excluded_drives: Vec<String>,
    pub custom_scan_dirs: Vec<String>,
    pub excluded_dirs: Vec<String>,
    pub auto_scan_on_first_run: bool,
    pub last_scan_epoch: u64,
}

impl Default for ScannerConfig {
    fn default() -> Self {
        Self {
            scan_steam: true,
            scan_epic: true,
            scan_gog: true,
            scan_ubisoft: true,
            scan_ea: true,
            scan_battlenet: true,
            scan_riot: true,
            scan_xbox: true,
            scan_other_launchers: true,
            scan_emulators: true,
            scan_standalone: true,
            deep_drive_scan: true,
            max_standalone_depth: 4,
            min_confidence: 55,
            excluded_drives: Vec::new(),
            custom_scan_dirs: Vec::new(),
            excluded_dirs: Vec::new(),
            auto_scan_on_first_run: true,
            last_scan_epoch: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AppLanguage {
    #[default]
    English,
}

impl AppLanguage {
    pub const ALL: &'static [AppLanguage] = &[AppLanguage::English];

    pub fn label(self) -> &'static str {
        match self {
            AppLanguage::English => "English",
        }
    }

    pub fn steam_api_name(self) -> &'static str {
        match self {
            AppLanguage::English => "english",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeConfig,
    pub effects: EffectsConfig,
    pub cursor: CursorConfig,
    pub audio: AudioConfig,
    pub scanner: ScannerConfig,
    pub overlay: OverlayConfig,
    pub language: AppLanguage,
    pub gpu_backend: GpuBackend,
    pub font_id: String,
    pub startup_view: StartupView,
    pub start_with_windows: bool,
    pub auto_update: bool,
    pub last_update_check_epoch: u64,
    pub confirm_before_delete: bool,
    pub show_offline_games: bool,
    pub show_info_button_on_cards: bool,
    pub auto_backfill_art: bool,
    pub low_motion_idle: bool,
    pub close_to_tray: bool,
    pub sleep_mode_when_hidden: bool,
    pub global_hotkey_enabled: bool,
    /// Launcher summon hotkey, e.g. "Ctrl+Shift+G".
    pub summon_hotkey: String,
    pub adaptive_palette: bool,
    pub steam_web_api_key: String,
    pub steam_id_64: String,
    pub sort_mode: SortMode,
    pub density: ViewDensity,
    pub card_width: f32,
    pub start_in_immersive: bool,
    pub minimize_on_launch: bool,
    pub gamepad_enabled: bool,
    pub steamgriddb_api_key: String,
    pub auto_fetch_art_with_key: bool,
    pub show_sidebar: bool,
    pub show_status_bar: bool,
    pub show_clock_in_immersive: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub collections: Vec<Collection>,
    pub smart_playlists: Vec<crate::smart_collections::SmartPlaylist>,
    pub play_next_queue: Vec<String>,
    pub save_vault_sync_dir: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeConfig::default(),
            effects: EffectsConfig::default(),
            cursor: CursorConfig::default(),
            audio: AudioConfig::default(),
            scanner: ScannerConfig::default(),
            overlay: OverlayConfig::default(),
            language: AppLanguage::default(),
            gpu_backend: GpuBackend::Auto,
            font_id: "segoe_ui".to_string(),
            startup_view: StartupView::Library,
            start_with_windows: false,
            auto_update: true,
            last_update_check_epoch: 0,
            confirm_before_delete: true,
            show_offline_games: true,
            show_info_button_on_cards: true,
            auto_backfill_art: true,
            low_motion_idle: false,
            close_to_tray: false,
            sleep_mode_when_hidden: true,
            global_hotkey_enabled: true,
            summon_hotkey: "Ctrl+Shift+G".to_string(),
            adaptive_palette: true,
            steam_web_api_key: String::new(),
            steam_id_64: String::new(),
            sort_mode: SortMode::RecentlyPlayed,
            density: ViewDensity::Comfortable,
            card_width: 178.0,
            start_in_immersive: false,
            minimize_on_launch: false,
            gamepad_enabled: true,
            steamgriddb_api_key: String::new(),
            auto_fetch_art_with_key: false,
            show_sidebar: true,
            show_status_bar: true,
            show_clock_in_immersive: true,
            window_width: 1380.0,
            window_height: 860.0,
            collections: vec![
                Collection {
                    id: "col_backlog".to_string(),
                    name: "Backlog".to_string(),
                    color_hex: "#6CE0FF".to_string(),
                },
                Collection {
                    id: "col_chill".to_string(),
                    name: "Chill".to_string(),
                    color_hex: "#7EE0A6".to_string(),
                },
                Collection {
                    id: "col_coop".to_string(),
                    name: "Co-op".to_string(),
                    color_hex: "#F6C26B".to_string(),
                },
            ],
            smart_playlists: crate::smart_collections::default_smart_playlists(),
            play_next_queue: Vec::new(),
            save_vault_sync_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LibraryData {
    pub games: Vec<GameEntry>,
    pub scan_version: u32,
}

#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub stage: String,
    pub detail: String,
    pub progress: f32,
    pub found_so_far: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeBundle {
    pub format_version: u32,
    pub name: String,
    pub theme: ThemeConfig,
    pub effects: EffectsConfig,
    pub cursor: CursorConfig,
    pub audio_profile: SoundProfile,
    pub font_id: String,
    pub density: ViewDensity,
    pub card_width: f32,
    pub adaptive_palette: bool,
}

impl Default for ThemeBundle {
    fn default() -> Self {
        Self {
            format_version: 1,
            name: "OLauncher Style Pack".to_string(),
            theme: ThemeConfig::default(),
            effects: EffectsConfig::default(),
            cursor: CursorConfig::default(),
            audio_profile: SoundProfile::Flat,
            font_id: "segoe_ui".to_string(),
            density: ViewDensity::Comfortable,
            card_width: 178.0,
            adaptive_palette: true,
        }
    }
}

impl ThemeBundle {
    pub fn from_config(name: String, cfg: &AppConfig) -> Self {
        Self {
            format_version: 1,
            name,
            theme: cfg.theme.clone(),
            effects: cfg.effects.clone(),
            cursor: cfg.cursor.clone(),
            audio_profile: cfg.audio.profile,
            font_id: cfg.font_id.clone(),
            density: cfg.density,
            card_width: cfg.card_width,
            adaptive_palette: cfg.adaptive_palette,
        }
    }

    pub fn apply_to_config(&self, cfg: &mut AppConfig) {
        cfg.theme = self.theme.clone();
        cfg.effects = self.effects.clone();
        cfg.cursor = self.cursor.clone();
        cfg.audio.profile = self.audio_profile;
        cfg.font_id = self.font_id.clone();
        cfg.density = self.density;
        cfg.card_width = self.card_width.clamp(130.0, 260.0);
        cfg.adaptive_palette = self.adaptive_palette;
    }
}

#[derive(Debug, Clone)]
pub struct RunningGame {
    pub game_id: String,
    pub title: String,
    #[allow(dead_code)]
    pub pid: Option<u32>,
    #[allow(dead_code)]
    pub started_epoch: u64,
}
