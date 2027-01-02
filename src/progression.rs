use crate::models::{AppConfig, CursorShape, GameEntry, GameSource, ParticleStyle, ShaderStyle};
use crate::storage::now_epoch;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rarity {
    Common,
    Rare,
    Epic,
    Legendary,
    Mythic,
}

impl Rarity {
    pub fn label(self) -> &'static str {
        match self {
            Rarity::Common => "Common",
            Rarity::Rare => "Rare",
            Rarity::Epic => "Epic",
            Rarity::Legendary => "Legendary",
            Rarity::Mythic => "Mythic",
        }
    }

    pub fn color_rgb(self) -> [u8; 3] {
        match self {
            Rarity::Common => [164, 174, 190],
            Rarity::Rare => [102, 198, 255],
            Rarity::Epic => [176, 128, 255],
            Rarity::Legendary => [246, 194, 88],
            Rarity::Mythic => [255, 108, 168],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AchCategory {
    Library,
    Playtime,
    Dedication,
    Launches,
    Streaks,
    Sources,
    Storage,
    Curation,
    Customization,
    Explorer,
    Timing,
    Meta,
}

impl AchCategory {
    pub const ALL: &'static [AchCategory] = &[
        AchCategory::Library,
        AchCategory::Playtime,
        AchCategory::Dedication,
        AchCategory::Launches,
        AchCategory::Streaks,
        AchCategory::Sources,
        AchCategory::Storage,
        AchCategory::Curation,
        AchCategory::Customization,
        AchCategory::Explorer,
        AchCategory::Timing,
        AchCategory::Meta,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AchCategory::Library => "Library",
            AchCategory::Playtime => "Playtime",
            AchCategory::Dedication => "Dedication",
            AchCategory::Launches => "Launches",
            AchCategory::Streaks => "Streaks",
            AchCategory::Sources => "Sources",
            AchCategory::Storage => "Storage",
            AchCategory::Curation => "Curation",
            AchCategory::Customization => "Customization",
            AchCategory::Explorer => "Explorer",
            AchCategory::Timing => "Timing",
            AchCategory::Meta => "Milestones",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MetricKey {
    TotalGames,
    TotalPlaytimeMins,
    MaxSingleGameMins,
    MaxSingleGameLaunches,
    TotalLaunches,
    BestStreak,
    DailyGameOpens,
    UniqueSources,
    SourceGames(GameSource),
    UniqueDrives,
    LibrarySizeGb,
    Favorites,
    Pinned,
    CollectionsTotal,
    GamesInCollections,
    TagsUsed,
    NotesWritten,
    HiddenGames,
    ThemesTried,
    FontsTried,
    CursorsTried,
    ShadersTried,
    ParticlesTried,
    AudioProfilesTried,
    SavedThemesCount,
    ScansCompleted,
    ImmersiveEntries,
    PaletteUses,
    InfoViews,
    ArtBackfilled,
    GamesWithArt,
    ShortcutsCreated,
    CleanupsDone,
    GbCleaned,
    WeekendLaunches,
    NightOwlLaunches,
    EarlyBirdLaunches,
    Level,
    BuiltinUnlocked,
    ExternalUnlocked,
    RewardsUnlocked,
}

#[derive(Debug, Clone)]
pub struct AchievementDef {
    pub id: String,
    pub title: String,
    pub description: String,
    pub category: AchCategory,
    pub rarity: Rarity,
    pub xp_reward: u64,
    pub metric: MetricKey,
    pub target: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BadgeTier {
    Locked,
    Bronze,
    Silver,
    Gold,
    Platinum,
    Obsidian,
}

impl BadgeTier {
    pub fn label(self) -> &'static str {
        match self {
            BadgeTier::Locked => "Unranked",
            BadgeTier::Bronze => "Bronze",
            BadgeTier::Silver => "Silver",
            BadgeTier::Gold => "Gold",
            BadgeTier::Platinum => "Platinum",
            BadgeTier::Obsidian => "Obsidian",
        }
    }

    pub fn color_rgb(self) -> [u8; 3] {
        match self {
            BadgeTier::Locked => [90, 98, 112],
            BadgeTier::Bronze => [198, 134, 88],
            BadgeTier::Silver => [196, 206, 220],
            BadgeTier::Gold => [246, 198, 86],
            BadgeTier::Platinum => [124, 228, 255],
            BadgeTier::Obsidian => [216, 138, 255],
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EvolvingBadgeDef {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub short_glyph: &'static str,
    pub tiers: [u64; 5],
}

pub const EVOLVING_BADGES: &[EvolvingBadgeDef] = &[
    EvolvingBadgeDef {
        id: "collector",
        name: "Collector",
        description: "Grow your unified game library.",
        short_glyph: "COL",
        tiers: [5, 15, 35, 75, 150],
    },
    EvolvingBadgeDef {
        id: "chronometer",
        name: "Chronometer",
        description: "Log total playtime hours across games.",
        short_glyph: "HRS",
        tiers: [1, 10, 50, 150, 500],
    },
    EvolvingBadgeDef {
        id: "streak_keeper",
        name: "Streak Keeper",
        description: "Build consecutive daily check-in streaks.",
        short_glyph: "STK",
        tiers: [3, 7, 14, 30, 100],
    },
    EvolvingBadgeDef {
        id: "unifier",
        name: "Unifier",
        description: "Combine games from multiple launchers.",
        short_glyph: "UNI",
        tiers: [2, 3, 4, 6, 8],
    },
    EvolvingBadgeDef {
        id: "curator",
        name: "Curator",
        description: "Favorite, pin, tag, note, and organize games.",
        short_glyph: "CUR",
        tiers: [5, 15, 35, 75, 150],
    },
    EvolvingBadgeDef {
        id: "stylist",
        name: "Stylist",
        description: "Experiment with themes, fonts, cursors, FX, and audio.",
        short_glyph: "STY",
        tiers: [4, 10, 18, 28, 40],
    },
    EvolvingBadgeDef {
        id: "completionist",
        name: "Completionist",
        description: "Unlock combined built-in and launcher achievements.",
        short_glyph: "ACH",
        tiers: [10, 30, 75, 150, 250],
    },
    EvolvingBadgeDef {
        id: "explorer",
        name: "Explorer",
        description: "Scan drives, use Immersive mode, palette, and ? info.",
        short_glyph: "EXP",
        tiers: [5, 15, 40, 100, 200],
    },
    EvolvingBadgeDef {
        id: "cleaner",
        name: "System Cleaner",
        description: "Run Revo-style cleanups to reclaim disk space.",
        short_glyph: "CLN",
        tiers: [1, 3, 7, 15, 30],
    },
    EvolvingBadgeDef {
        id: "archivist",
        name: "Archivist",
        description: "Keep your library rich with covers and backfilled art.",
        short_glyph: "ART",
        tiers: [3, 10, 25, 50, 100],
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ExternalAchievementItem {
    pub api_name: String,
    pub display_name: String,
    pub description: String,
    pub achieved: bool,
    pub unlock_epoch: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ExternalGameAchievements {
    pub game_id: String,
    pub game_title: String,
    pub source: String,
    pub app_id: String,
    pub unlocked_count: usize,
    pub total_count: usize,
    pub has_real_unlock_state: bool,
    pub items: Vec<ExternalAchievementItem>,
    pub updated_epoch: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SourceSyncStatus {
    pub source: String,
    pub status: String,
    pub games_checked: usize,
    pub unlocked_found: usize,
    pub total_found: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct XpEvent {
    pub reason: String,
    pub amount: u64,
    pub epoch: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PlaySessionRecord {
    pub game_title: String,
    pub day_ymd: String,
    pub started_epoch: u64,
    pub duration_secs: u64,
    pub xp_earned: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileState {
    pub username: String,
    pub bio: String,
    pub equipped_title: String,
    pub xp: u64,
    pub daily_streak: u32,
    pub best_streak: u32,
    pub last_login_day: String,
    pub last_game_open_day: String,
    pub daily_game_opens: u32,
    pub total_launches: u64,
    pub historical_playtime_secs: u64,
    pub steam_uninstalled_playtime_secs: u64,
    pub steam_owned_games_count: u32,
    pub total_sessions_tracked: u64,
    pub daily_play_mins: HashMap<String, u32>,
    pub recent_sessions: Vec<PlaySessionRecord>,
    pub total_cleanups: u32,
    pub total_bytes_cleaned: u64,
    pub total_art_backfilled: u32,
    pub total_scans: u32,
    pub total_info_views: u32,
    pub total_immersive_entries: u32,
    pub total_palette_uses: u32,
    pub total_shortcuts_created: u32,
    pub weekend_launches: u32,
    pub night_owl_launches: u32,
    pub early_bird_launches: u32,
    pub themes_tried: Vec<String>,
    pub fonts_tried: Vec<String>,
    pub cursors_tried: Vec<String>,
    pub shaders_tried: Vec<String>,
    pub particles_tried: Vec<String>,
    pub audio_profiles_tried: Vec<String>,
    pub unlocked_achievements: HashMap<String, u64>,
    pub pinned_badges: Vec<String>,
    pub external_achievements: Vec<ExternalGameAchievements>,
    pub external_sync_status: Vec<SourceSyncStatus>,
    pub xp_feed: Vec<XpEvent>,
    pub created_epoch: u64,
    pub last_sync_epoch: u64,
}

impl Default for ProfileState {
    fn default() -> Self {
        let user = std::env::var("USERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Player".to_string());
        Self {
            username: user,
            bio: "Unified PC gamer running OLauncher.".to_string(),
            equipped_title: "Wanderer".to_string(),
            xp: 0,
            daily_streak: 0,
            best_streak: 0,
            last_login_day: String::new(),
            last_game_open_day: String::new(),
            daily_game_opens: 0,
            total_launches: 0,
            historical_playtime_secs: 0,
            steam_uninstalled_playtime_secs: 0,
            steam_owned_games_count: 0,
            total_sessions_tracked: 0,
            daily_play_mins: HashMap::new(),
            recent_sessions: Vec::new(),
            total_cleanups: 0,
            total_bytes_cleaned: 0,
            total_art_backfilled: 0,
            total_scans: 0,
            total_info_views: 0,
            total_immersive_entries: 0,
            total_palette_uses: 0,
            total_shortcuts_created: 0,
            weekend_launches: 0,
            night_owl_launches: 0,
            early_bird_launches: 0,
            themes_tried: vec!["Obsidian Minimal".to_string()],
            fonts_tried: vec!["segoe_ui".to_string()],
            cursors_tried: vec!["ring".to_string()],
            shaders_tried: vec!["obsidian_glow".to_string()],
            particles_tried: vec!["dust".to_string()],
            audio_profiles_tried: vec!["flat".to_string()],
            unlocked_achievements: HashMap::new(),
            pinned_badges: vec![
                "collector".to_string(),
                "chronometer".to_string(),
                "streak_keeper".to_string(),
                "completionist".to_string(),
            ],
            external_achievements: Vec::new(),
            external_sync_status: Vec::new(),
            xp_feed: Vec::new(),
            created_epoch: now_epoch(),
            last_sync_epoch: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockRequirement {
    Always,
    Level(u32),
    Streak(u32),
    Achievements(usize),
}

impl UnlockRequirement {
    pub fn is_met(self, level: u32, best_streak: u32, ach_count: usize) -> bool {
        match self {
            UnlockRequirement::Always => true,
            UnlockRequirement::Level(lv) => level >= lv,
            UnlockRequirement::Streak(st) => best_streak >= st,
            UnlockRequirement::Achievements(n) => ach_count >= n,
        }
    }

    pub fn label(self) -> String {
        match self {
            UnlockRequirement::Always => "Default".to_string(),
            UnlockRequirement::Level(lv) => format!("Lv. {lv}"),
            UnlockRequirement::Streak(st) => format!("{st}d Streak"),
            UnlockRequirement::Achievements(n) => format!("{n} Achievements"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TitleUnlock {
    pub title: &'static str,
    pub req: UnlockRequirement,
}

pub const PROFILE_TITLES: &[TitleUnlock] = &[
    TitleUnlock {
        title: "Wanderer",
        req: UnlockRequirement::Always,
    },
    TitleUnlock {
        title: "Scout",
        req: UnlockRequirement::Level(2),
    },
    TitleUnlock {
        title: "Curator",
        req: UnlockRequirement::Level(4),
    },
    TitleUnlock {
        title: "Streak Runner",
        req: UnlockRequirement::Streak(3),
    },
    TitleUnlock {
        title: "Archivist",
        req: UnlockRequirement::Level(7),
    },
    TitleUnlock {
        title: "Weekly Regular",
        req: UnlockRequirement::Streak(7),
    },
    TitleUnlock {
        title: "Launcher Unifier",
        req: UnlockRequirement::Level(10),
    },
    TitleUnlock {
        title: "Trophy Hunter",
        req: UnlockRequirement::Achievements(35),
    },
    TitleUnlock {
        title: "Vault Keeper",
        req: UnlockRequirement::Level(15),
    },
    TitleUnlock {
        title: "Obsidian Elite",
        req: UnlockRequirement::Level(22),
    },
    TitleUnlock {
        title: "Grand Completionist",
        req: UnlockRequirement::Achievements(100),
    },
    TitleUnlock {
        title: "Mythic Collector",
        req: UnlockRequirement::Level(35),
    },
];

pub fn theme_requirement(name: &str) -> UnlockRequirement {
    match name {
        "Obsidian Minimal" | "Cyber Kinetic" | "Warm Editorial" | "Frost Glass"
        | "Graphite Emerald" | "Monochrome Ink" => UnlockRequirement::Always,
        "Midnight Sakura" => UnlockRequirement::Level(3),
        "Nordic Slate" => UnlockRequirement::Level(5),
        "Mint Terminal" => UnlockRequirement::Level(8),
        "Solaris Gold" => UnlockRequirement::Level(10),
        "Void Crimson" => UnlockRequirement::Level(12),
        "Ultraviolet" => UnlockRequirement::Level(15),
        "Ember Forge" => UnlockRequirement::Level(18),
        "Obsidian Gold" => UnlockRequirement::Streak(7),
        "Bioluminescent" => UnlockRequirement::Level(22),
        "Titanium" => UnlockRequirement::Level(26),
        "Arctic Mono" => UnlockRequirement::Level(30),
        "Nebula Glass" => UnlockRequirement::Achievements(50),
        _ => UnlockRequirement::Always,
    }
}

pub fn shader_requirement(s: ShaderStyle) -> UnlockRequirement {
    match s {
        ShaderStyle::VoidPulse => UnlockRequirement::Level(6),
        ShaderStyle::PrismWave => UnlockRequirement::Level(11),
        ShaderStyle::SignalLines => UnlockRequirement::Level(16),
        _ => UnlockRequirement::Always,
    }
}

pub fn particle_requirement(p: ParticleStyle) -> UnlockRequirement {
    match p {
        ParticleStyle::Snow => UnlockRequirement::Level(4),
        ParticleStyle::Sparks => UnlockRequirement::Level(9),
        ParticleStyle::Orbs => UnlockRequirement::Level(14),
        _ => UnlockRequirement::Always,
    }
}

pub fn cursor_requirement(c: CursorShape) -> UnlockRequirement {
    match c {
        CursorShape::CrosshairNova => UnlockRequirement::Level(5),
        CursorShape::Hexagon => UnlockRequirement::Level(10),
        CursorShape::Orb => UnlockRequirement::Level(17),
        _ => UnlockRequirement::Always,
    }
}

pub fn font_requirement(font_id: &str) -> UnlockRequirement {
    match font_id {
        "segoe_ui" | "arial" => UnlockRequirement::Always,
        id => crate::theme::FONT_CATALOG
            .iter()
            .find(|f| f.id == id)
            .map(|f| UnlockRequirement::Level(f.unlock_level))
            .unwrap_or(UnlockRequirement::Always),
    }
}

// ---------------- LEVEL MATH ----------------

/// XP required to advance from `level` to `level + 1`.
pub fn xp_step_for_level(level: u32) -> u64 {
    let k = level.saturating_sub(1) as u64;
    120 + k * 65 + k * k * 4
}

/// Cumulative XP required to be at `level` (Lv. 1 starts at 0 XP).
#[cfg(test)]
pub fn total_xp_for_level(level: u32) -> u64 {
    if level <= 1 {
        return 0;
    }
    let mut sum = 0u64;
    for l in 1..level {
        sum = sum.saturating_add(xp_step_for_level(l));
    }
    sum
}

pub struct LevelInfo {
    pub level: u32,
    pub xp_in_level: u64,
    pub xp_needed_for_next: u64,
    pub progress: f32,
}

pub fn level_from_xp(xp: u64) -> LevelInfo {
    let mut level = 1u32;
    let mut remaining = xp;
    loop {
        let step = xp_step_for_level(level);
        if remaining < step || level >= 200 {
            return LevelInfo {
                level,
                xp_in_level: remaining,
                xp_needed_for_next: step,
                progress: if step == 0 {
                    1.0
                } else {
                    (remaining as f32 / step as f32).clamp(0.0, 1.0)
                },
            };
        }
        remaining -= step;
        level += 1;
    }
}

pub fn total_unlockable_rewards_earned(level: u32, best_streak: u32, ach_count: usize) -> usize {
    let mut count = 0usize;
    for (t, _, _, _) in crate::theme::all_unlockable_presets() {
        if theme_requirement(&t.preset_name).is_met(level, best_streak, ach_count) {
            count += 1;
        }
    }
    for f in crate::theme::FONT_CATALOG {
        if f.unlock_level > 1 && level >= f.unlock_level {
            count += 1;
        }
    }
    for &sh in ShaderStyle::ALL {
        let req = shader_requirement(sh);
        if req != UnlockRequirement::Always && req.is_met(level, best_streak, ach_count) {
            count += 1;
        }
    }
    for &pt in ParticleStyle::ALL {
        let req = particle_requirement(pt);
        if req != UnlockRequirement::Always && req.is_met(level, best_streak, ach_count) {
            count += 1;
        }
    }
    for &cs in CursorShape::ALL {
        let req = cursor_requirement(cs);
        if req != UnlockRequirement::Always && req.is_met(level, best_streak, ach_count) {
            count += 1;
        }
    }
    count
}

// ---------------- ACHIEVEMENT CATALOG (280+ BUILT-IN) ----------------

pub fn achievement_catalog() -> &'static [AchievementDef] {
    static CATALOG: OnceLock<Vec<AchievementDef>> = OnceLock::new();
    CATALOG.get_or_init(build_catalog).as_slice()
}

fn rarity_for_idx(i: usize, total: usize) -> (Rarity, u64) {
    let frac = (i as f32) / (total.saturating_sub(1).max(1) as f32);
    if frac < 0.30 {
        (Rarity::Common, 40)
    } else if frac < 0.58 {
        (Rarity::Rare, 90)
    } else if frac < 0.80 {
        (Rarity::Epic, 175)
    } else if frac < 0.94 {
        (Rarity::Legendary, 320)
    } else {
        (Rarity::Mythic, 600)
    }
}

fn add_series(
    out: &mut Vec<AchievementDef>,
    prefix: &str,
    cat: AchCategory,
    metric: MetricKey,
    items: &[(u64, &str, &str)],
) {
    for (i, &(target, title, desc)) in items.iter().enumerate() {
        let (rarity, xp_reward) = rarity_for_idx(i, items.len());
        out.push(AchievementDef {
            id: format!("{prefix}_{target}"),
            title: title.to_string(),
            description: desc.to_string(),
            category: cat,
            rarity,
            xp_reward,
            metric,
            target,
        });
    }
}

fn build_catalog() -> Vec<AchievementDef> {
    let mut v = Vec::with_capacity(300);

    add_series(
        &mut v,
        "lib_games",
        AchCategory::Library,
        MetricKey::TotalGames,
        &[
            (1, "First Spark", "Add or discover your first game."),
            (2, "Double Feature", "Own 2 games in OLauncher."),
            (3, "Starter Trio", "Reach 3 unified games."),
            (5, "Handful of Worlds", "Reach 5 games in your library."),
            (8, "Weekend Rotation", "Reach 8 games in your library."),
            (10, "Shelf Ready", "Reach 10 games in your library."),
            (12, "Dozen Adventures", "Reach 12 unified games."),
            (15, "Growing Backlog", "Reach 15 unified games."),
            (20, "Library Curator", "Reach 20 unified games."),
            (25, "Quarter Century", "Reach 25 unified games."),
            (30, "Arcade Shelf", "Reach 30 unified games."),
            (40, "Dedicated Collector", "Reach 40 unified games."),
            (50, "Fifty Strong", "Reach 50 unified games."),
            (60, "Deep Catalog", "Reach 60 unified games."),
            (75, "Seventy-Five Tales", "Reach 75 unified games."),
            (100, "Century Club", "Reach 100 unified games."),
            (125, "Obsidian Vault", "Reach 125 unified games."),
            (150, "Digital Museum", "Reach 150 unified games."),
            (200, "Archive Baron", "Reach 200 unified games."),
            (250, "Grand Librarian", "Reach 250 unified games."),
            (300, "Completion Horizon", "Reach 300 unified games."),
            (400, "Infinite Shelf", "Reach 400 unified games."),
            (500, "Pantheon of Play", "Reach 500 unified games."),
        ],
    );

    add_series(
        &mut v,
        "time_total",
        AchCategory::Playtime,
        MetricKey::TotalPlaytimeMins,
        &[
            (1, "Warm Up", "Log 1 minute of tracked playtime."),
            (5, "First Five", "Log 5 minutes of tracked playtime."),
            (15, "Quick Session", "Log 15 minutes of playtime."),
            (30, "Half Hour In", "Log 30 minutes of playtime."),
            (60, "First Hour", "Log 1 hour of tracked playtime."),
            (120, "Two Hours Deep", "Log 2 hours of playtime."),
            (300, "Five Hour Club", "Log 5 hours of playtime."),
            (600, "Ten Hour Milestone", "Log 10 hours of playtime."),
            (900, "Fifteen Hours", "Log 15 hours of playtime."),
            (1500, "Full Day Plus", "Log 25 hours of playtime."),
            (2400, "Workweek Gamer", "Log 40 hours of playtime."),
            (3000, "Fifty Hours", "Log 50 hours of playtime."),
            (4500, "Seasoned Player", "Log 75 hours of playtime."),
            (6000, "Centurion Hours", "Log 100 hours of playtime."),
            (9000, "Deep Immersion", "Log 150 hours of playtime."),
            (12000, "Bicentennial Hours", "Log 200 hours of playtime."),
            (15000, "Quarter Thousand", "Log 250 hours of playtime."),
            (21000, "Three-Fifty", "Log 350 hours of playtime."),
            (30000, "Half Millennium", "Log 500 hours of playtime."),
            (45000, "Time Bender", "Log 750 hours of playtime."),
            (
                60000,
                "Thousand Hour Legend",
                "Log 1,000 hours of playtime.",
            ),
            (90000, "Eternal Player", "Log 1,500 hours of playtime."),
            (120000, "Timeless Vault", "Log 2,000 hours of playtime."),
            (180000, "Chronos Master", "Log 3,000 hours of playtime."),
            (
                300000,
                "Five Thousand Hours",
                "Log 5,000 hours of playtime.",
            ),
        ],
    );

    add_series(
        &mut v,
        "ded_time",
        AchCategory::Dedication,
        MetricKey::MaxSingleGameMins,
        &[
            (10, "Trying It Out", "Play one game for 10 minutes."),
            (30, "Hooked", "Play one game for 30 minutes."),
            (60, "Locked In", "Play one game for 1 hour."),
            (120, "Comfort Pick", "Play one game for 2 hours."),
            (300, "Main Squeeze", "Play one game for 5 hours."),
            (600, "Double Digits", "Play one game for 10 hours."),
            (1500, "True Fan", "Play one game for 25 hours."),
            (3000, "Obsessed", "Play one game for 50 hours."),
            (6000, "One-Game Century", "Play one game for 100 hours."),
            (12000, "Mastery Path", "Play one game for 200 hours."),
            (30000, "Pure Devotion", "Play one game for 500 hours."),
            (60000, "Living Legend", "Play one game for 1,000 hours."),
        ],
    );

    add_series(
        &mut v,
        "ded_launch",
        AchCategory::Dedication,
        MetricKey::MaxSingleGameLaunches,
        &[
            (2, "Came Back", "Launch the same game twice."),
            (5, "Frequent Flyer", "Launch one game 5 times."),
            (10, "Comfort Ritual", "Launch one game 10 times."),
            (20, "Old Reliable", "Launch one game 20 times."),
            (35, "Signature Title", "Launch one game 35 times."),
            (50, "Fifty Boots", "Launch one game 50 times."),
            (100, "Hall of Fame", "Launch one game 100 times."),
        ],
    );

    add_series(
        &mut v,
        "launches",
        AchCategory::Launches,
        MetricKey::TotalLaunches,
        &[
            (1, "Liftoff", "Launch your first game through OLauncher."),
            (3, "Warming Up", "Launch games 3 times."),
            (5, "Rolling", "Launch games 5 times."),
            (10, "Ten Launches", "Launch games 10 times."),
            (15, "Regular", "Launch games 15 times."),
            (25, "Quarter Hundred", "Launch games 25 times."),
            (40, "Momentum", "Launch games 40 times."),
            (50, "Fifty Starts", "Launch games 50 times."),
            (75, "Active Player", "Launch games 75 times."),
            (100, "Hundred Boots", "Launch games 100 times."),
            (150, "Dedicated Pilot", "Launch games 150 times."),
            (200, "Double Century", "Launch games 200 times."),
            (300, "Three Hundred", "Launch games 300 times."),
            (500, "Five Hundred Club", "Launch games 500 times."),
            (750, "Relentless", "Launch games 750 times."),
            (1000, "Thousand Launches", "Launch games 1,000 times."),
            (1500, "Launcher Veteran", "Launch games 1,500 times."),
            (2000, "Unstoppable", "Launch games 2,000 times."),
        ],
    );

    add_series(
        &mut v,
        "streak",
        AchCategory::Streaks,
        MetricKey::BestStreak,
        &[
            (2, "Back Again", "Reach a 2-day login streak."),
            (3, "Hat Trick", "Reach a 3-day streak."),
            (5, "Workweek Flow", "Reach a 5-day streak."),
            (7, "Full Week", "Reach a 7-day streak."),
            (10, "Ten straight", "Reach a 10-day streak."),
            (14, "Fortnight Fire", "Reach a 14-day streak."),
            (21, "Habit Formed", "Reach a 21-day streak."),
            (30, "Monthly Devotion", "Reach a 30-day streak."),
            (45, "Seasoned Streak", "Reach a 45-day streak."),
            (60, "Two Month Flame", "Reach a 60-day streak."),
            (90, "Quarter Year", "Reach a 90-day streak."),
            (100, "Triple Digits", "Reach a 100-day streak."),
            (150, "Iron Discipline", "Reach a 150-day streak."),
            (180, "Half Year", "Reach a 180-day streak."),
            (250, "Titanium Habit", "Reach a 250-day streak."),
            (365, "Full Orbit", "Reach a 365-day streak."),
        ],
    );

    add_series(
        &mut v,
        "daily_play",
        AchCategory::Streaks,
        MetricKey::DailyGameOpens,
        &[
            (1, "Daily Player", "Open a game on 1 distinct day."),
            (3, "Three Days Played", "Open a game on 3 distinct days."),
            (7, "Week of Play", "Open a game on 7 distinct days."),
            (14, "Two Weeks Playing", "Open a game on 14 distinct days."),
            (30, "Thirty Game Days", "Open a game on 30 distinct days."),
            (60, "Sixty Game Days", "Open a game on 60 distinct days."),
            (
                100,
                "Hundred Game Days",
                "Open a game on 100 distinct days.",
            ),
            (200, "Two Hundred Days", "Open a game on 200 distinct days."),
            (365, "Year of Gaming", "Open a game on 365 distinct days."),
        ],
    );

    add_series(
        &mut v,
        "sources",
        AchCategory::Sources,
        MetricKey::UniqueSources,
        &[
            (
                2,
                "Bridge Builder",
                "Combine games from 2 launcher sources.",
            ),
            (3, "Triple Threat", "Combine games from 3 sources."),
            (4, "Ecosystem Master", "Combine games from 4 sources."),
            (5, "Five Storefronts", "Combine games from 5 sources."),
            (6, "Omni Launcher", "Combine games from 6 sources."),
            (7, "Cross-Platform Pro", "Combine games from 7 sources."),
            (8, "Grand Unifier", "Combine games from 8 sources."),
            (10, "Every Realm", "Combine games from 10 sources."),
        ],
    );

    add_series(
        &mut v,
        "src_steam",
        AchCategory::Sources,
        MetricKey::SourceGames(GameSource::Steam),
        &[
            (1, "Steam Powered", "Have 1 Steam game."),
            (5, "Steam Shelf", "Have 5 Steam games."),
            (10, "Steam Regular", "Have 10 Steam games."),
            (25, "Steam Collector", "Have 25 Steam games."),
            (50, "Steam Library", "Have 50 Steam games."),
        ],
    );
    add_series(
        &mut v,
        "src_epic",
        AchCategory::Sources,
        MetricKey::SourceGames(GameSource::Epic),
        &[
            (1, "Epic Pickup", "Have 1 Epic Games title."),
            (5, "Epic Stash", "Have 5 Epic Games titles."),
            (10, "Epic Vault", "Have 10 Epic Games titles."),
        ],
    );
    add_series(
        &mut v,
        "src_gog",
        AchCategory::Sources,
        MetricKey::SourceGames(GameSource::Gog),
        &[
            (1, "DRM Free", "Have 1 GOG Galaxy game."),
            (5, "Galaxy Fan", "Have 5 GOG Galaxy games."),
            (10, "Good Old Vault", "Have 10 GOG Galaxy games."),
        ],
    );
    add_series(
        &mut v,
        "src_xbox",
        AchCategory::Sources,
        MetricKey::SourceGames(GameSource::Xbox),
        &[
            (1, "Storefront Guest", "Have 1 Xbox / Store game."),
            (5, "Game Pass Ready", "Have 5 Xbox / Store games."),
        ],
    );
    add_series(
        &mut v,
        "src_std",
        AchCategory::Sources,
        MetricKey::SourceGames(GameSource::Standalone),
        &[
            (1, "Indie Hunter", "Detect 1 standalone PC game."),
            (5, "Portable Stash", "Detect 5 standalone PC games."),
            (10, "Deep Drive Finder", "Detect 10 standalone PC games."),
        ],
    );
    add_series(
        &mut v,
        "src_emu",
        AchCategory::Sources,
        MetricKey::SourceGames(GameSource::Emulator),
        &[
            (1, "Retro Boot", "Add or detect 1 emulator ROM."),
            (5, "Nostalgia Box", "Have 5 emulator ROMs."),
            (15, "Arcade Preservationist", "Have 15 emulator ROMs."),
        ],
    );
    add_series(
        &mut v,
        "src_custom",
        AchCategory::Sources,
        MetricKey::SourceGames(GameSource::Custom),
        &[
            (1, "Handcrafted", "Add 1 custom game entry."),
            (3, "Personal Touch", "Add 3 custom game entries."),
            (5, "Bespoke Catalog", "Add 5 custom game entries."),
        ],
    );

    add_series(
        &mut v,
        "drives",
        AchCategory::Storage,
        MetricKey::UniqueDrives,
        &[
            (2, "Dual Drives", "Have games spread across 2 drives."),
            (3, "Triple Storage", "Have games spread across 3 drives."),
            (4, "Drive Array", "Have games spread across 4 drives."),
            (5, "Storage Architect", "Have games spread across 5 drives."),
        ],
    );

    add_series(
        &mut v,
        "size_gb",
        AchCategory::Storage,
        MetricKey::LibrarySizeGb,
        &[
            (10, "First Ten Gigs", "Install 10 GB of unified games."),
            (25, "Warming the SSD", "Install 25 GB of games."),
            (50, "Fifty Gigabytes", "Install 50 GB of games."),
            (100, "Hundred Gig Club", "Install 100 GB of games."),
            (200, "Heavy Hitter", "Install 200 GB of games."),
            (350, "Partition Filler", "Install 350 GB of games."),
            (500, "Half Terabyte", "Install 500 GB of games."),
            (750, "Serious Storage", "Install 750 GB of games."),
            (1000, "One Terabyte Club", "Install 1 TB of unified games."),
            (2000, "Two Terabytes", "Install 2 TB of games."),
            (3000, "Three Terabytes", "Install 3 TB of games."),
            (5000, "Data Hoarder", "Install 5 TB of games."),
        ],
    );

    add_series(
        &mut v,
        "favs",
        AchCategory::Curation,
        MetricKey::Favorites,
        &[
            (1, "Gold Star", "Favorite your first game."),
            (3, "Top Picks", "Favorite 3 games."),
            (5, "Shortlist", "Favorite 5 games."),
            (10, "Essential Ten", "Favorite 10 games."),
            (20, "Greatest Hits", "Favorite 20 games."),
            (35, "Hall of Favorites", "Favorite 35 games."),
            (50, "All-Star Roster", "Favorite 50 games."),
        ],
    );
    add_series(
        &mut v,
        "pins",
        AchCategory::Curation,
        MetricKey::Pinned,
        &[
            (1, "Top Priority", "Pin your first game."),
            (3, "Active Rotation", "Pin 3 games."),
            (5, "Quick Dock", "Pin 5 games."),
            (10, "Front Row", "Pin 10 games."),
        ],
    );
    add_series(
        &mut v,
        "cols",
        AchCategory::Curation,
        MetricKey::CollectionsTotal,
        &[
            (
                4,
                "Custom Shelf",
                "Create a new collection beyond the defaults.",
            ),
            (6, "Genre Organizer", "Maintain 6 collections."),
            (8, "Taxonomy Pro", "Maintain 8 collections."),
            (12, "Catalog Architect", "Maintain 12 collections."),
            (20, "Master Indexer", "Maintain 20 collections."),
        ],
    );
    add_series(
        &mut v,
        "col_games",
        AchCategory::Curation,
        MetricKey::GamesInCollections,
        &[
            (1, "Shelved", "Place a game into a collection."),
            (5, "Neat Stack", "Organize 5 games into collections."),
            (10, "Sorted Library", "Organize 10 games into collections."),
            (25, "Tidy Archive", "Organize 25 games into collections."),
            (50, "Pristine Index", "Organize 50 games into collections."),
        ],
    );
    add_series(
        &mut v,
        "tags",
        AchCategory::Curation,
        MetricKey::TagsUsed,
        &[
            (1, "Tagged", "Add your first game tag."),
            (5, "Label Maker", "Apply 5 total tags."),
            (10, "Meta Writer", "Apply 10 total tags."),
            (25, "Tag Cloud", "Apply 25 total tags."),
            (50, "Hyper Indexed", "Apply 50 total tags."),
        ],
    );
    add_series(
        &mut v,
        "notes",
        AchCategory::Curation,
        MetricKey::NotesWritten,
        &[
            (1, "Field Note", "Write notes for 1 game."),
            (3, "Journalist", "Write notes for 3 games."),
            (10, "Chronicler", "Write notes for 10 games."),
            (25, "Lore Keeper", "Write notes for 25 games."),
        ],
    );
    add_series(
        &mut v,
        "hidden",
        AchCategory::Curation,
        MetricKey::HiddenGames,
        &[
            (1, "Out of Sight", "Hide 1 game from the main grid."),
            (3, "Minimalist", "Hide 3 games."),
            (10, "Clean Sweep", "Hide 10 games."),
        ],
    );

    add_series(
        &mut v,
        "cust_themes",
        AchCategory::Customization,
        MetricKey::ThemesTried,
        &[
            (2, "New Palette", "Try 2 different themes."),
            (4, "Mood Swinger", "Try 4 different themes."),
            (6, "Base Explorer", "Try 6 different themes."),
            (9, "Chromatic", "Try 9 different themes."),
            (12, "Interior Designer", "Try 12 different themes."),
            (16, "Palette Master", "Try 16 different themes."),
            (
                18,
                "Full Spectrum",
                "Try all 18 built-in and unlockable themes.",
            ),
        ],
    );
    add_series(
        &mut v,
        "cust_fonts",
        AchCategory::Customization,
        MetricKey::FontsTried,
        &[
            (2, "Typesetter", "Try 2 fonts."),
            (4, "Typographer", "Try 4 fonts."),
            (6, "Print Studio", "Try 6 fonts."),
            (8, "Letterform Pro", "Try 8 fonts."),
        ],
    );
    add_series(
        &mut v,
        "cust_cursors",
        AchCategory::Customization,
        MetricKey::CursorsTried,
        &[
            (2, "Fresh Pointer", "Try 2 cursor shapes."),
            (4, "Cursor Collector", "Try 4 cursor shapes."),
            (6, "Pointer Artisan", "Try 6 cursor shapes."),
            (8, "Cursor Virtuoso", "Try 8 cursor shapes."),
        ],
    );
    add_series(
        &mut v,
        "cust_shaders",
        AchCategory::Customization,
        MetricKey::ShadersTried,
        &[
            (2, "Shader Tinker", "Try 2 background shaders."),
            (4, "Atmosphere Lab", "Try 4 background shaders."),
            (6, "Visual Director", "Try 6 background shaders."),
            (8, "WGSL Connoisseur", "Try 8 background shaders."),
        ],
    );
    add_series(
        &mut v,
        "cust_particles",
        AchCategory::Customization,
        MetricKey::ParticlesTried,
        &[
            (2, "Floating Dust", "Try 2 particle styles."),
            (4, "Ambient Artist", "Try 4 particle styles."),
            (6, "Particle Weaver", "Try 6 particle styles."),
            (8, "Weather Master", "Try 8 particle styles."),
        ],
    );
    add_series(
        &mut v,
        "cust_audio",
        AchCategory::Customization,
        MetricKey::AudioProfilesTried,
        &[
            (2, "Sound Check", "Try 2 flat UI audio profiles."),
            (3, "Tactile Ear", "Try 3 UI audio profiles."),
            (4, "Acoustic Complete", "Try all 4 UI audio profiles."),
        ],
    );
    add_series(
        &mut v,
        "cust_saved",
        AchCategory::Customization,
        MetricKey::SavedThemesCount,
        &[
            (1, "Theme Author", "Save 1 custom theme preset."),
            (3, "Design Studio", "Save 3 custom theme presets."),
            (5, "Aesthetic Lab", "Save 5 custom theme presets."),
        ],
    );

    add_series(
        &mut v,
        "exp_scans",
        AchCategory::Explorer,
        MetricKey::ScansCompleted,
        &[
            (1, "Drive Sweep", "Complete 1 full drive scan."),
            (3, "Scanner Regular", "Complete 3 full drive scans."),
            (5, "Fresh Index", "Complete 5 scans."),
            (10, "Radar Online", "Complete 10 scans."),
            (25, "Obsidian Sweep", "Complete 25 scans."),
            (50, "Perpetual Recon", "Complete 50 scans."),
        ],
    );
    add_series(
        &mut v,
        "exp_imm",
        AchCategory::Explorer,
        MetricKey::ImmersiveEntries,
        &[
            (1, "Big Picture", "Enter Immersive Mode once."),
            (5, "Couch Mode", "Enter Immersive Mode 5 times."),
            (15, "Living Room Pro", "Enter Immersive Mode 15 times."),
            (30, "Cinema Launcher", "Enter Immersive Mode 30 times."),
            (75, "Fullscreen Native", "Enter Immersive Mode 75 times."),
        ],
    );
    add_series(
        &mut v,
        "exp_pal",
        AchCategory::Explorer,
        MetricKey::PaletteUses,
        &[
            (1, "Quick Jumper", "Open the Command Palette (Ctrl+K)."),
            (5, "Keyboard First", "Use the Command Palette 5 times."),
            (15, "Speedrunner", "Use the Command Palette 15 times."),
            (30, "Zero Mouse", "Use the Command Palette 30 times."),
            (75, "Command Line Soul", "Use the Command Palette 75 times."),
        ],
    );
    add_series(
        &mut v,
        "exp_info",
        AchCategory::Explorer,
        MetricKey::InfoViews,
        &[
            (1, "Curious Mind", "Inspect game details with the ? button."),
            (5, "Spec Checker", "Inspect 5 game info cards."),
            (15, "Data Driven", "Inspect 15 game info cards."),
            (30, "Researcher", "Inspect 30 game info cards."),
            (75, "Hardware Analyst", "Inspect 75 game info cards."),
            (150, "Intel Master", "Inspect 150 game info cards."),
        ],
    );
    add_series(
        &mut v,
        "exp_art",
        AchCategory::Explorer,
        MetricKey::ArtBackfilled,
        &[
            (1, "Blank Canvas Filled", "Backfill artwork for 1 game."),
            (3, "Gallery Fixer", "Backfill artwork for 3 games."),
            (5, "Cover Curator", "Backfill artwork for 5 games."),
            (10, "Art Restorer", "Backfill artwork for 10 games."),
            (25, "Poster Wall", "Backfill artwork for 25 games."),
            (50, "Studio Showcase", "Backfill artwork for 50 games."),
            (100, "Visual Perfection", "Backfill artwork for 100 games."),
        ],
    );
    add_series(
        &mut v,
        "exp_hasart",
        AchCategory::Explorer,
        MetricKey::GamesWithArt,
        &[
            (1, "First Poster", "Have artwork on 1 game."),
            (5, "Visual Shelf", "Have artwork on 5 games."),
            (10, "Crisp Wall", "Have artwork on 10 games."),
            (25, "Vibrant Grid", "Have artwork on 25 games."),
            (50, "Museum Wall", "Have artwork on 50 games."),
        ],
    );
    add_series(
        &mut v,
        "exp_sc",
        AchCategory::Explorer,
        MetricKey::ShortcutsCreated,
        &[
            (
                1,
                "One-Click Access",
                "Create 1 desktop shortcut for a game.",
            ),
            (3, "Quick Desktop", "Create 3 desktop shortcuts."),
            (5, "Shortcut Suite", "Create 5 desktop shortcuts."),
            (10, "Desktop Commander", "Create 10 desktop shortcuts."),
        ],
    );
    add_series(
        &mut v,
        "exp_clean",
        AchCategory::Explorer,
        MetricKey::CleanupsDone,
        &[
            (1, "Fresh Slate", "Complete 1 Revo-style game cleanup."),
            (3, "Dust Free", "Complete 3 game cleanups."),
            (5, "Lean Machine", "Complete 5 game cleanups."),
            (10, "Deep Cleaner", "Complete 10 game cleanups."),
            (25, "Zero Leftovers", "Complete 25 game cleanups."),
        ],
    );
    add_series(
        &mut v,
        "exp_gbcln",
        AchCategory::Explorer,
        MetricKey::GbCleaned,
        &[
            (1, "Gig Reclaimed", "Reclaim 1 GB via Cleanup."),
            (5, "Breathing Room", "Reclaim 5 GB via Cleanup."),
            (10, "Fresh Ten", "Reclaim 10 GB via Cleanup."),
            (25, "Major Purge", "Reclaim 25 GB via Cleanup."),
            (50, "Drive Rescue", "Reclaim 50 GB via Cleanup."),
            (100, "Hundred Gig Freed", "Reclaim 100 GB via Cleanup."),
        ],
    );

    add_series(
        &mut v,
        "time_wknd",
        AchCategory::Timing,
        MetricKey::WeekendLaunches,
        &[
            (1, "Weekend Warrior", "Launch 1 game on a weekend."),
            (5, "Saturday Sessions", "Launch 5 games on weekends."),
            (15, "Sunday Chill", "Launch 15 games on weekends."),
            (30, "Off-Duty Regular", "Launch 30 games on weekends."),
            (50, "Weekend Legend", "Launch 50 games on weekends."),
        ],
    );
    add_series(
        &mut v,
        "time_night",
        AchCategory::Timing,
        MetricKey::NightOwlLaunches,
        &[
            (
                1,
                "After Midnight",
                "Launch 1 game between midnight and 5 AM.",
            ),
            (5, "Night Owl", "Launch 5 games late at night."),
            (15, "Midnight Oil", "Launch 15 games late at night."),
            (30, "Nocturnal", "Launch 30 games late at night."),
            (50, "3 AM Regular", "Launch 50 games late at night."),
        ],
    );
    add_series(
        &mut v,
        "time_early",
        AchCategory::Timing,
        MetricKey::EarlyBirdLaunches,
        &[
            (1, "Dawn Boot", "Launch 1 game between 5 AM and 8 AM."),
            (5, "Early Bird", "Launch 5 games early in the morning."),
            (15, "Sunrise Quest", "Launch 15 games early in the morning."),
            (
                30,
                "Morning Ritual",
                "Launch 30 games early in the morning.",
            ),
            (
                50,
                "First Light Pro",
                "Launch 50 games early in the morning.",
            ),
        ],
    );

    add_series(
        &mut v,
        "meta_lvl",
        AchCategory::Meta,
        MetricKey::Level,
        &[
            (2, "Level 2", "Reach profile Level 2."),
            (3, "Level 3", "Reach profile Level 3."),
            (5, "Level 5", "Reach profile Level 5."),
            (8, "Level 8", "Reach profile Level 8."),
            (10, "Double Digit", "Reach profile Level 10."),
            (15, "Rising Rank", "Reach profile Level 15."),
            (20, "Veteran", "Reach profile Level 20."),
            (25, "Quarter Century Lv", "Reach profile Level 25."),
            (30, "Elite Tier", "Reach profile Level 30."),
            (40, "Ascendant", "Reach profile Level 40."),
            (50, "Halfway to 100", "Reach profile Level 50."),
            (60, "Obsidian Rank", "Reach profile Level 60."),
            (75, "Grandmaster", "Reach profile Level 75."),
            (100, "Apex Level", "Reach profile Level 100."),
        ],
    );
    add_series(
        &mut v,
        "meta_ach",
        AchCategory::Meta,
        MetricKey::BuiltinUnlocked,
        &[
            (5, "Getting Started", "Unlock 5 built-in achievements."),
            (10, "Ten Trophies", "Unlock 10 built-in achievements."),
            (20, "Trophy Case", "Unlock 20 built-in achievements."),
            (35, "Hunter", "Unlock 35 built-in achievements."),
            (50, "Fifty Milestones", "Unlock 50 built-in achievements."),
            (
                75,
                "Seventy-Five Strong",
                "Unlock 75 built-in achievements.",
            ),
            (100, "Centurion", "Unlock 100 built-in achievements."),
            (
                125,
                "Relentless Hunter",
                "Unlock 125 built-in achievements.",
            ),
            (150, "Hall of Mastery", "Unlock 150 built-in achievements."),
            (175, "Obsidian Laurels", "Unlock 175 built-in achievements."),
            (200, "Two Hundred Club", "Unlock 200 built-in achievements."),
            (225, "Nearly Absolute", "Unlock 225 built-in achievements."),
            (
                250,
                "Mythic Completion",
                "Unlock 250 built-in achievements.",
            ),
        ],
    );
    add_series(
        &mut v,
        "meta_ext",
        AchCategory::Meta,
        MetricKey::ExternalUnlocked,
        &[
            (
                1,
                "Cross-Sync Start",
                "Combine 1 unlocked achievement from another launcher.",
            ),
            (5, "Imported Glory", "Combine 5 external achievements."),
            (
                10,
                "Multi-Launcher Score",
                "Combine 10 external achievements.",
            ),
            (25, "Combined Force", "Combine 25 external achievements."),
            (50, "Unified Gamer", "Combine 50 external achievements."),
            (
                100,
                "External Century",
                "Combine 100 external achievements.",
            ),
            (250, "Trophy Titan", "Combine 250 external achievements."),
            (
                500,
                "Half-Grand Combined",
                "Combine 500 external achievements.",
            ),
            (
                1000,
                "Thousand Trophies",
                "Combine 1,000 external achievements.",
            ),
        ],
    );
    add_series(
        &mut v,
        "meta_rw",
        AchCategory::Meta,
        MetricKey::RewardsUnlocked,
        &[
            (
                3,
                "First Unlocks",
                "Unlock 3 themes, fonts, cursors, or FX.",
            ),
            (6, "Expanding Wardrobe", "Unlock 6 customization rewards."),
            (10, "Full Closet", "Unlock 10 customization rewards."),
            (15, "Style Icon", "Unlock 15 customization rewards."),
            (20, "Vault Unlocked", "Unlock 20 customization rewards."),
        ],
    );

    v
}

// ---------------- SNAPSHOT & EVALUATION ----------------

pub struct EvalSnapshot {
    pub total_games: u64,
    pub total_playtime_secs: u64,
    pub max_single_game_mins: u64,
    pub max_single_game_launches: u64,
    pub total_launches: u64,
    pub best_streak: u64,
    pub daily_game_opens: u64,
    pub unique_sources: u64,
    pub source_counts: HashMap<GameSource, u64>,
    pub unique_drives: u64,
    pub library_size_gb: u64,
    pub favorites: u64,
    pub pinned: u64,
    pub collections_total: u64,
    pub games_in_collections: u64,
    pub tags_used: u64,
    pub notes_written: u64,
    pub hidden_games: u64,
    pub themes_tried: u64,
    pub fonts_tried: u64,
    pub cursors_tried: u64,
    pub shaders_tried: u64,
    pub particles_tried: u64,
    pub audio_profiles_tried: u64,
    pub saved_themes_count: u64,
    pub scans_completed: u64,
    pub immersive_entries: u64,
    pub palette_uses: u64,
    pub info_views: u64,
    pub art_backfilled: u64,
    pub games_with_art: u64,
    pub shortcuts_created: u64,
    pub cleanups_done: u64,
    pub gb_cleaned: u64,
    pub weekend_launches: u64,
    pub night_owl_launches: u64,
    pub early_bird_launches: u64,
    pub level: u64,
    pub builtin_unlocked: u64,
    pub external_unlocked: u64,
    pub external_possible: u64,
    pub rewards_unlocked: u64,
}

impl EvalSnapshot {
    pub fn build(
        profile: &ProfileState,
        games: &[GameEntry],
        config: &AppConfig,
        saved_themes_count: usize,
    ) -> Self {
        let mut source_counts: HashMap<GameSource, u64> = HashMap::new();
        let mut drives: HashSet<String> = HashSet::new();
        let mut total_bytes = 0u64;
        let mut lib_playtime = 0u64;
        let mut max_game_secs = 0u64;
        let mut max_game_launches = 0u64;
        let mut favs = 0u64;
        let mut pins = 0u64;
        let mut hidden = 0u64;
        let mut in_col = 0u64;
        let mut tags = 0u64;
        let mut notes = 0u64;
        let mut with_art = 0u64;

        for g in games {
            *source_counts.entry(g.source).or_default() += 1;
            if !g.drive.is_empty() {
                drives.insert(g.drive.to_ascii_uppercase());
            }
            total_bytes = total_bytes.saturating_add(g.size_bytes);
            lib_playtime = lib_playtime.saturating_add(g.playtime_secs);
            max_game_secs = max_game_secs.max(g.playtime_secs);
            max_game_launches = max_game_launches.max(g.launch_count as u64);
            if g.favorite {
                favs += 1;
            }
            if g.pinned {
                pins += 1;
            }
            if g.hidden {
                hidden += 1;
            }
            if !g.collections.is_empty() {
                in_col += 1;
            }
            tags += g.tags.len() as u64;
            if !g.notes.trim().is_empty() {
                notes += 1;
            }
            if g.cover_path.is_some() || g.hero_path.is_some() {
                with_art += 1;
            }
        }

        let ext_unlocked: u64 = profile
            .external_achievements
            .iter()
            .map(|e| e.unlocked_count as u64)
            .sum();
        let ext_possible: u64 = profile
            .external_achievements
            .iter()
            .map(|e| e.total_count as u64)
            .sum();
        let lvl = level_from_xp(profile.xp).level;
        let builtin_cnt = profile.unlocked_achievements.len();
        let rewards = total_unlockable_rewards_earned(lvl, profile.best_streak, builtin_cnt);

        Self {
            total_games: games.len() as u64,
            total_playtime_secs: lib_playtime
                .saturating_add(profile.historical_playtime_secs)
                .saturating_add(profile.steam_uninstalled_playtime_secs),
            max_single_game_mins: max_game_secs / 60,
            max_single_game_launches: max_game_launches,
            total_launches: profile.total_launches,
            best_streak: profile.best_streak as u64,
            daily_game_opens: profile.daily_game_opens as u64,
            unique_sources: source_counts.len() as u64,
            source_counts,
            unique_drives: drives.len() as u64,
            library_size_gb: total_bytes / (1024 * 1024 * 1024),
            favorites: favs,
            pinned: pins,
            collections_total: config.collections.len() as u64,
            games_in_collections: in_col,
            tags_used: tags,
            notes_written: notes,
            hidden_games: hidden,
            themes_tried: profile.themes_tried.len() as u64,
            fonts_tried: profile.fonts_tried.len() as u64,
            cursors_tried: profile.cursors_tried.len() as u64,
            shaders_tried: profile.shaders_tried.len() as u64,
            particles_tried: profile.particles_tried.len() as u64,
            audio_profiles_tried: profile.audio_profiles_tried.len() as u64,
            saved_themes_count: saved_themes_count as u64,
            scans_completed: profile.total_scans as u64,
            immersive_entries: profile.total_immersive_entries as u64,
            palette_uses: profile.total_palette_uses as u64,
            info_views: profile.total_info_views as u64,
            art_backfilled: profile.total_art_backfilled as u64,
            games_with_art: with_art,
            shortcuts_created: profile.total_shortcuts_created as u64,
            cleanups_done: profile.total_cleanups as u64,
            gb_cleaned: profile.total_bytes_cleaned / (1024 * 1024 * 1024),
            weekend_launches: profile.weekend_launches as u64,
            night_owl_launches: profile.night_owl_launches as u64,
            early_bird_launches: profile.early_bird_launches as u64,
            level: lvl as u64,
            builtin_unlocked: builtin_cnt as u64,
            external_unlocked: ext_unlocked,
            external_possible: ext_possible,
            rewards_unlocked: rewards as u64,
        }
    }

    pub fn metric(&self, key: MetricKey) -> u64 {
        match key {
            MetricKey::TotalGames => self.total_games,
            MetricKey::TotalPlaytimeMins => self.total_playtime_secs / 60,
            MetricKey::MaxSingleGameMins => self.max_single_game_mins,
            MetricKey::MaxSingleGameLaunches => self.max_single_game_launches,
            MetricKey::TotalLaunches => self.total_launches,
            MetricKey::BestStreak => self.best_streak,
            MetricKey::DailyGameOpens => self.daily_game_opens,
            MetricKey::UniqueSources => self.unique_sources,
            MetricKey::SourceGames(src) => self.source_counts.get(&src).copied().unwrap_or(0),
            MetricKey::UniqueDrives => self.unique_drives,
            MetricKey::LibrarySizeGb => self.library_size_gb,
            MetricKey::Favorites => self.favorites,
            MetricKey::Pinned => self.pinned,
            MetricKey::CollectionsTotal => self.collections_total,
            MetricKey::GamesInCollections => self.games_in_collections,
            MetricKey::TagsUsed => self.tags_used,
            MetricKey::NotesWritten => self.notes_written,
            MetricKey::HiddenGames => self.hidden_games,
            MetricKey::ThemesTried => self.themes_tried,
            MetricKey::FontsTried => self.fonts_tried,
            MetricKey::CursorsTried => self.cursors_tried,
            MetricKey::ShadersTried => self.shaders_tried,
            MetricKey::ParticlesTried => self.particles_tried,
            MetricKey::AudioProfilesTried => self.audio_profiles_tried,
            MetricKey::SavedThemesCount => self.saved_themes_count,
            MetricKey::ScansCompleted => self.scans_completed,
            MetricKey::ImmersiveEntries => self.immersive_entries,
            MetricKey::PaletteUses => self.palette_uses,
            MetricKey::InfoViews => self.info_views,
            MetricKey::ArtBackfilled => self.art_backfilled,
            MetricKey::GamesWithArt => self.games_with_art,
            MetricKey::ShortcutsCreated => self.shortcuts_created,
            MetricKey::CleanupsDone => self.cleanups_done,
            MetricKey::GbCleaned => self.gb_cleaned,
            MetricKey::WeekendLaunches => self.weekend_launches,
            MetricKey::NightOwlLaunches => self.night_owl_launches,
            MetricKey::EarlyBirdLaunches => self.early_bird_launches,
            MetricKey::Level => self.level,
            MetricKey::BuiltinUnlocked => self.builtin_unlocked,
            MetricKey::ExternalUnlocked => self.external_unlocked,
            MetricKey::RewardsUnlocked => self.rewards_unlocked,
        }
    }

    pub fn badge_value(&self, badge_id: &str) -> u64 {
        match badge_id {
            "collector" => self.total_games,
            "chronometer" => self.total_playtime_secs / 3600,
            "streak_keeper" => self.best_streak,
            "unifier" => self.unique_sources,
            "curator" => {
                self.favorites
                    + self.pinned
                    + self.games_in_collections
                    + self.tags_used
                    + self.notes_written
            }
            "stylist" => {
                self.themes_tried
                    + self.fonts_tried
                    + self.cursors_tried
                    + self.shaders_tried
                    + self.particles_tried
                    + self.audio_profiles_tried
            }
            "completionist" => self.builtin_unlocked + self.external_unlocked,
            "explorer" => {
                self.scans_completed + self.info_views + self.immersive_entries + self.palette_uses
            }
            "cleaner" => self.cleanups_done,
            "archivist" => self.games_with_art + self.art_backfilled,
            _ => 0,
        }
    }

    pub fn badge_status(&self, def: &EvolvingBadgeDef) -> (BadgeTier, u64, u64, f32) {
        let val = self.badge_value(def.id);
        let tier = if val >= def.tiers[4] {
            BadgeTier::Obsidian
        } else if val >= def.tiers[3] {
            BadgeTier::Platinum
        } else if val >= def.tiers[2] {
            BadgeTier::Gold
        } else if val >= def.tiers[1] {
            BadgeTier::Silver
        } else if val >= def.tiers[0] {
            BadgeTier::Bronze
        } else {
            BadgeTier::Locked
        };
        let next_goal = match tier {
            BadgeTier::Locked => def.tiers[0],
            BadgeTier::Bronze => def.tiers[1],
            BadgeTier::Silver => def.tiers[2],
            BadgeTier::Gold => def.tiers[3],
            BadgeTier::Platinum => def.tiers[4],
            BadgeTier::Obsidian => def.tiers[4],
        };
        let prev_goal = match tier {
            BadgeTier::Locked => 0,
            BadgeTier::Bronze => def.tiers[0],
            BadgeTier::Silver => def.tiers[1],
            BadgeTier::Gold => def.tiers[2],
            BadgeTier::Platinum => def.tiers[3],
            BadgeTier::Obsidian => 0,
        };
        let prog = if tier == BadgeTier::Obsidian {
            1.0
        } else {
            let span = next_goal.saturating_sub(prev_goal).max(1) as f32;
            (val.saturating_sub(prev_goal) as f32 / span).clamp(0.0, 1.0)
        };
        (tier, val, next_goal, prog)
    }

    pub fn combined_counts(&self) -> (u64, u64) {
        let total_builtin = achievement_catalog().len() as u64;
        (
            self.builtin_unlocked + self.external_unlocked,
            total_builtin + self.external_possible,
        )
    }
}

#[derive(Default)]
pub struct EvalOutcome {
    pub newly_unlocked: Vec<(String, Rarity, u64)>,
    pub leveled_up_to: Option<u32>,
}

pub fn grant_xp(profile: &mut ProfileState, amount: u64, reason: impl Into<String>) -> Option<u32> {
    if amount == 0 {
        return None;
    }
    let before = level_from_xp(profile.xp).level;
    profile.xp = profile.xp.saturating_add(amount);
    let after = level_from_xp(profile.xp).level;
    profile.xp_feed.insert(
        0,
        XpEvent {
            reason: reason.into(),
            amount,
            epoch: now_epoch(),
        },
    );
    profile.xp_feed.truncate(40);
    (after > before).then_some(after)
}

pub fn evaluate_achievements(
    profile: &mut ProfileState,
    games: &[GameEntry],
    config: &AppConfig,
    saved_themes_count: usize,
) -> EvalOutcome {
    let mut outcome = EvalOutcome::default();
    let catalog = achievement_catalog();
    // Run up to 2 passes so Meta achievements (Level / BuiltinUnlocked / RewardsUnlocked) cascade immediately.
    for _ in 0..2 {
        let snap = EvalSnapshot::build(profile, games, config, saved_themes_count);
        let mut unlocked_this_pass = false;
        let now = now_epoch();
        for def in catalog {
            if profile.unlocked_achievements.contains_key(&def.id) {
                continue;
            }
            if snap.metric(def.metric) >= def.target {
                profile.unlocked_achievements.insert(def.id.clone(), now);
                if let Some(lv) = grant_xp(
                    profile,
                    def.xp_reward,
                    format!("Achievement: {}", def.title),
                ) {
                    outcome.leveled_up_to = Some(outcome.leveled_up_to.map_or(lv, |p| p.max(lv)));
                }
                outcome
                    .newly_unlocked
                    .push((def.title.clone(), def.rarity, def.xp_reward));
                unlocked_this_pass = true;
            }
        }
        if !unlocked_this_pass {
            break;
        }
    }
    outcome
}

pub fn push_unique_tracked(list: &mut Vec<String>, value: &str) -> bool {
    let v = value.trim();
    if v.is_empty() || list.iter().any(|item| item.eq_ignore_ascii_case(v)) {
        return false;
    }
    list.push(v.to_string());
    true
}

// ---------------- LOCAL DATE & STREAK HELPERS ----------------

#[derive(Debug, Clone, Copy)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub weekday: u32, // 0 = Sun .. 6 = Sat
    pub hour: u32,
}

impl LocalDateTime {
    pub fn ymd(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

pub fn local_now() -> LocalDateTime {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTimeWin {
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
            fn GetLocalTime(lp: *mut SystemTimeWin);
        }
        let mut st = SystemTimeWin {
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
        LocalDateTime {
            year: st.year as i32,
            month: st.month as u32,
            day: st.day as u32,
            weekday: st.day_of_week as u32,
            hour: st.hour as u32,
        }
    }
    #[cfg(not(windows))]
    {
        LocalDateTime {
            year: 2026,
            month: 1,
            day: 1,
            weekday: 4,
            hour: 12,
        }
    }
}

/// Convert Gregorian date to civil day number (Howard Hinnant's algorithm) for exact streak deltas.
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let d = d as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn parse_ymd(s: &str) -> Option<(i32, u32, u32)> {
    let mut parts = s.split('-');
    let y = parts.next()?.parse().ok()?;
    let m = parts.next()?.parse().ok()?;
    let d = parts.next()?.parse().ok()?;
    Some((y, m, d))
}

pub fn day_delta(prev_ymd: &str, today_ymd: &str) -> Option<i64> {
    let (py, pm, pd) = parse_ymd(prev_ymd)?;
    let (ty, tm, td) = parse_ymd(today_ymd)?;
    Some(days_from_civil(ty, tm, td) - days_from_civil(py, pm, pd))
}

/// Returns `(xp_awarded, new_streak, streak_incremented)`.
pub fn record_daily_login(profile: &mut ProfileState, today_ymd: &str) -> (u64, u32, bool) {
    if profile.last_login_day == today_ymd {
        return (0, profile.daily_streak, false);
    }
    let delta = day_delta(&profile.last_login_day, today_ymd);
    let streak_inc = match delta {
        Some(1) => {
            profile.daily_streak = profile.daily_streak.saturating_add(1);
            true
        }
        Some(d) if d <= 0 => return (0, profile.daily_streak, false),
        _ => {
            profile.daily_streak = 1;
            false
        }
    };
    profile.best_streak = profile.best_streak.max(profile.daily_streak);
    profile.last_login_day = today_ymd.to_string();
    let bonus = (profile.daily_streak.min(14) as u64) * 10;
    let total_xp = 35 + bonus;
    grant_xp(
        profile,
        total_xp,
        format!("Daily check-in (Streak {}d)", profile.daily_streak),
    );
    (total_xp, profile.daily_streak, streak_inc)
}

/// Award daily game opening bonus + launch XP + timing counters.
pub fn record_game_launch(profile: &mut ProfileState, game_title: &str) -> Option<u32> {
    let dt = local_now();
    let today = dt.ymd();
    profile.total_launches = profile.total_launches.saturating_add(1);
    if dt.weekday == 0 || dt.weekday == 6 {
        profile.weekend_launches = profile.weekend_launches.saturating_add(1);
    }
    if dt.hour < 5 {
        profile.night_owl_launches = profile.night_owl_launches.saturating_add(1);
    } else if dt.hour < 8 {
        profile.early_bird_launches = profile.early_bird_launches.saturating_add(1);
    }

    let mut lv = grant_xp(profile, 25, format!("Launched {game_title}"));
    // Count at least 1 minute of activity on today's heatmap when a game is opened
    let entry = profile.daily_play_mins.entry(today.clone()).or_insert(0);
    if *entry == 0 {
        *entry = 1;
    }
    if profile.last_game_open_day != today {
        profile.last_game_open_day = today;
        profile.daily_game_opens = profile.daily_game_opens.saturating_add(1);
        let mult_bonus = (profile.daily_streak.min(10) as u64) * 5;
        if let Some(l2) = grant_xp(profile, 50 + mult_bonus, "Daily game open bonus") {
            lv = Some(lv.map_or(l2, |p| p.max(l2)));
        }
    }
    lv
}

/// Record a completed game play session into the 365-day heatmap and recent sessions timeline.
pub fn record_play_session(
    profile: &mut ProfileState,
    game_title: &str,
    started_epoch: u64,
    duration_secs: u64,
    xp_earned: u64,
) {
    let dt = local_now();
    let today = dt.ymd();
    let mins = ((duration_secs + 30) / 60).max(1) as u32;
    let entry = profile.daily_play_mins.entry(today.clone()).or_insert(0);
    *entry = entry.saturating_add(mins);

    profile.recent_sessions.insert(
        0,
        PlaySessionRecord {
            game_title: game_title.to_string(),
            day_ymd: today,
            started_epoch,
            duration_secs,
            xp_earned,
        },
    );
    if profile.recent_sessions.len() > 60 {
        profile.recent_sessions.truncate(60);
    }
}

/// Return the last `days` calendar days (oldest to newest) in LOCAL time as `(YYYY-MM-DD, minutes_played)`.
pub fn recent_days_heatmap(profile: &ProfileState, days: usize) -> Vec<(String, u32)> {
    let dt = local_now();
    let today_day = days_from_civil(dt.year, dt.month, dt.day);
    let mut out = Vec::with_capacity(days);
    for offset in (0..days).rev() {
        let day_num = today_day - offset as i64;
        let ymd = civil_day_to_ymd(day_num);
        let mins = profile.daily_play_mins.get(&ymd).copied().unwrap_or(0);
        out.push((ymd, mins));
    }
    out
}

fn civil_day_to_ymd(day_num: i64) -> String {
    let z = day_num + 719_468;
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

/// Render a sleek Obsidian-Minimal shareable PNG Profile Card using pure Rust `image::RgbaImage`.
pub fn export_profile_card_png(
    out_path: &std::path::Path,
    profile: &ProfileState,
    snap: &EvalSnapshot,
    games: &[GameEntry],
    accent: [u8; 3],
    accent2: [u8; 3],
) -> Result<(), String> {
    let (w, h) = (960u32, 520u32);
    let mut img = image::RgbaImage::new(w, h);

    // Obsidian gradient backdrop + subtle accent glow
    for y in 0..h {
        let ty = y as f32 / h as f32;
        for x in 0..w {
            let tx = x as f32 / w as f32;
            let dx = tx - 0.16;
            let dy = ty - 0.18;
            let glow = (1.0 - (dx * dx + dy * dy).sqrt() * 1.45).clamp(0.0, 1.0);
            let r = (10.0 + ty * 6.0 + glow * accent[0] as f32 * 0.22).min(255.0) as u8;
            let g = (11.0 + ty * 6.0 + glow * accent[1] as f32 * 0.22).min(255.0) as u8;
            let b = (15.0 + ty * 8.0 + glow * accent[2] as f32 * 0.22).min(255.0) as u8;
            img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }

    // Top accent bar & outer border
    fill_rect(&mut img, 0, 0, w, 5, [accent[0], accent[1], accent[2], 255]);
    stroke_rect(
        &mut img,
        16,
        16,
        w - 32,
        h - 32,
        [accent[0], accent[1], accent[2], 120],
    );

    // Header: Username, Title, Level badge
    let lvl = level_from_xp(profile.xp);
    let (comb_un, comb_tot) = snap.combined_counts();
    draw_text(
        &mut img,
        40,
        42,
        &format!("OLAUNCHER PROFILE  //  LV.{}", lvl.level),
        2,
        accent,
    );
    draw_text(
        &mut img,
        40,
        74,
        &profile.username.to_uppercase(),
        4,
        [242, 245, 250],
    );
    draw_text(
        &mut img,
        40,
        114,
        &profile.equipped_title,
        2,
        [164, 174, 190],
    );

    // XP progress bar
    let bar_x = 40;
    let bar_y = 144;
    let bar_w = 560;
    fill_rect(&mut img, bar_x, bar_y, bar_w, 12, [28, 32, 42, 255]);
    let fill_w = ((bar_w as f32) * lvl.progress.clamp(0.0, 1.0)) as u32;
    fill_rect(
        &mut img,
        bar_x,
        bar_y,
        fill_w.max(4),
        12,
        [accent[0], accent[1], accent[2], 255],
    );
    draw_text(
        &mut img,
        bar_x + bar_w + 16,
        bar_y - 2,
        &format!("{} XP", profile.xp),
        2,
        accent2,
    );

    // 4 KPI tiles
    let kpis = [
        (
            "PLAYTIME",
            format!("{:.1} HRS", snap.total_playtime_secs as f64 / 3600.0),
            accent,
        ),
        ("ACHIEVEMENTS", format!("{comb_un}/{comb_tot}"), accent2),
        (
            "STREAK",
            format!("{} DAYS", profile.daily_streak),
            [246, 198, 86],
        ),
        (
            "LIBRARY",
            format!(
                "{} {}",
                games.len(),
                if games.len() == 1 { "GAME" } else { "GAMES" }
            ),
            [86, 236, 158],
        ),
    ];
    for (i, (lbl, val, col)) in kpis.iter().enumerate() {
        let kx = 40 + (i as u32) * 224;
        let ky = 178;
        fill_rect(&mut img, kx, ky, 210, 74, [18, 21, 29, 255]);
        stroke_rect(&mut img, kx, ky, 210, 74, [col[0], col[1], col[2], 140]);
        draw_text(&mut img, kx + 14, ky + 14, lbl, 1, *col);
        draw_text(&mut img, kx + 14, ky + 36, val, 2, [242, 245, 250]);
    }

    // Top Games (left column)
    draw_text(&mut img, 40, 276, "TOP PLAYED GAMES", 2, accent);
    let mut top_games: Vec<&GameEntry> = games.iter().filter(|g| !g.hidden).collect();
    top_games.sort_by_key(|a| std::cmp::Reverse(a.playtime_secs));
    for (i, g) in top_games.iter().take(5).enumerate() {
        let gy = 308 + (i as u32) * 34;
        let title_cut: String = g.title.chars().take(28).collect();
        draw_text(
            &mut img,
            40,
            gy,
            &format!("{}. {}", i + 1, title_cut),
            2,
            [230, 234, 242],
        );
        draw_text(&mut img, 410, gy, &g.format_playtime(), 2, [164, 174, 190]);
    }

    // Top Badges (right column)
    draw_text(&mut img, 540, 276, "EVOLVING BADGES", 2, accent2);
    let mut badges: Vec<(&EvolvingBadgeDef, BadgeTier, u64)> = EVOLVING_BADGES
        .iter()
        .map(|def| {
            let (tier, val, _, _) = snap.badge_status(def);
            (def, tier, val)
        })
        .collect();
    badges.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)));
    for (i, (def, tier, _)) in badges.iter().take(5).enumerate() {
        let by = 308 + (i as u32) * 34;
        let bc = tier.color_rgb();
        fill_rect(
            &mut img,
            540,
            by - 2,
            54,
            22,
            [bc[0] / 4, bc[1] / 4, bc[2] / 4, 255],
        );
        stroke_rect(&mut img, 540, by - 2, 54, 22, [bc[0], bc[1], bc[2], 200]);
        draw_text(&mut img, 548, by + 2, def.short_glyph, 2, bc);
        draw_text(&mut img, 606, by + 2, def.name, 2, [230, 234, 242]);
        draw_text(&mut img, 790, by + 2, tier.label(), 2, bc);
    }

    draw_text(
        &mut img,
        40,
        486,
        "GENERATED BY OLAUNCHER  -  PURE RUST UNIFIED LAUNCHER",
        1,
        [110, 118, 134],
    );

    img.save_with_format(out_path, image::ImageFormat::Png)
        .map_err(|e| format!("Failed saving profile card PNG: {e}"))
}

fn fill_rect(img: &mut image::RgbaImage, x: u32, y: u32, w: u32, h: u32, col: [u8; 4]) {
    let (iw, ih) = img.dimensions();
    let a = col[3] as f32 / 255.0;
    let inv = 1.0 - a;
    for yy in y..(y + h).min(ih) {
        for xx in x..(x + w).min(iw) {
            if col[3] == 255 {
                img.put_pixel(xx, yy, image::Rgba(col));
            } else {
                let dst = img.get_pixel(xx, yy).0;
                let r = (col[0] as f32 * a + dst[0] as f32 * inv).round() as u8;
                let g = (col[1] as f32 * a + dst[1] as f32 * inv).round() as u8;
                let b = (col[2] as f32 * a + dst[2] as f32 * inv).round() as u8;
                img.put_pixel(xx, yy, image::Rgba([r, g, b, 255]));
            }
        }
    }
}

fn stroke_rect(img: &mut image::RgbaImage, x: u32, y: u32, w: u32, h: u32, col: [u8; 4]) {
    fill_rect(img, x, y, w, 1, col);
    fill_rect(img, x, y + h.saturating_sub(1), w, 1, col);
    fill_rect(img, x, y, 1, h, col);
    fill_rect(img, x + w.saturating_sub(1), y, 1, h, col);
}

fn draw_text(img: &mut image::RgbaImage, x: u32, y: u32, text: &str, scale: u32, rgb: [u8; 3]) {
    let mut cx = x;
    let (iw, ih) = img.dimensions();
    for ch in text.chars() {
        let glyph = glyph_5x7(ch.to_ascii_uppercase());
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = cx + (col as u32) * scale + sx;
                            let py = y + (row as u32) * scale + sy;
                            if px < iw && py < ih {
                                img.put_pixel(px, py, image::Rgba([rgb[0], rgb[1], rgb[2], 255]));
                            }
                        }
                    }
                }
            }
        }
        cx += 6 * scale;
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}
