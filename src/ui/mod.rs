pub mod app_settings_view;
pub mod blender_assets;
pub mod cleanup_modal;
pub mod components;
pub mod detail_drawer;
pub mod dialogs;
pub mod drive_radar_view;
pub mod game_info_modal;
pub mod immersive_view;
pub mod library_view;
pub mod overlay_view;
pub mod overlays;
pub mod profile_view;
pub mod rewind_view;
pub mod roulette_view;
pub mod settings_view;
pub mod update_modal;

use crate::achievements_sync::{SyncOutput, sync_external_achievements};
use crate::artwork::ArtManager;
use crate::audio::{AudioEngine, UiSound};
use crate::backfill::{BackfillJob, BackfillMsg, BackfillProgress, start_backfill_job};
use crate::captures::{detect_auto_variants, find_game_captures};
use crate::cleanup::{
    CleanupExecResult, CleanupScanResult, execute_cleanup, run_official_uninstaller,
    scan_game_leftovers,
};
use crate::config_lab::{
    ConfigFormat, DiscoveredConfig, IniEntry, discover_game_configs, parse_ini_entries,
    patch_ini_lines, read_safe_config_text, rollback_config_backup, simple_line_diff,
    write_config_with_backup,
};
use crate::journal::SessionJournal;
use crate::fx::backdrop::{BackdropParams, init_backdrop_pipeline, paint_backdrop};
use crate::fx::cursor::CustomCursor;
use crate::fx::particles::ParticleSystem;
use crate::game_info::{
    CachedGameInfo, GameInfoCache, HardwareProfile, fetch_game_info_for_language,
};
use crate::input::{GamepadInput, NavEvent};
use crate::launcher::{ActiveProcess, create_desktop_shortcut, launch_game, open_install_folder};
use crate::models::{
    AppConfig, DriveInfo, GameSource, LaunchAction, LaunchVariant, LibraryData,
    LibraryViewTab, QualityMode, ScanProgress, SortMode, StartupView, ThemeConfig,
};
use crate::overlay::{
    OverlayController, OverlayShared, OverlayTarget, OverlayTips, download_presentmon,
    fetch_overlay_tips, fetch_overlay_tips_offline, probe_overlay_hardware,
};
use crate::progression::{
    AchCategory, EvalSnapshot, ProfileState, evaluate_achievements, export_profile_card_png,
    grant_xp, level_from_xp, local_now, push_unique_tracked, record_daily_login,
    record_game_launch, record_play_session,
};
use crate::relocate::{
    DriveRadarSnapshot, RelocateProgress, apply_relocate_to_game, build_drive_radar,
    start_relocate_job,
};
use crate::save_vault::{
    AUTO_SNAPSHOT_FLUSH_DELAY_SECS, GameVaultManifest, create_snapshot, load_manifest,
    restore_snapshot, total_vault_bytes, verify_snapshot,
};
use crate::smart_collections::{
    CompletionStatus, MAX_RULES_PER_PLAYLIST, PlaylistRule, SmartPlaylist,
    evaluate_playlist_counts, prune_play_next_queue,
};
use crate::scanner::{ScanOutput, drives::enumerate_drives, run_full_scan};
use crate::storage::{StoragePaths, now_epoch, process_memory_mb};
use crate::theme::{
    apply_preset_bundle, apply_theme_to_ctx, find_preset_by_name, install_fonts_with_selection,
    mix_rgb, rgb, rgba,
};
use crate::tray::{TrayCommand, TrayController, TrayQuickGame, trim_working_set};
use crate::ui::app_settings_view::{
    AppSettingsActions, AppSettingsInput, AppSettingsTab, AppSettingsUiState,
    render_app_settings_view,
};
use crate::ui::blender_assets::BlenderAssets;
use crate::ui::cleanup_modal::{CleanupModalState, render_cleanup_modal};
use crate::ui::components::{
    IconKind, body_font, icon_button, mono_font, paint_icon, pill_button, semi_font,
};
use crate::ui::detail_drawer::render_detail_drawer;
use crate::ui::dialogs::{
    AddCollectionDraft, AddGameDraft, render_add_collection_modal, render_add_game_modal,
    render_scan_progress_pill,
};
use crate::ui::drive_radar_view::{DriveRadarAction, render_drive_radar_view};
use crate::ui::game_info_modal::render_game_info_modal;
use crate::ui::immersive_view::render_immersive_view;
use crate::ui::library_view::{
    LibraryActions, QuickFilter, SidebarStats, render_library_main, render_sidebar,
};
use crate::ui::overlay_view::{
    OverlayActions, OverlaySubTab, OverlayViewInput, render_overlay_view,
};
use crate::ui::overlays::{
    PaletteAction as OverlayPaletteAction, PaletteTab,
    render_command_palette as render_overlay_palette,
};
use crate::ui::roulette_view::{
    WheelRouletteAction, WheelRouletteState, render_wheel_roulette_modal,
};
use crate::ui::profile_view::{AchFilterStatus, ProfileTab, render_profile_view};
use crate::ui::settings_view::{SettingsTab, UpdateUiState, render_settings_view};
use crate::ui::update_modal::{UpdateModalAction, render_update_modal};
use crate::updater::{UPDATE_INTERVAL_SECS, UpdateEvent, UpdatePhase};
use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePage {
    Library,
    DriveRadar,
    Profile,
    Overlay,
    Settings,
    AppSettings,
}

struct Toast {
    text: String,
    is_error: bool,
    expires: Instant,
}

const URI_DISCOVERY_SECS: u64 = 90;

type DetailAsyncResult = (String, Vec<LaunchVariant>, Vec<PathBuf>);

pub struct OLauncherApp {
    storage: StoragePaths,
    config: AppConfig,
    library: LibraryData,
    profile: ProfileState,
    drives: Vec<DriveInfo>,
    hw_profile: HardwareProfile,
    active_gpu_label: String,
    page: ActivePage,
    settings_tab: SettingsTab,
    app_settings_tab: AppSettingsTab,
    app_settings_ui: AppSettingsUiState,
    profile_tab: ProfileTab,
    ach_search: String,
    ach_status: AchFilterStatus,
    ach_cat: Option<AchCategory>,
    ach_page: usize,
    immersive_mode: bool,
    immersive_focus: usize,
    immersive_scroll: f32,
    quick_menu_open: bool,

    active_tab: LibraryViewTab,
    quick_filter: QuickFilter,
    search_query: String,
    search_focus_req: bool,
    selected_game_id: Option<String>,
    detail_open_id: Option<String>,
    detail_tags_game_id: Option<String>,
    detail_tags_draft: String,
    detail_confirm_delete: bool,
    detail_cached_id: Option<String>,
    detail_auto_variants: Vec<LaunchVariant>,
    detail_captures: Vec<PathBuf>,
    detail_async_rx: Option<Receiver<DetailAsyncResult>>,
    detail_manifest: GameVaultManifest,
    last_hovered_id: Option<String>,

    // System Tray, True Sleep Mode & Global Hotkey
    tray: TrayController,
    hidden_to_tray: bool,
    background_hide_frames: u8,
    allow_real_quit: bool,
    sleeping_low_ram: bool,

    // Roulette & Drive Radar Relocation
    roulette: WheelRouletteState,
    blender: BlenderAssets,
    relocate_rx: Option<Receiver<RelocateProgress>>,
    relocate_progress: Option<RelocateProgress>,
    relocate_targets: HashMap<String, String>,

    // ? Game Info modal & cache
    info_open_id: Option<String>,
    info_cache: GameInfoCache,
    info_cache_dirty: bool,
    info_loading_ids: HashSet<String>,
    info_tx: Sender<CachedGameInfo>,
    info_rx: Receiver<CachedGameInfo>,

    // Revo-style Cleanup modal
    cleanup_state: CleanupModalState,
    cleanup_scan_rx: Option<Receiver<CleanupScanResult>>,
    cleanup_exec_rx: Option<Receiver<CleanupExecResult>>,

    // Art Backfill
    backfill_job: Option<BackfillJob>,
    backfill_progress: Option<BackfillProgress>,
    backfill_attempted: HashSet<String>,

    // External Achievements Sync
    ach_sync_rx: Option<Receiver<SyncOutput>>,

    palette_open: bool,
    palette_selected_idx: usize,
    palette_query: String,
    add_game_draft: AddGameDraft,
    add_col_draft: AddCollectionDraft,
    custom_theme_name: String,

    saved_themes: Vec<(String, ThemeConfig)>,
    cached_art_bytes: u64,

    art: ArtManager,
    audio: AudioEngine,
    gamepad: GamepadInput,
    particles: ParticleSystem,
    cursor: CustomCursor,
    shader_ready: bool,

    start_time: Instant,
    last_frame: Instant,
    last_mem_poll: Instant,
    cached_ram_mb: f64,
    hero_tint_current: [f32; 3],
    hero_tint_blend: f32,

    scan_prog_rx: Option<Receiver<ScanProgress>>,
    scan_done_rx: Option<Receiver<ScanOutput>>,
    scan_progress: Option<ScanProgress>,
    shortcut_tx: Sender<Result<String, String>>,
    shortcut_rx: Receiver<Result<String, String>>,
    running_procs: Vec<ActiveProcess>,
    running_ids: HashSet<String>,
    toasts: Vec<Toast>,

    // Beta in-game overlay
    overlay_controller: OverlayController,
    overlay_shared: Arc<Mutex<OverlayShared>>,
    overlay_game_id: Option<String>,
    overlay_tab: OverlaySubTab,
    overlay_game_search: String,
    cached_overlay_games: Vec<usize>,
    cached_overlay_games_key: (u64, usize, Option<String>),
    overlay_tips: HashMap<String, OverlayTips>,
    overlay_tips_loading: HashSet<String>,
    overlay_tips_tx: Sender<OverlayTips>,
    overlay_tips_rx: Receiver<OverlayTips>,
    overlay_tips_attempt: HashMap<String, Instant>,
    overlay_pm_tx: Sender<Result<(String, String), String>>,
    overlay_pm_rx: Receiver<Result<(String, String), String>>,
    overlay_pm_downloading: bool,
    overlay_pm_hint: String,

    // Self-update check, download and restart helper
    update_tx: Sender<UpdateEvent>,
    update_rx: Receiver<UpdateEvent>,
    update_phase: UpdatePhase,
    update_modal_open: bool,
    update_manual_check: bool,

    config_dirty: bool,
    library_dirty: bool,
    profile_dirty: bool,
    journal_dirty: bool,
    theme_dirty: bool,
    font_dirty: bool,
    library_version: u64,
    profile_version: u64,
    sp_version: u64,
    cached_filter_key: (u64, u64, LibraryViewTab, QuickFilter, SortMode, String, bool),
    cached_filtered: Vec<usize>,
    cached_stats_version: u64,
    cached_stats: SidebarStats,
    cached_sp_key: (u64, u64),
    cached_sp_counts: Vec<(String, usize)>,
    cached_radar_key: (u64, usize),
    cached_radar: DriveRadarSnapshot,
    cached_snapshot_key: (u64, u64, usize),
    cached_snapshot: EvalSnapshot,
    journal: SessionJournal,
    cached_vault_bytes: u64,
    pending_auto_vaults: Vec<(String, Instant)>,
    vault_op_rx: Option<Receiver<Result<String, String>>>,
    sp_builder_open: bool,
    sp_builder_name: String,
    sp_builder_rules: Vec<PlaylistRule>,
    sp_builder_rule_kind: usize,
    sp_builder_rule_num: f32,
    sp_builder_rule_text: String,
    sp_builder_rule_source: GameSource,
    sp_builder_rule_status: CompletionStatus,
    config_lab_open: bool,
    config_lab_game_title: String,
    config_lab_rx: Option<Receiver<Vec<DiscoveredConfig>>>,
    config_lab_files: Vec<DiscoveredConfig>,
    config_lab_selected: Option<usize>,
    config_lab_orig_text: String,
    config_lab_raw_draft: String,
    config_lab_ini_entries: Vec<IniEntry>,
    config_lab_ini_drafts: Vec<(usize, String)>,
    config_lab_error: Option<String>,
    last_save: Instant,
    last_save_err_toast: Option<Instant>,
    last_window_size: Vec2,
}

impl OLauncherApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cli_immersive: bool,
        cli_settings: bool,
        cli_profile: bool,
        cli_updated: bool,
        cli_overlay: bool,
        cli_background: bool,
    ) -> Self {
        migrate_autostart_to_background();
        let storage = StoragePaths::resolve();
        crate::orchestrator::recover_power_plan_on_startup(&storage.root);
        let config = storage.load_config();
        let library = storage.load_library();
        let mut profile = storage.load_profile();
        let journal = SessionJournal::load(&storage.root.join("sessions.json"));
        let cached_vault_bytes = total_vault_bytes(&storage.root);
        let info_cache = GameInfoCache::load(&storage.game_info_cache_file);
        install_fonts_with_selection(&cc.egui_ctx, &config.font_id);

        let (active_gpu_label, gpu_name_only) = if let Some(rs) = cc.wgpu_render_state.as_ref() {
            let info = rs.adapter.get_info();
            let backend = format!("{:?}", info.backend);
            (format!("{} ({backend})", info.name), info.name)
        } else {
            ("Software Fallback".to_string(), "Software".to_string())
        };
        let hw_profile = HardwareProfile::probe(&gpu_name_only);

        // Beta overlay HUD thread (Win32 layered window) with shared state.
        let overlay_hw = probe_overlay_hardware(&hw_profile);
        let overlay_shared = Arc::new(Mutex::new(OverlayShared {
            config: config.overlay.clone(),
            accent: config.theme.accent,
            accent_secondary: config.theme.accent_secondary,
            bg: config.theme.bg,
            text: config.theme.text,
            muted: config.theme.text_muted,
            hardware: overlay_hw,
            ..Default::default()
        }));
        let overlay_controller =
            OverlayController::start(overlay_shared.clone(), storage.root.join("tools"));
        let (overlay_tips_tx, overlay_tips_rx) = unbounded();
        let (overlay_pm_tx, overlay_pm_rx) = unbounded();

        let drives = enumerate_drives();
        let saved_themes = storage.list_custom_themes();
        let cached_art_bytes = storage.art_cache_size_bytes();
        let shader_ready = init_backdrop_pipeline(cc);
        apply_theme_to_ctx(&cc.egui_ctx, &config.theme);

        let art = ArtManager::new(storage.art_cache_dir.clone());
        let audio = AudioEngine::new();
        let gamepad = GamepadInput::new();
        let (shortcut_tx, shortcut_rx) = unbounded();
        let (info_tx, info_rx) = unbounded();
        let (update_tx, update_rx) = unbounded();
        crate::updater::cleanup_stale_updater_files();

        let startup_tab = match config.startup_view {
            StartupView::Favorites => LibraryViewTab::Favorites,
            StartupView::Pinned => LibraryViewTab::Pinned,
            StartupView::Recent => LibraryViewTab::Recent,
            _ => LibraryViewTab::All,
        };
        let start_in_imm = config.start_in_immersive
            || config.startup_view == StartupView::Immersive
            || cli_immersive;
        let auto_scan = library.games.is_empty() && config.scanner.auto_scan_on_first_run;
        let init_win = Vec2::new(config.window_width, config.window_height);
        let bg_init = [
            config.theme.accent[0] as f32,
            config.theme.accent[1] as f32,
            config.theme.accent[2] as f32,
        ];

        // Daily check-in + streak calculation
        let today = local_now().ymd();
        let (streak_xp, cur_streak, streak_inc) = record_daily_login(&mut profile, &today);
        let init_snapshot =
            EvalSnapshot::build(&profile, &library.games, &config, saved_themes.len());
        let tray = TrayController::start(
            config.global_hotkey_enabled,
            &config.summon_hotkey,
            Some(cc.egui_ctx.clone()));

        let mut app = Self {
            storage,
            config,
            library,
            profile,
            drives,
            hw_profile,
            active_gpu_label,
            page: if cli_overlay {
                ActivePage::Overlay
            } else if cli_profile {
                ActivePage::Profile
            } else if cli_settings {
                ActivePage::Settings
            } else {
                ActivePage::Library
            },
            settings_tab: SettingsTab::Theme,
            app_settings_tab: AppSettingsTab::UpdatesAbout,
            app_settings_ui: AppSettingsUiState::default(),
            profile_tab: ProfileTab::Overview,
            ach_search: String::new(),
            ach_status: AchFilterStatus::All,
            ach_cat: None,
            ach_page: 0,
            immersive_mode: start_in_imm,
            immersive_focus: 0,
            immersive_scroll: 0.0,
            quick_menu_open: false,

            active_tab: startup_tab,
            quick_filter: QuickFilter::All,
            search_query: String::new(),
            search_focus_req: false,
            selected_game_id: None,
            detail_open_id: None,
            detail_tags_game_id: None,
            detail_tags_draft: String::new(),
            detail_confirm_delete: false,
            detail_cached_id: None,
            detail_auto_variants: Vec::new(),
            detail_captures: Vec::new(),
            detail_async_rx: None,
            detail_manifest: GameVaultManifest::default(),
            last_hovered_id: None,

            tray,
            hidden_to_tray: cli_background,
            background_hide_frames: if cli_background { 4 } else { 0 },
            allow_real_quit: false,
            sleeping_low_ram: false,

            roulette: WheelRouletteState::default(),
            blender: BlenderAssets::default(),
            relocate_rx: None,
            relocate_progress: None,
            relocate_targets: HashMap::new(),

            info_open_id: None,
            info_cache,
            info_cache_dirty: false,
            info_loading_ids: HashSet::new(),
            info_tx,
            info_rx,

            cleanup_state: CleanupModalState::default(),
            cleanup_scan_rx: None,
            cleanup_exec_rx: None,

            backfill_job: None,
            backfill_progress: None,
            backfill_attempted: HashSet::new(),
            ach_sync_rx: None,

            palette_open: false,
            palette_selected_idx: 0,
            palette_query: String::new(),
            add_game_draft: AddGameDraft::default(),
            add_col_draft: AddCollectionDraft::default(),
            custom_theme_name: String::new(),

            saved_themes,
            cached_art_bytes,

            art,
            audio,
            gamepad,
            particles: ParticleSystem::new(),
            cursor: CustomCursor::new(),
            shader_ready,

            start_time: Instant::now(),
            last_frame: Instant::now(),
            last_mem_poll: Instant::now() - Duration::from_secs(10),
            cached_ram_mb: process_memory_mb(),
            hero_tint_current: bg_init,
            hero_tint_blend: 0.0,

            scan_prog_rx: None,
            scan_done_rx: None,
            scan_progress: None,
            shortcut_tx,
            shortcut_rx,
            running_procs: Vec::new(),
            running_ids: HashSet::new(),
            toasts: Vec::new(),
            overlay_controller,
            overlay_shared,
            overlay_game_id: None,
            overlay_tab: OverlaySubTab::QuickSetup,
            overlay_game_search: String::new(),
            cached_overlay_games: Vec::new(),
            cached_overlay_games_key: (0, 0, None),
            overlay_tips: HashMap::new(),
            overlay_tips_loading: HashSet::new(),
            overlay_tips_tx,
            overlay_tips_rx,
            overlay_tips_attempt: HashMap::new(),
            overlay_pm_tx,
            overlay_pm_rx,
            overlay_pm_downloading: false,
            overlay_pm_hint: String::new(),
            update_tx,
            update_rx,
            update_phase: UpdatePhase::Idle,
            update_modal_open: false,
            update_manual_check: false,
            config_dirty: false,
            library_dirty: false,
            profile_dirty: streak_xp > 0,
            journal_dirty: false,
            theme_dirty: false,
            font_dirty: false,
            library_version: 1,
            profile_version: 1,
            sp_version: 1,
            cached_filter_key: (
                0,
                0,
                LibraryViewTab::All,
                QuickFilter::All,
                SortMode::TitleAsc,
                String::new(),
                true,
            ),
            cached_filtered: Vec::new(),
            cached_stats_version: 0,
            cached_stats: SidebarStats::default(),
            cached_sp_key: (0, 0),
            cached_sp_counts: Vec::new(),
            cached_radar_key: (0, 0),
            cached_radar: DriveRadarSnapshot {
                drives: Vec::new(),
                dust_collectors: Vec::new(),
                total_tracked_bytes: 0,
                dust_reclaimable_bytes: 0,
            },
            cached_snapshot_key: (1, 1, 0),
            cached_snapshot: init_snapshot,
            journal,
            cached_vault_bytes,
            pending_auto_vaults: Vec::new(),
            vault_op_rx: None,
            sp_builder_open: false,
            sp_builder_name: String::new(),
            sp_builder_rules: Vec::new(),
            sp_builder_rule_kind: 0,
            sp_builder_rule_num: 10.0,
            sp_builder_rule_text: String::new(),
            sp_builder_rule_source: GameSource::Steam,
            sp_builder_rule_status: CompletionStatus::Playing,
            config_lab_open: false,
            config_lab_game_title: String::new(),
            config_lab_rx: None,
            config_lab_files: Vec::new(),
            config_lab_selected: None,
            config_lab_orig_text: String::new(),
            config_lab_raw_draft: String::new(),
            config_lab_ini_entries: Vec::new(),
            config_lab_ini_drafts: Vec::new(),
            config_lab_error: None,
            last_save: Instant::now(),
            last_save_err_toast: None,
            last_window_size: init_win,
        };

        if streak_xp > 0 {
            app.audio.play(UiSound::Streak, &app.config.audio);
            if streak_inc {
                app.toast(format!(
                    "Daily Streak: {cur_streak} days! (+{streak_xp} XP)"
                ));
            } else {
                app.toast(format!("Daily check-in complete (+{streak_xp} XP)"));
            }
        }
        app.check_progression();
        if cli_updated {
            app.toast(format!(
                "OLauncher updated to v{}.",
                crate::updater::Version::current()
            ));
        }
        app.maybe_auto_check_updates();

        if auto_scan {
            app.start_scan();
        } else if app.config.auto_backfill_art {
            app.start_backfill_quiet();
        }
        // Automatically sync Steam playtime & achievements on startup if configured and stale (> 6h) or empty
        let has_steam_key = !app.config.steam_web_api_key.trim().is_empty();
        let sync_stale = app.profile.last_sync_epoch == 0
            || app.profile.external_achievements.is_empty()
            || now_epoch().saturating_sub(app.profile.last_sync_epoch) > 6 * 3600;
        if has_steam_key && sync_stale && !app.library.games.is_empty() {
            app.start_achievement_sync(true);
        }
        app.refresh_tray_quick_games();
        app
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toasts.push(Toast {
            text: msg.into(),
            is_error: false,
            expires: Instant::now() + Duration::from_secs(4),
        });
    }

    fn toast_err(&mut self, msg: impl Into<String>) {
        self.toasts.push(Toast {
            text: msg.into(),
            is_error: true,
            expires: Instant::now() + Duration::from_secs(6),
        });
    }

    fn update_busy(&self) -> bool {
        matches!(
            self.update_phase,
            UpdatePhase::Checking | UpdatePhase::Downloading { .. } | UpdatePhase::Installing
        )
    }

    fn update_status_line(&self) -> String {
        match &self.update_phase {
            UpdatePhase::Idle => format!(
                "No update check has run yet. Current version: v{}.",
                crate::updater::Version::current()
            ),
            UpdatePhase::Checking => "Checking GitHub Releases for updates...".to_string(),
            UpdatePhase::UpToDate => format!(
                "Up to date (v{} is the latest release).",
                crate::updater::Version::current()
            ),
            UpdatePhase::Available(release) => {
                format!("Update v{} is available to download.", release.version)
            }
            UpdatePhase::Downloading { release } => {
                format!("Downloading v{} in the background...", release.version)
            }
            UpdatePhase::Ready { release, .. } => {
                format!(
                    "Update v{} downloaded and verified, ready to install.",
                    release.version
                )
            }
            UpdatePhase::Installing => "Installing update and restarting...".to_string(),
            UpdatePhase::Error(e) => format!("Update failed: {e}"),
        }
    }

    fn maybe_auto_check_updates(&mut self) {
        if !self.config.auto_update {
            return;
        }
        let last = self.config.last_update_check_epoch;
        if last == 0 || now_epoch().saturating_sub(last) >= UPDATE_INTERVAL_SECS {
            self.start_update_check(false);
        }
    }

    fn start_update_check(&mut self, manual: bool) {
        match self.update_phase {
            UpdatePhase::Ready { .. } => {
                self.update_modal_open = true;
                return;
            }
            UpdatePhase::Available(_) => {
                if manual {
                    self.update_modal_open = true;
                }
                return;
            }
            UpdatePhase::Checking | UpdatePhase::Downloading { .. } | UpdatePhase::Installing => {
                if manual {
                    self.toast("An update check or download is already in progress.");
                }
                return;
            }
            _ => {}
        }
        self.update_manual_check = manual;
        self.update_phase = UpdatePhase::Checking;
        let tx = self.update_tx.clone();
        thread::spawn(move || {
            let res = crate::updater::check_for_update();
            let _ = tx.send(UpdateEvent::CheckFinished(res));
        });
    }

    fn start_update_download(&mut self, release: crate::updater::ReleaseInfo) {
        if matches!(
            self.update_phase,
            UpdatePhase::Downloading { .. } | UpdatePhase::Installing
        ) {
            return;
        }
        self.update_phase = UpdatePhase::Downloading {
            release: release.clone(),
        };
        let tx = self.update_tx.clone();
        thread::spawn(move || {
            let result = crate::updater::download_and_verify(&release);
            let _ = tx.send(UpdateEvent::DownloadFinished { release, result });
        });
    }

    fn install_update_now(&mut self, ctx: &egui::Context) {
        let Some(target) = crate::updater::current_installed_exe() else {
            self.toast_err("Auto-install is only available for the installed build.");
            return;
        };
        let (release, staged) = match &self.update_phase {
            UpdatePhase::Ready { release, staged } => (release.clone(), staged.clone()),
            _ => return,
        };
        if let Err(e) = crate::updater::launch_update_helper(&staged, &target, &release.version) {
            self.update_phase = UpdatePhase::Error(e.clone());
            self.audio.play(UiSound::Error, &self.config.audio);
            self.toast_err(e);
            return;
        }
        self.update_phase = UpdatePhase::Installing;
        self.flush_saves();
        self.allow_real_quit = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn poll_updates(&mut self) {
        let events: Vec<UpdateEvent> = self.update_rx.try_iter().collect();
        for ev in events {
            match ev {
                UpdateEvent::CheckFinished(res) => {
                    let manual = self.update_manual_check;
                    self.update_manual_check = false;
                    match res {
                        Ok(Some(release)) => {
                            self.config.last_update_check_epoch = now_epoch();
                            self.config_dirty = true;
                            let version = release.version.clone();
                            self.update_phase = UpdatePhase::Available(release.clone());
                            self.update_modal_open = true;
                            if self.config.auto_update && crate::updater::is_installed_layout() {
                                self.start_update_download(release);
                            } else if manual {
                                self.toast(format!("Update v{version} is available."));
                            }
                        }
                        Ok(None) => {
                            self.config.last_update_check_epoch = now_epoch();
                            self.config_dirty = true;
                            self.update_phase = UpdatePhase::UpToDate;
                            if manual {
                                self.toast(format!(
                                    "OLauncher is up to date (v{}).",
                                    crate::updater::Version::current()
                                ));
                            }
                        }
                        Err(e) => {
                            self.update_phase = UpdatePhase::Error(e.clone());
                            if manual {
                                self.audio.play(UiSound::Error, &self.config.audio);
                                self.toast_err(format!("Update check failed: {e}"));
                            }
                        }
                    }
                }
                UpdateEvent::DownloadFinished { release, result } => match result {
                    Ok(staged) => {
                        let version = release.version.clone();
                        self.update_phase = UpdatePhase::Ready { release, staged };
                        self.update_modal_open = true;
                        self.toast(format!(
                            "Update v{version} downloaded and verified. Choose when to install."
                        ));
                    }
                    Err(e) => {
                        self.update_phase = UpdatePhase::Error(e.clone());
                        self.audio.play(UiSound::Error, &self.config.audio);
                        self.toast_err(format!("Update download failed: {e}"));
                    }
                },
            }
        }
    }

    fn mark_library_dirty(&mut self) {
        self.library_dirty = true;
        self.library_version = self.library_version.wrapping_add(1);
    }

    fn mark_profile_dirty(&mut self) {
        self.profile_dirty = true;
        self.profile_version = self.profile_version.wrapping_add(1);
    }

    fn check_progression(&mut self) {
        let out = evaluate_achievements(
            &mut self.profile,
            &self.library.games,
            &self.config,
            self.saved_themes.len(),
        );
        if !out.newly_unlocked.is_empty() || out.leveled_up_to.is_some() {
            self.mark_profile_dirty();
        }
        if let Some(lv) = out.leveled_up_to {
            self.audio.play(UiSound::LevelUp, &self.config.audio);
            self.toast(format!(
                "LEVEL UP! You reached Level {lv} - check Unlockables!"
            ));
        } else if !out.newly_unlocked.is_empty() {
            self.audio.play(UiSound::Achievement, &self.config.audio);
        }
        let show = out.newly_unlocked.len().min(3);
        for (title, _rarity, xp) in out.newly_unlocked.iter().take(show) {
            self.toast(format!("Achievement Unlocked: {title} (+{xp} XP)"));
        }
        if out.newly_unlocked.len() > show {
            self.toast(format!(
                "...and {} more achievements unlocked!",
                out.newly_unlocked.len() - show
            ));
        }
    }

    fn rebuild_running_ids(&mut self) {
        self.running_ids.clear();
        for p in &self.running_procs {
            self.running_ids.insert(p.info.game_id.clone());
        }
    }

    fn refresh_caches(&mut self) {
        if self.cached_stats_version != self.library_version {
            if prune_play_next_queue(&mut self.config.play_next_queue, &self.library.games) {
                self.config_dirty = true;
            }
            self.cached_stats = SidebarStats::compute(&self.library.games);
            self.cached_stats_version = self.library_version;
        }
        let sp_key = (self.library_version, self.sp_version);
        if self.cached_sp_key != sp_key {
            self.cached_sp_counts = evaluate_playlist_counts(
                &self.config.smart_playlists,
                &self.library.games,
                &self.info_cache,
            );
            self.cached_sp_key = sp_key;
        }
        let snap_key = (
            self.library_version,
            self.profile_version,
            self.saved_themes.len(),
        );
        if self.cached_snapshot_key != snap_key {
            self.cached_snapshot = EvalSnapshot::build(
                &self.profile,
                &self.library.games,
                &self.config,
                self.saved_themes.len(),
            );
            self.cached_snapshot_key = snap_key;
        }
        let need_filter = self.cached_filter_key.0 != self.library_version
            || self.cached_filter_key.1 != self.sp_version
            || self.cached_filter_key.2 != self.active_tab
            || self.cached_filter_key.3 != self.quick_filter
            || self.cached_filter_key.4 != self.config.sort_mode
            || self.cached_filter_key.5 != self.search_query
            || self.cached_filter_key.6 != self.config.show_offline_games;
        if need_filter {
            self.cached_filtered = self.compute_filtered_indices();
            self.cached_filter_key = (
                self.library_version,
                self.sp_version,
                self.active_tab.clone(),
                self.quick_filter,
                self.config.sort_mode,
                self.search_query.clone(),
                self.config.show_offline_games,
            );
        }
    }

    fn sync_detail_draft(&mut self, game_id: &str) {
        if self.detail_tags_game_id.as_deref() != Some(game_id) {
            self.detail_tags_game_id = Some(game_id.to_string());
            self.detail_confirm_delete = false;
            self.detail_tags_draft = self
                .library
                .games
                .iter()
                .find(|g| g.id == game_id)
                .map(|g| g.tags.join(", "))
                .unwrap_or_default();
        }
    }

    fn start_scan(&mut self) {
        if self.scan_done_rx.is_some() {
            return;
        }
        let (ptx, prx) = unbounded();
        let (dtx, drx) = unbounded();
        let cfg = self.config.scanner.clone();
        let prev = self.library.games.clone();
        self.scan_prog_rx = Some(prx);
        self.scan_done_rx = Some(drx);
        self.scan_progress = Some(ScanProgress {
            stage: "Starting scan...".to_string(),
            detail: "Enumerating local drives".to_string(),
            progress: 0.02,
            found_so_far: 0,
        });
        thread::spawn(move || {
            let out = run_full_scan(&cfg, &prev, Some(&ptx));
            let _ = dtx.send(out);
        });
    }

    fn start_backfill_quiet(&mut self) {
        if self.backfill_job.is_some() {
            return;
        }
        let job = start_backfill_job(
            self.library.games.clone(),
            self.storage.art_cache_dir.clone(),
            self.config.steamgriddb_api_key.clone(),
            &self.backfill_attempted,
        );
        self.backfill_job = job;
    }

    fn start_backfill_manual(&mut self) {
        if self.backfill_job.is_some() {
            self.toast("Artwork backfill already running.");
            return;
        }
        self.backfill_attempted.clear();
        let missing_count = self
            .library
            .games
            .iter()
            .filter(|g| crate::backfill::needs_art(g))
            .count();
        if missing_count == 0 {
            self.toast("All games already have cover & hero art.");
            return;
        }
        self.start_backfill_quiet();
        self.audio.play(UiSound::ModalOpen, &self.config.audio);
        self.toast(format!(
            "Backfilling artwork for {missing_count} game(s)..."
        ));
    }

    fn open_game_info(&mut self, game_id: &str, force_refresh: bool) {
        let Some(game) = self.library.games.iter().find(|g| g.id == game_id).cloned() else {
            return;
        };
        let opening_new = self.info_open_id.as_deref() != Some(game_id);
        self.info_open_id = Some(game_id.to_string());
        if opening_new {
            self.audio.play(UiSound::ModalOpen, &self.config.audio);
            self.profile.total_info_views = self.profile.total_info_views.saturating_add(1);
            let _ = grant_xp(&mut self.profile, 5, format!("Inspected {}", game.title));
            self.mark_profile_dirty();
            self.check_progression();
        }
        let now = now_epoch();
        let fresh = self
            .info_cache
            .get(game_id)
            .is_some_and(|c| c.is_fresh(now));
        if (force_refresh || !fresh) && self.info_loading_ids.insert(game_id.to_string()) {
            let known_appid = self
                .info_cache
                .get(game_id)
                .and_then(|c| c.steam_appid.clone());
            let tx = self.info_tx.clone();
            let language = self.config.language;
            thread::spawn(move || {
                let info = fetch_game_info_for_language(&game, known_appid.as_deref(), language);
                let _ = tx.send(info);
            });
        }
    }

    fn open_cleanup_for(&mut self, game_id: &str) {
        let Some(game) = self.library.games.iter().find(|g| g.id == game_id).cloned() else {
            return;
        };
        self.cleanup_state = CleanupModalState {
            open: true,
            game_id: game.id.clone(),
            game_title: game.title.clone(),
            scanning: true,
            ..Default::default()
        };
        self.audio.play(UiSound::ModalOpen, &self.config.audio);
        let root = self.storage.root.clone();
        let (tx, rx) = unbounded();
        self.cleanup_scan_rx = Some(rx);
        thread::spawn(move || {
            let res = scan_game_leftovers(&game, &root);
            let _ = tx.send(res);
        });
    }

    fn start_achievement_sync(&mut self, quiet: bool) {
        if self.ach_sync_rx.is_some() {
            return;
        }
        let games = self.library.games.clone();
        let api_key = self.config.steam_web_api_key.clone();
        let steam_id = self.config.steam_id_64.clone();
        let prev = self.profile.external_achievements.clone();
        let (tx, rx) = unbounded();
        self.ach_sync_rx = Some(rx);
        if !quiet {
            self.toast("Syncing Steam playtime & launcher achievements...");
        }
        thread::spawn(move || {
            let out = sync_external_achievements(&games, &api_key, &steam_id, &prev);
            let _ = tx.send(out);
        });
    }

    fn launch_by_id(&mut self, game_id: &str, ctx: &egui::Context) {
        let Some(pos) = self.library.games.iter().position(|g| g.id == game_id) else {
            return;
        };
        let game = self.library.games[pos].clone();
        match launch_game(&game) {
            Ok(mut proc) => {
                if game.launch_profile.high_perf_power_plan {
                    crate::orchestrator::enter_boost_power_plan(&self.storage.root);
                    proc.boosted_power = true;
                }
                if !game.launch_profile.pre_launch_exe.trim().is_empty() {
                    match crate::orchestrator::spawn_companion(
                        &game.launch_profile.pre_launch_exe,
                        &game.launch_profile.pre_launch_args,
                        game.launch_profile.allow_unc_companion,
                    ) {
                        Ok(child) => {
                            if game.launch_profile.kill_companion_on_exit {
                                proc.companion_child = Some(child);
                            }
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
                self.audio.play(UiSound::Launch, &self.config.audio);
                let entry = &mut self.library.games[pos];
                entry.launch_count += 1;
                entry.last_played_epoch = now_epoch();
                self.mark_library_dirty();
                let lv = record_game_launch(&mut self.profile, &game.title);
                self.mark_profile_dirty();
                if let Some(new_lv) = lv {
                    self.audio.play(UiSound::LevelUp, &self.config.audio);
                    self.toast(format!("LEVEL UP! Level {new_lv}"));
                }
                self.check_progression();
                self.running_procs.push(proc);
                self.rebuild_running_ids();
                self.overlay_game_id = Some(game.id.clone());
                self.refresh_tray_quick_games();
                self.toast(format!("Launched {}", game.title));
                if self.config.minimize_on_launch {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
            Err(e) => {
                self.audio.play(UiSound::Error, &self.config.audio);
                self.toast_err(e);
            }
        }
    }

    fn launch_variant_for(&mut self, game_id: &str, variant: &LaunchVariant, ctx: &egui::Context) {
        let Some(pos) = self.library.games.iter().position(|g| g.id == game_id) else {
            return;
        };
        let mut custom_game = self.library.games[pos].clone();
        custom_game.launch = LaunchAction::Executable {
            path: variant.exe_path.clone(),
            args: crate::launcher::split_args(&variant.args),
            cwd: (!variant.cwd.trim().is_empty()).then(|| variant.cwd.clone()),
        };
        match launch_game(&custom_game) {
            Ok(mut proc) => {
                if custom_game.launch_profile.high_perf_power_plan {
                    crate::orchestrator::enter_boost_power_plan(&self.storage.root);
                    proc.boosted_power = true;
                }
                if !custom_game.launch_profile.pre_launch_exe.trim().is_empty() {
                    match crate::orchestrator::spawn_companion(
                        &custom_game.launch_profile.pre_launch_exe,
                        &custom_game.launch_profile.pre_launch_args,
                        custom_game.launch_profile.allow_unc_companion,
                    ) {
                        Ok(child) => {
                            if custom_game.launch_profile.kill_companion_on_exit {
                                proc.companion_child = Some(child);
                            }
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
                self.audio.play(UiSound::Launch, &self.config.audio);
                let entry = &mut self.library.games[pos];
                entry.launch_count += 1;
                entry.last_played_epoch = now_epoch();
                self.mark_library_dirty();
                let lv = record_game_launch(&mut self.profile, &custom_game.title);
                self.mark_profile_dirty();
                if let Some(new_lv) = lv {
                    self.audio.play(UiSound::LevelUp, &self.config.audio);
                    self.toast(format!("LEVEL UP! Level {new_lv}"));
                }
                self.check_progression();
                self.running_procs.push(proc);
                self.rebuild_running_ids();
                self.overlay_game_id = Some(custom_game.id.clone());
                self.refresh_tray_quick_games();
                self.toast(format!("Launched {} ({})", custom_game.title, variant.name));
                if self.config.minimize_on_launch {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
            Err(e) => {
                self.audio.play(UiSound::Error, &self.config.audio);
                self.toast_err(e);
            }
        }
    }

    fn refresh_tray_quick_games(&self) {
        let mut top: Vec<&crate::models::GameEntry> = self
            .library
            .games
            .iter()
            .filter(|g| g.installed && !g.hidden)
            .collect();
        top.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.last_played_epoch.cmp(&a.last_played_epoch))
                .then_with(|| b.playtime_secs.cmp(&a.playtime_secs))
        });
        let items = top
            .into_iter()
            .take(5)
            .map(|g| TrayQuickGame {
                id: g.id.clone(),
                title: g.title.clone(),
            })
            .collect();
        self.tray.set_quick_games(items);
    }

    fn export_profile_card(&mut self) {
        let default_dir = std::env::var("USERPROFILE")
            .map(|h| PathBuf::from(h).join("Pictures"))
            .unwrap_or_else(|_| {
                self.storage
                    .config_file
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_default()
            });
        let chosen = rfd::FileDialog::new()
            .set_directory(&default_dir)
            .set_file_name("OLauncher-Profile-Card.png")
            .add_filter("PNG Image", &["png"])
            .save_file();
        if let Some(path) = chosen {
            match export_profile_card_png(
                &path,
                &self.profile,
                &self.cached_snapshot,
                &self.library.games,
                self.config.theme.accent,
                self.config.theme.accent_secondary,
            ) {
                Ok(()) => {
                    self.audio.play(UiSound::Notify, &self.config.audio);
                    self.toast(format!("Saved Profile Card to {}", path.display()));
                }
                Err(e) => {
                    self.audio.play(UiSound::Error, &self.config.audio);
                    self.toast_err(e);
                }
            }
        }
    }

    fn poll_tray_and_sleep(&mut self, ctx: &egui::Context, focused: bool) {
        while let Ok(cmd) = self.tray.rx.try_recv() {
            match cmd {
                TrayCommand::Show => {
                    self.hidden_to_tray = false;
                    self.sleeping_low_ram = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayCommand::Immersive => {
                    self.hidden_to_tray = false;
                    self.sleeping_low_ram = false;
                    self.immersive_mode = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayCommand::LaunchGame(id) => {
                    self.launch_by_id(&id, ctx);
                }
                TrayCommand::ToggleOverlay => {
                    if let Ok(mut g) = self.overlay_shared.lock() {
                        g.config = self.config.overlay.clone();
                        g.toggle_request = g.toggle_request.wrapping_add(1);
                    }
                    self.audio.play(UiSound::Toggle, &self.config.audio);
                }
                TrayCommand::Rescan => {
                    self.start_scan();
                }
                TrayCommand::Quit => {
                    self.allow_real_quit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }

        // True Sleep Mode: unload GPU texture cache & trim Windows working set when hidden or while playing unfocused
        let should_sleep = self.config.sleep_mode_when_hidden
            && (self.hidden_to_tray || (!focused && !self.running_procs.is_empty()));
        if should_sleep && !self.sleeping_low_ram {
            self.art.clear_memory_cache();
            self.blender.clear_cache();
            trim_working_set();
            self.sleeping_low_ram = true;
        } else if !should_sleep && self.sleeping_low_ram {
            self.sleeping_low_ram = false;
        }
    }

    fn sync_overlay_state(&mut self) {
        // PresentMon helper download results
        let pm_results: Vec<Result<(String, String), String>> =
            self.overlay_pm_rx.try_iter().collect();
        for res in pm_results {
            self.overlay_pm_downloading = false;
            match res {
                Ok((path, version)) => {
                    self.overlay_pm_hint = format!("v{version}");
                    self.audio.play(UiSound::ScanComplete, &self.config.audio);
                    self.toast(format!("PresentMon {version} installed: {path}"));
                }
                Err(e) => {
                    self.audio.play(UiSound::Error, &self.config.audio);
                    self.toast_err(e);
                }
            }
        }
        // Tips fetch results
        let tips_results: Vec<OverlayTips> = self.overlay_tips_rx.try_iter().collect();
        for tips in tips_results {
            self.overlay_tips_loading.remove(&tips.game_id);
            self.overlay_tips.insert(tips.game_id.clone(), tips);
        }

        // Default game selection: running game, then most recent installed game.
        if self.overlay_game_id.is_none() {
            self.overlay_game_id = self
                .running_procs
                .first()
                .map(|p| p.info.game_id.clone())
                .or_else(|| {
                    self.library
                        .games
                        .iter()
                        .filter(|g| g.installed && !g.hidden)
                        .max_by_key(|g| g.last_played_epoch)
                        .map(|g| g.id.clone())
                });
        }
        if let Some(ref gid) = self.overlay_game_id
            && !self.library.games.iter().any(|g| &g.id == gid)
        {
            self.overlay_game_id = None;
        }

        let target = self.running_procs.first().map(|p| {
            let g = self.library.games.iter().find(|g| g.id == p.info.game_id);
            let exe_name = g
                .and_then(|g| g.exe_path.clone())
                .and_then(|path| {
                    Path::new(&path)
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                })
                .unwrap_or_default();
            OverlayTarget {
                game_id: p.info.game_id.clone(),
                title: p.info.title.clone(),
                pid: p.info.pid,
                exe_name,
                appid: self
                    .info_cache
                    .get(&p.info.game_id)
                    .and_then(|c| c.steam_appid.clone())
                    .or_else(|| {
                        g.filter(|g| g.source == GameSource::Steam)
                            .and_then(|g| g.source_id.clone())
                    }),
                drive: g.map(|g| g.drive.clone()).unwrap_or_default(),
                install_dir: g.and_then(|g| g.install_dir.clone()).unwrap_or_default(),
                session_started_epoch: Some(p.info.started_epoch),
                pinned_note: g
                    .map(|g| g.notes.trim().to_string())
                    .filter(|s| !s.is_empty()),
            }
        });

        // Auto-fetch free tips only when the Overlay page is open or the HUD is visible.
        let overlay_visible = self
            .overlay_shared
            .lock()
            .map(|g| g.status.visible)
            .unwrap_or(false);
        if self.config.overlay.online_tips
            && (self.page == ActivePage::Overlay || overlay_visible)
            && let Some(gid) = self.overlay_game_id.clone()
        {
            let now = now_epoch();
            let fresh = self
                .overlay_tips
                .get(&gid)
                .is_some_and(|t| now.saturating_sub(t.fetched_epoch) < 900);
            let cooling = self
                .overlay_tips_attempt
                .get(&gid)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(30));
            if !fresh && !self.overlay_tips_loading.contains(&gid) && !cooling {
                self.start_overlay_tips_fetch(&gid);
            }
        }

        let selected_tips: Vec<String> = self
            .overlay_game_id
            .as_ref()
            .and_then(|gid| self.overlay_tips.get(gid))
            .map(|t| t.items.iter().map(|i| i.text.clone()).collect())
            .unwrap_or_default();

        if let Ok(mut g) = self.overlay_shared.lock() {
            g.config = self.config.overlay.clone();
            let th = &self.config.theme;
            g.accent = th.accent;
            g.accent_secondary = th.accent_secondary;
            g.bg = th.bg;
            g.text = th.text;
            g.muted = th.text_muted;
            g.auto_game_running = !self.running_procs.is_empty();
            g.target = target;
            g.tips = selected_tips;
        }
    }

    fn start_overlay_tips_fetch(&mut self, game_id: &str) {
        let Some(game) = self.library.games.iter().find(|g| g.id == game_id) else {
            return;
        };
        let title = game.title.clone();
        let appid = self
            .info_cache
            .get(game_id)
            .and_then(|c| c.steam_appid.clone())
            .or_else(|| {
                (game.source == GameSource::Steam)
                    .then(|| game.source_id.clone())
                    .flatten()
            });
        if !self.config.overlay.online_tips {
            let offline = fetch_overlay_tips_offline(game_id, &title, appid.as_deref());
            self.overlay_tips_loading.remove(game_id);
            self.overlay_tips.insert(game_id.to_string(), offline);
            return;
        }
        if !self.overlay_tips_loading.insert(game_id.to_string()) {
            return;
        }
        self.overlay_tips_attempt
            .insert(game_id.to_string(), Instant::now());
        let tx = self.overlay_tips_tx.clone();
        let gid = game_id.to_string();
        let language = self.config.language;
        thread::spawn(move || {
            let tips = fetch_overlay_tips(&gid, &title, appid.as_deref(), language);
            let _ = tx.send(tips);
        });
    }

    fn poll_relocate(&mut self) {
        let mut done_prog: Option<RelocateProgress> = None;
        if let Some(ref rx) = self.relocate_rx {
            while let Ok(prog) = rx.try_recv() {
                if prog.finished {
                    done_prog = Some(prog);
                } else {
                    self.relocate_progress = Some(prog);
                }
            }
        }
        if let Some(prog) = done_prog {
            self.relocate_rx = None;
            self.relocate_progress = None;
            if prog.ok {
                if let Some(g) = self.library.games.iter_mut().find(|g| g.id == prog.game_id) {
                    apply_relocate_to_game(g, &prog);
                    self.mark_library_dirty();
                }
                self.drives = enumerate_drives();
                self.audio.play(UiSound::ScanComplete, &self.config.audio);
                self.toast(prog.message);
            } else {
                self.audio.play(UiSound::Error, &self.config.audio);
                self.toast_err(prog.message);
            }
        }
    }

    fn toggle_fav_by_id(&mut self, game_id: &str) {
        if let Some(g) = self.library.games.iter_mut().find(|g| g.id == game_id) {
            g.favorite = !g.favorite;
            self.mark_library_dirty();
            self.audio.play(UiSound::Favorite, &self.config.audio);
            self.check_progression();
        }
    }

    fn request_fetch_sgdb(&mut self, game_id: &str) {
        if self.config.steamgriddb_api_key.trim().is_empty() {
            if let Some(game) = self.library.games.iter().find(|g| g.id == game_id).cloned() {
                if self.backfill_job.is_none() {
                    let empty = HashSet::new();
                    self.backfill_job = start_backfill_job(
                        vec![game.clone()],
                        self.storage.art_cache_dir.clone(),
                        String::new(),
                        &empty,
                    );
                    self.toast(format!(
                        "Searching Steam public artwork for {}...",
                        game.title
                    ));
                } else {
                    self.toast("Artwork backfill already running.");
                }
            }
            return;
        }
        let Some(g_clone) = self.library.games.iter().find(|g| g.id == game_id).cloned() else {
            return;
        };
        if self
            .art
            .fetch_steamgriddb(&g_clone, &self.config.steamgriddb_api_key)
        {
            self.toast(format!("Fetching artwork for {}...", g_clone.title));
        } else {
            self.toast("Artwork fetch already queued or max concurrent reached.");
        }
    }

    fn compute_filtered_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_lowercase();
        let show_off = self.config.show_offline_games;
        let mut idxs: Vec<usize> = self
            .library
            .games
            .iter()
            .enumerate()
            .filter(|(_, g)| {
                if !show_off && !g.installed {
                    return false;
                }
                let in_tab = match &self.active_tab {
                    LibraryViewTab::All => !g.hidden,
                    LibraryViewTab::Favorites => !g.hidden && g.favorite,
                    LibraryViewTab::Pinned => !g.hidden && g.pinned,
                    LibraryViewTab::Recent => !g.hidden && g.last_played_epoch > 0,
                    LibraryViewTab::Emulators => !g.hidden && g.source == GameSource::Emulator,
                    LibraryViewTab::Hidden => g.hidden,
                    LibraryViewTab::Source(s) => !g.hidden && g.source == *s,
                    LibraryViewTab::Collection(cid) => {
                        !g.hidden && g.collections.iter().any(|c| c == cid)
                    }
                    LibraryViewTab::SmartPlaylist(spid) => self
                        .config
                        .smart_playlists
                        .iter()
                        .find(|sp| sp.id == *spid)
                        .is_some_and(|sp| sp.matches(g, &self.info_cache, now_epoch())),
                    LibraryViewTab::PlayNext => {
                        !g.hidden && self.config.play_next_queue.iter().any(|qid| qid == &g.id)
                    }
                    LibraryViewTab::Drive(d) => !g.hidden && g.drive.eq_ignore_ascii_case(d),
                };
                if !in_tab {
                    return false;
                }
                let qf_ok = match self.quick_filter {
                    QuickFilter::All => true,
                    QuickFilter::Unplayed => g.playtime_secs == 0 && g.launch_count == 0,
                    QuickFilter::Played => g.playtime_secs > 0 || g.launch_count > 0,
                    QuickFilter::HasArt => g.cover_path.is_some() || g.hero_path.is_some(),
                    QuickFilter::HighConfidence => g.confidence >= 90,
                };
                if !qf_ok {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                g.title.to_lowercase().contains(&q)
                    || g.source.label().to_lowercase().contains(&q)
                    || g.drive.to_lowercase().contains(&q)
                    || g.tags.iter().any(|t| t.to_lowercase().contains(&q))
                    || g.platform_tag
                        .as_deref()
                        .is_some_and(|p| p.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();

        let sort = self.config.sort_mode;
        idxs.sort_by(|&a, &b| {
            let ga = &self.library.games[a];
            let gb = &self.library.games[b];
            let pin_cmp = gb.pinned.cmp(&ga.pinned);
            if pin_cmp != std::cmp::Ordering::Equal
                && matches!(self.active_tab, LibraryViewTab::All)
            {
                return pin_cmp;
            }
            match sort {
                SortMode::TitleAsc => ga.sort_title.cmp(&gb.sort_title),
                SortMode::TitleDesc => gb.sort_title.cmp(&ga.sort_title),
                SortMode::RecentlyPlayed => gb
                    .last_played_epoch
                    .cmp(&ga.last_played_epoch)
                    .then_with(|| ga.sort_title.cmp(&gb.sort_title)),
                SortMode::PlaytimeDesc => gb
                    .playtime_secs
                    .cmp(&ga.playtime_secs)
                    .then_with(|| ga.sort_title.cmp(&gb.sort_title)),
                SortMode::SizeDesc => gb
                    .size_bytes
                    .cmp(&ga.size_bytes)
                    .then_with(|| ga.sort_title.cmp(&gb.sort_title)),
                SortMode::DateAddedDesc => gb
                    .added_epoch
                    .cmp(&ga.added_epoch)
                    .then_with(|| ga.sort_title.cmp(&gb.sort_title)),
                SortMode::Source => ga
                    .source
                    .label()
                    .cmp(gb.source.label())
                    .then_with(|| ga.sort_title.cmp(&gb.sort_title)),
                SortMode::Drive => ga
                    .drive
                    .cmp(&gb.drive)
                    .then_with(|| ga.sort_title.cmp(&gb.sort_title)),
                SortMode::ConfidenceDesc => gb
                    .confidence
                    .cmp(&ga.confidence)
                    .then_with(|| ga.sort_title.cmp(&gb.sort_title)),
            }
        });

        idxs
    }

    fn clear_art_cache_and_links(&mut self) {
        self.art.clear_memory_cache();
        let cache_dir = &self.storage.art_cache_dir;
        match self.storage.clear_art_cache() {
            Ok(n) => {
                let mut cleared_refs = false;
                let is_in_cache = |opt: &Option<String>| {
                    opt.as_deref().is_some_and(|p| {
                        Path::new(p)
                            .parent()
                            .is_some_and(|par| par == cache_dir.as_path())
                    })
                };
                for g in &mut self.library.games {
                    if is_in_cache(&g.cover_path) {
                        g.cover_path = None;
                        cleared_refs = true;
                    }
                    if is_in_cache(&g.hero_path) {
                        g.hero_path = None;
                        cleared_refs = true;
                    }
                    if is_in_cache(&g.icon_path) {
                        g.icon_path = None;
                        cleared_refs = true;
                    }
                }
                if cleared_refs {
                    self.mark_library_dirty();
                }
                self.cached_art_bytes = self.storage.art_cache_size_bytes();
                self.toast(format!("Cleared {n} cached artwork files."));
            }
            Err(e) => {
                self.audio.play(UiSound::Error, &self.config.audio);
                self.toast_err(e);
            }
        }
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        self.poll_updates();
        if self.art.drain_loaded(ctx) {
            if !self.art.extracted_icons.is_empty() {
                let icons: Vec<(String, String)> = self.art.extracted_icons.drain().collect();
                for (key, icon_path) in icons {
                    if let Some(id) = key.strip_prefix("cov:")
                        && let Some(g) = self.library.games.iter_mut().find(|g| g.id == id)
                        && g.icon_path.is_none()
                    {
                        g.icon_path = Some(icon_path);
                        self.mark_library_dirty();
                    }
                }
            }
            ctx.request_repaint();
        }

        // SteamGridDB fetch completions
        let sgdb_results: Vec<_> = self.art.sgdb_rx.try_iter().collect();
        for res in sgdb_results {
            self.art.mark_sgdb_done(&res.game_id);
            let mut toast_msg = None;
            let mut is_err = false;
            if let Some(g) = self.library.games.iter_mut().find(|g| g.id == res.game_id) {
                let mut updated = false;
                if let Some(c) = res.cover_path {
                    g.cover_path = Some(c);
                    updated = true;
                }
                if let Some(h) = res.hero_path {
                    g.hero_path = Some(h);
                    updated = true;
                }
                if updated {
                    self.art.invalidate_game(&res.game_id);
                    toast_msg = Some(format!("Updated artwork for {}", g.title));
                    self.mark_library_dirty();
                    self.cached_art_bytes = self.storage.art_cache_size_bytes();
                } else if let Some(err) = res.error {
                    toast_msg = Some(err);
                    is_err = true;
                }
            }
            if let Some(msg) = toast_msg {
                if is_err {
                    self.audio.play(UiSound::Error, &self.config.audio);
                    self.toast_err(msg);
                } else {
                    self.toast(msg);
                }
            }
        }

        // Backfill worker updates
        if let Some(ref job) = self.backfill_job {
            let msgs: Vec<BackfillMsg> = job.rx.try_iter().collect();
            let mut done_all = false;
            let mut total_updated = 0usize;
            for msg in msgs {
                match msg {
                    BackfillMsg::Progress(p) => {
                        if p.finished {
                            done_all = true;
                            total_updated = p.updated;
                        } else {
                            self.backfill_progress = Some(p);
                        }
                    }
                    BackfillMsg::Item(item) => {
                        self.backfill_attempted.insert(item.game_id.clone());
                        let mut changed = false;
                        if let Some(g) =
                            self.library.games.iter_mut().find(|g| g.id == item.game_id)
                        {
                            if let Some(c) = item.cover_path {
                                g.cover_path = Some(c);
                                changed = true;
                            }
                            if let Some(h) = item.hero_path {
                                g.hero_path = Some(h);
                                changed = true;
                            }
                            if let Some(sid) = item.matched_steam_appid {
                                self.info_cache.set_steam_appid(&g.id, &g.title, sid);
                                self.info_cache_dirty = true;
                            }
                        }
                        if changed {
                            self.art.invalidate_game(&item.game_id);
                            self.mark_library_dirty();
                            self.profile.total_art_backfilled =
                                self.profile.total_art_backfilled.saturating_add(1);
                            let _ = grant_xp(&mut self.profile, 15, "Backfilled missing artwork");
                            self.mark_profile_dirty();
                        }
                    }
                }
            }
            if done_all {
                self.backfill_job = None;
                self.backfill_progress = None;
                if total_updated > 0 {
                    self.cached_art_bytes = self.storage.art_cache_size_bytes();
                    self.audio.play(UiSound::ScanComplete, &self.config.audio);
                    self.toast(format!(
                        "Artwork backfill complete: updated {total_updated} game(s)."
                    ));
                    self.check_progression();
                }
            }
        }

        // Game Info ? responses
        let info_items: Vec<CachedGameInfo> = self.info_rx.try_iter().collect();
        for item in info_items {
            self.info_loading_ids.remove(&item.game_id);
            self.info_cache.insert(item);
            self.info_cache_dirty = true;
        }

        // Cleanup scan response
        if let Some(ref rx) = self.cleanup_scan_rx
            && let Ok(scan) = rx.try_recv()
        {
            self.cleanup_scan_rx = None;
            self.cleanup_state.scanning = false;
            self.cleanup_state.scan_result = Some(scan);
        }

        // Cleanup exec response
        if let Some(ref rx) = self.cleanup_exec_rx
            && let Ok(res) = rx.try_recv()
        {
            self.cleanup_exec_rx = None;
            self.cleanup_state.executing = false;
            let gid = self.cleanup_state.game_id.clone();
            let gtitle = self.cleanup_state.game_title.clone();
            if self.cleanup_state.remove_from_library
                && let Some(pos) = self.library.games.iter().position(|g| g.id == gid)
            {
                let old_play = self.library.games[pos].playtime_secs;
                self.profile.historical_playtime_secs = self
                    .profile
                    .historical_playtime_secs
                    .saturating_add(old_play);
                self.library.games.remove(pos);
                self.art.invalidate_game(&gid);
                if self.detail_open_id.as_deref() == Some(&gid) {
                    self.detail_open_id = None;
                }
                if self.selected_game_id.as_deref() == Some(&gid) {
                    self.selected_game_id = None;
                }
                self.mark_library_dirty();
            }
            if res.items_deleted > 0 {
                self.profile.total_cleanups = self.profile.total_cleanups.saturating_add(1);
                self.profile.total_bytes_cleaned = self
                    .profile
                    .total_bytes_cleaned
                    .saturating_add(res.bytes_reclaimed);
                let _ = grant_xp(&mut self.profile, 75, format!("Cleaned {gtitle}"));
                self.mark_profile_dirty();
                self.check_progression();
            }
            self.cached_art_bytes = self.storage.art_cache_size_bytes();
            self.audio.play(UiSound::Cleanup, &self.config.audio);
            self.cleanup_state.exec_result = Some(res);
        }

        // External achievements & Steam playtime sync response
        if let Some(ref rx) = self.ach_sync_rx
            && let Ok(out) = rx.try_recv()
        {
            self.ach_sync_rx = None;
            let delta = out.newly_unlocked_delta;
            if let Some(resolved) = out.resolved_steam_id64
                && self.config.steam_id_64 != resolved
            {
                self.config.steam_id_64 = resolved;
                self.config_dirty = true;
            }
            if !out.steam_playtime_by_appid.is_empty() {
                let mut playtime_updated = false;
                for g in &mut self.library.games {
                    if g.source == GameSource::Steam
                        && let Some(ref sid) = g.source_id
                        && let Some(&steam_secs) = out.steam_playtime_by_appid.get(sid)
                        && steam_secs > g.playtime_secs
                    {
                        g.playtime_secs = steam_secs;
                        playtime_updated = true;
                    }
                }
                if playtime_updated {
                    self.mark_library_dirty();
                }
            }
            if out.steam_owned_count > 0 {
                self.profile.steam_owned_games_count = out.steam_owned_count;
                self.profile.steam_uninstalled_playtime_secs = out.steam_uninstalled_playtime_secs;
            }
            let steam_msg = out
                .statuses
                .iter()
                .find(|s| s.source == "Steam")
                .map(|s| s.status.clone())
                .unwrap_or_default();
            let total_unlocked: usize = out.games.iter().map(|g| g.unlocked_count).sum();
            self.profile.external_achievements = out.games;
            self.profile.external_sync_status = out.statuses;
            self.profile.last_sync_epoch = now_epoch();
            if delta > 0 {
                let xp_gain = ((delta as u64) * 10).min(2000);
                let _ = grant_xp(
                    &mut self.profile,
                    xp_gain,
                    format!("Synced {delta} external achievements"),
                );
            }
            self.mark_profile_dirty();
            self.check_progression();
            if steam_msg.contains("rejected")
                || steam_msg.contains("error")
                || steam_msg.contains("private")
            {
                self.audio.play(UiSound::Error, &self.config.audio);
                self.toast_err(steam_msg);
            } else {
                self.audio.play(UiSound::ScanComplete, &self.config.audio);
                self.toast(if delta > 0 {
                    format!(
                        "Steam synced: {total_unlocked} unlocked (+{delta} new) & playtime updated."
                    )
                } else {
                    format!("Steam sync complete ({total_unlocked} unlocked).")
                });
            }
        }

        // Background desktop shortcut completions
        while let Ok(res) = self.shortcut_rx.try_recv() {
            match res {
                Ok(path) => {
                    self.profile.total_shortcuts_created =
                        self.profile.total_shortcuts_created.saturating_add(1);
                    let _ = grant_xp(&mut self.profile, 20, "Created game desktop shortcut");
                    self.mark_profile_dirty();
                    self.check_progression();
                    self.toast(format!("Shortcut saved: {path}"));
                }
                Err(e) => {
                    self.audio.play(UiSound::Error, &self.config.audio);
                    self.toast_err(e);
                }
            }
        }

        // Scan progress
        if let Some(ref rx) = self.scan_prog_rx {
            while let Ok(p) = rx.try_recv() {
                self.scan_progress = Some(p);
            }
        }
        if let Some(ref rx) = self.scan_done_rx
            && let Ok(output) = rx.try_recv()
        {
            self.scan_done_rx = None;
            self.scan_prog_rx = None;
            self.scan_progress = None;
            let count = output.games.len();
            self.library.games = output.games;
            self.drives = output.drives;
            self.config.scanner.last_scan_epoch = now_epoch();
            self.mark_library_dirty();
            self.config_dirty = true;
            self.profile.total_scans = self.profile.total_scans.saturating_add(1);
            let _ = grant_xp(&mut self.profile, 30, format!("Scanned {count} games"));
            self.mark_profile_dirty();
            self.check_progression();
            self.audio.play(UiSound::ScanComplete, &self.config.audio);
            self.toast(format!(
                "Scan complete: {count} games unified across {} drives in {:.1}s",
                self.drives.len(),
                output.duration_ms as f64 / 1000.0
            ));
            if self.config.auto_backfill_art {
                self.start_backfill_quiet();
            }
        }

        // Monitor running processes (with 90s PID discovery & lifetime latching for URI/Store launches)
        let mut finished = Vec::new();
        for (idx, proc) in self.running_procs.iter_mut().enumerate() {
            if proc.is_uri_handoff {
                if proc.latched_pid {
                    if proc.last_pid_poll.elapsed() >= Duration::from_secs(1) {
                        proc.last_pid_poll = Instant::now();
                        let alive = proc
                            .info
                            .pid
                            .is_some_and(crate::launcher::is_process_alive);
                        if !alive {
                            let elapsed = proc.started_at.elapsed().as_secs();
                            finished.push((
                                idx,
                                proc.info.game_id.clone(),
                                proc.info.title.clone(),
                                elapsed,
                            ));
                        }
                    }
                } else if proc.last_pid_poll.elapsed() >= Duration::from_secs(1) {
                    proc.last_pid_poll = Instant::now();
                    if let Some(pid) = crate::launcher::find_running_game_pid(
                        proc.install_dir.as_deref(),
                        proc.exe_name.as_deref(),
                    ) {
                        proc.info.pid = Some(pid);
                        proc.latched_pid = true;
                    } else if proc.started_at.elapsed().as_secs() >= URI_DISCOVERY_SECS {
                        finished.push((
                            idx,
                            proc.info.game_id.clone(),
                            proc.info.title.clone(),
                            0u64,
                        ));
                    }
                }
            } else if let Some(ref mut child) = proc.child {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        let elapsed = proc.started_at.elapsed().as_secs();
                        finished.push((
                            idx,
                            proc.info.game_id.clone(),
                            proc.info.title.clone(),
                            elapsed,
                        ));
                    }
                    Ok(None) => {}
                    Err(_) => {
                        finished.push((
                            idx,
                            proc.info.game_id.clone(),
                            proc.info.title.clone(),
                            0u64,
                        ));
                    }
                }
            }
        }
        if !finished.is_empty() {
            let (ov_fps, ov_low, ov_samples) = self
                .overlay_shared
                .lock()
                .map(|g| {
                    (
                        g.status.metrics.fps_avg,
                        g.status.metrics.low_1pct,
                        g.status.metrics.sample_count,
                    )
                })
                .unwrap_or((0.0, 0.0, 0));
            for (idx, gid, title, elapsed) in finished.into_iter().rev() {
                let mut exited = self.running_procs.remove(idx);
                if exited.boosted_power {
                    crate::orchestrator::leave_boost_power_plan(&self.storage.root);
                }
                if let Some(mut c) = exited.companion_child.take() {
                    thread::spawn(move || {
                        crate::orchestrator::close_companion_gracefully(&mut c);
                    });
                }
                let mut game_notes = String::new();
                let mut post_exe = String::new();
                let mut post_args = String::new();
                let mut post_unc = false;
                let mut queue_vault = false;
                if let Some(g) = self.library.games.iter_mut().find(|g| g.id == gid) {
                    game_notes = g.notes.clone();
                    post_exe = g.launch_profile.post_exit_exe.clone();
                    post_args = g.launch_profile.post_exit_args.clone();
                    post_unc = g.launch_profile.allow_unc_companion;
                    queue_vault = g.auto_backup_saves
                        && g.save_dir_confirmed
                        && !g.save_dir.trim().is_empty();
                    if elapsed >= 10 {
                        g.playtime_secs += elapsed;
                        self.mark_library_dirty();
                        self.profile.total_sessions_tracked =
                            self.profile.total_sessions_tracked.saturating_add(1);
                        let mins = (elapsed / 60).max(1);
                        let play_xp = (mins * 4).min(400);
                        let _ = grant_xp(
                            &mut self.profile,
                            play_xp,
                            format!("Played {title} ({mins}m)"),
                        );
                        record_play_session(
                            &mut self.profile,
                            &title,
                            now_epoch().saturating_sub(elapsed),
                            elapsed,
                            play_xp,
                        );
                        self.mark_profile_dirty();
                        if elapsed >= 60 {
                            self.toast(format!(
                                "Closed {title} (+{}m, +{play_xp} XP)",
                                elapsed / 60
                            ));
                        }
                    }
                }
                if self.journal.record_session(
                    &gid,
                    &title,
                    now_epoch().saturating_sub(elapsed),
                    elapsed,
                    (ov_fps > 0.0).then_some(ov_fps),
                    (ov_low > 0.0).then_some(ov_low),
                    ov_samples,
                    &game_notes,
                ) {
                    self.journal_dirty = true;
                }
                if !post_exe.trim().is_empty()
                    && let Err(e) =
                        crate::orchestrator::spawn_companion(&post_exe, &post_args, post_unc)
                {
                    self.toast_err(e);
                }
                if queue_vault {
                    self.pending_auto_vaults.push((
                        gid,
                        Instant::now() + Duration::from_secs(AUTO_SNAPSHOT_FLUSH_DELAY_SECS),
                    ));
                }
            }
            self.rebuild_running_ids();
            self.check_progression();
        }

        // Flush delayed post-exit auto-backups on a background thread
        if !self.pending_auto_vaults.is_empty() && self.vault_op_rx.is_none() {
            let now = Instant::now();
            if let Some(pos) = self.pending_auto_vaults.iter().position(|(_, due)| now >= *due) {
                let (gid, _) = self.pending_auto_vaults.remove(pos);
                if !self.running_ids.contains(&gid)
                    && let Some(g) = self.library.games.iter().find(|g| g.id == gid)
                    && g.save_dir_confirmed
                    && !g.save_dir.trim().is_empty()
                {
                    let data_dir = self.storage.root.clone();
                    let ol_root = self.storage.root.clone();
                    let save_dir = PathBuf::from(&g.save_dir);
                    let title = g.title.clone();
                    let sync_dir = (!self.config.save_vault_sync_dir.trim().is_empty())
                        .then(|| PathBuf::from(self.config.save_vault_sync_dir.trim()));
                    let (tx, rx) = unbounded();
                    self.vault_op_rx = Some(rx);
                    thread::spawn(move || {
                        let res = create_snapshot(
                            &data_dir,
                            &ol_root,
                            &gid,
                            &save_dir,
                            "Auto-backup on exit",
                            false,
                            sync_dir.as_deref(),
                        )
                        .map(|s| {
                            format!(
                                "Saved vault backup for {title} ({} files)",
                                s.file_count
                            )
                        });
                        let _ = tx.send(res);
                    });
                }
            }
        }
        if let Some(ref rx) = self.vault_op_rx
            && let Ok(res) = rx.try_recv()
        {
            self.vault_op_rx = None;
            self.cached_vault_bytes = total_vault_bytes(&self.storage.root);
            if let Some(ref oid) = self.detail_open_id {
                self.detail_manifest = load_manifest(&self.storage.root, oid);
            }
            match res {
                Ok(msg) => self.toast(msg),
                Err(e) => {
                    self.audio.play(UiSound::Error, &self.config.audio);
                    self.toast_err(e);
                }
            }
        }
        if let Some(ref rx) = self.detail_async_rx
            && let Ok((gid, vars, caps)) = rx.try_recv()
        {
            self.detail_async_rx = None;
            if self.detail_cached_id.as_deref() == Some(gid.as_str()) {
                self.detail_auto_variants = vars;
                self.detail_captures = caps;
            }
        }
        if let Some(ref rx) = self.config_lab_rx
            && let Ok(files) = rx.try_recv()
        {
            self.config_lab_rx = None;
            self.config_lab_files = files;
        }

        self.poll_relocate();

        // Expire toasts
        self.toasts.retain(|t| t.expires > Instant::now());

        // Throttled atomic saves
        let retry_interval = if self.last_save_err_toast.is_some() {
            Duration::from_secs(2)
        } else {
            Duration::from_millis(900)
        };
        if (self.config_dirty
            || self.library_dirty
            || self.profile_dirty
            || self.journal_dirty
            || self.info_cache_dirty)
            && self.last_save.elapsed() > retry_interval
        {
            self.flush_saves();
        }

        // Poll RAM footprint every 3s
        if self.last_mem_poll.elapsed() > Duration::from_secs(3) {
            self.cached_ram_mb = process_memory_mb();
            self.last_mem_poll = Instant::now();
        }

        self.sync_overlay_state();
    }

    fn flush_saves(&mut self) {
        let mut any_err: Option<String> = None;
        if self.config_dirty {
            match self.storage.save_config(&self.config) {
                Ok(()) => self.config_dirty = false,
                Err(e) => any_err = Some(format!("Config save failed (will retry): {e}")),
            }
        }
        if self.library_dirty {
            match self.storage.save_library(&self.library) {
                Ok(()) => self.library_dirty = false,
                Err(e) => any_err = Some(format!("Library save failed (will retry): {e}")),
            }
        }
        if self.profile_dirty {
            match self.storage.save_profile(&self.profile) {
                Ok(()) => self.profile_dirty = false,
                Err(e) => any_err = Some(format!("Profile save failed (will retry): {e}")),
            }
        }
        if self.info_cache_dirty {
            match self.info_cache.save(&self.storage.game_info_cache_file) {
                Ok(()) => self.info_cache_dirty = false,
                Err(e) => any_err = Some(format!("Info cache save failed: {e}")),
            }
        }
        if self.journal_dirty {
            match self.journal.save(&self.storage.root.join("sessions.json")) {
                Ok(()) => self.journal_dirty = false,
                Err(e) => any_err = Some(format!("Journal save failed: {e}")),
            }
        }
        self.last_save = Instant::now();
        if let Some(msg) = any_err {
            let should_toast = self
                .last_save_err_toast
                .is_none_or(|t| t.elapsed() > Duration::from_secs(8));
            if should_toast {
                self.toast_err(msg);
                self.last_save_err_toast = Some(Instant::now());
            }
        } else {
            self.last_save_err_toast = None;
        }
    }

    fn handle_shortcuts_and_gamepad(
        &mut self,
        ctx: &egui::Context,
        filtered_indices: &[usize],
        focused: bool,
    ) {
        let other_modal_open = self.add_game_draft.open
            || self.add_col_draft.open
            || self.info_open_id.is_some()
            || self.cleanup_state.open
            || self.update_modal_open
            || self.roulette.open
            || self.sp_builder_open
            || self.config_lab_open;
        let modal_open = self.palette_open || other_modal_open;
        let capturing_hotkey = crate::hotkey::is_capturing_hotkey(ctx);
        let typing = ctx.egui_wants_keyboard_input() || capturing_hotkey;
        let (f11, ctrl_k, ctrl_f, ctrl_r, ctrl_comma, esc, left, right, enter, fav_key, tab_key) =
            if capturing_hotkey {
                (false, false, false, false, false, false, false, false, false, false, false)
            } else {
                ctx.input(|i| {
                    (
                        i.key_pressed(egui::Key::F11),
                        i.modifiers.ctrl && i.key_pressed(egui::Key::K),
                        i.modifiers.ctrl && i.key_pressed(egui::Key::F),
                        i.modifiers.ctrl && i.key_pressed(egui::Key::R),
                        i.modifiers.ctrl && i.key_pressed(egui::Key::Comma),
                        i.key_pressed(egui::Key::Escape),
                        !typing && i.key_pressed(egui::Key::ArrowLeft),
                        !typing && i.key_pressed(egui::Key::ArrowRight),
                        !typing && i.key_pressed(egui::Key::Enter),
                        !typing && i.key_pressed(egui::Key::F),
                        !typing && i.key_pressed(egui::Key::Tab),
                    )
                })
            };

        if f11 && !modal_open {
            self.immersive_mode = !self.immersive_mode;
            self.quick_menu_open = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.immersive_mode));
            if self.immersive_mode {
                self.profile.total_immersive_entries =
                    self.profile.total_immersive_entries.saturating_add(1);
                self.mark_profile_dirty();
                self.check_progression();
            }
            self.audio.play(UiSound::Tab, &self.config.audio);
        }
        if ctrl_k && !other_modal_open {
            self.palette_open = !self.palette_open;
            if self.palette_open {
                self.palette_selected_idx = 0;
                self.palette_query.clear();
                self.profile.total_palette_uses = self.profile.total_palette_uses.saturating_add(1);
                self.mark_profile_dirty();
                self.audio.play(UiSound::ModalOpen, &self.config.audio);
            } else {
                self.audio.play(UiSound::ModalClose, &self.config.audio);
            }
        }
        if ctrl_f && !self.immersive_mode && !modal_open {
            self.page = ActivePage::Library;
            self.search_focus_req = true;
        }
        if ctrl_r && !modal_open {
            self.start_scan();
        }
        if ctrl_comma && !modal_open {
            self.immersive_mode = false;
            self.quick_menu_open = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            self.page = ActivePage::AppSettings;
            self.audio.play(UiSound::Tab, &self.config.audio);
        }

        if self.immersive_mode && !modal_open {
            if left && !filtered_indices.is_empty() {
                self.immersive_focus = self.immersive_focus.saturating_sub(1);
                self.audio.play(UiSound::Hover, &self.config.audio);
            }
            if right && !filtered_indices.is_empty() {
                self.immersive_focus = (self.immersive_focus + 1).min(filtered_indices.len() - 1);
                self.audio.play(UiSound::Hover, &self.config.audio);
            }
            if enter
                && !self.quick_menu_open
                && let Some(&gi) = filtered_indices.get(self.immersive_focus)
            {
                let id = self.library.games[gi].id.clone();
                self.launch_by_id(&id, ctx);
            }
            if fav_key && let Some(&gi) = filtered_indices.get(self.immersive_focus) {
                let id = self.library.games[gi].id.clone();
                self.toggle_fav_by_id(&id);
            }
            if tab_key {
                self.quick_menu_open = !self.quick_menu_open;
                self.audio.play(UiSound::Tab, &self.config.audio);
            }
            if esc {
                if self.quick_menu_open {
                    self.quick_menu_open = false;
                } else {
                    self.immersive_mode = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
                self.audio.play(UiSound::Back, &self.config.audio);
            }
        } else if esc && !typing && !modal_open && self.detail_open_id.is_some() {
            self.detail_open_id = None;
            self.audio.play(UiSound::Back, &self.config.audio);
        }

        let nav_events = self.gamepad.poll(self.config.gamepad_enabled, focused);
        for ev in nav_events {
            match ev {
                NavEvent::ToggleImmersive if !modal_open => {
                    self.immersive_mode = !self.immersive_mode;
                    self.quick_menu_open = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.immersive_mode));
                    self.audio.play(UiSound::Tab, &self.config.audio);
                }
                NavEvent::Left if !modal_open && !self.quick_menu_open => {
                    if !filtered_indices.is_empty() {
                        self.immersive_focus = self.immersive_focus.saturating_sub(1);
                        if !self.immersive_mode {
                            let id = self.library.games[filtered_indices[self.immersive_focus]]
                                .id
                                .clone();
                            self.selected_game_id = Some(id);
                        }
                        self.audio.play(UiSound::Hover, &self.config.audio);
                    }
                }
                NavEvent::Right if !modal_open && !self.quick_menu_open => {
                    if !filtered_indices.is_empty() {
                        self.immersive_focus =
                            (self.immersive_focus + 1).min(filtered_indices.len() - 1);
                        if !self.immersive_mode {
                            let id = self.library.games[filtered_indices[self.immersive_focus]]
                                .id
                                .clone();
                            self.selected_game_id = Some(id);
                        }
                        self.audio.play(UiSound::Hover, &self.config.audio);
                    }
                }
                NavEvent::Confirm if !modal_open && !self.quick_menu_open => {
                    if self.immersive_mode {
                        if let Some(&gi) = filtered_indices.get(self.immersive_focus) {
                            let id = self.library.games[gi].id.clone();
                            self.launch_by_id(&id, ctx);
                        }
                    } else if let Some(sid) = self.selected_game_id.clone() {
                        self.launch_by_id(&sid, ctx);
                    }
                }
                NavEvent::Back => {
                    if self.roulette.open {
                        self.roulette.open = false;
                    } else if self.info_open_id.is_some() {
                        self.info_open_id = None;
                    } else if self.palette_open {
                        self.palette_open = false;
                    } else if self.quick_menu_open {
                        self.quick_menu_open = false;
                    } else if self.detail_open_id.is_some() {
                        self.detail_open_id = None;
                    } else if self.immersive_mode {
                        self.immersive_mode = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                    }
                    self.audio.play(UiSound::Back, &self.config.audio);
                }
                NavEvent::Favorite if !modal_open && !self.quick_menu_open => {
                    let target = if self.immersive_mode {
                        filtered_indices
                            .get(self.immersive_focus)
                            .map(|&gi| self.library.games[gi].id.clone())
                    } else {
                        self.selected_game_id.clone()
                    };
                    if let Some(id) = target {
                        self.toggle_fav_by_id(&id);
                    }
                }
                NavEvent::QuickMenu => {
                    if self.immersive_mode {
                        if !modal_open {
                            self.quick_menu_open = !self.quick_menu_open;
                            self.audio.play(UiSound::Tab, &self.config.audio);
                        }
                    } else if !other_modal_open {
                        self.palette_open = !self.palette_open;
                        if self.palette_open {
                            self.palette_selected_idx = 0;
                            self.palette_query.clear();
                        }
                        self.audio.play(UiSound::Tab, &self.config.audio);
                    }
                }
                NavEvent::Search if !other_modal_open => {
                    self.palette_open = true;
                    self.palette_selected_idx = 0;
                    self.palette_query.clear();
                    self.audio.play(UiSound::ModalOpen, &self.config.audio);
                }
                NavEvent::TabNext if !modal_open => self.cycle_tab(1),
                NavEvent::TabPrev if !modal_open => self.cycle_tab(-1),
                NavEvent::Up if !modal_open && !self.quick_menu_open && !filtered_indices.is_empty() => {
                    let step = if self.immersive_mode { 1 } else { 4 };
                    self.immersive_focus = self.immersive_focus.saturating_sub(step);
                    if !self.immersive_mode {
                        let id = self.library.games[filtered_indices[self.immersive_focus]]
                            .id
                            .clone();
                        self.selected_game_id = Some(id);
                    }
                    self.audio.play(UiSound::Hover, &self.config.audio);
                }
                NavEvent::Down if !modal_open && !self.quick_menu_open && !filtered_indices.is_empty() => {
                    let step = if self.immersive_mode { 1 } else { 4 };
                    self.immersive_focus =
                        (self.immersive_focus + step).min(filtered_indices.len() - 1);
                    if !self.immersive_mode {
                        let id = self.library.games[filtered_indices[self.immersive_focus]]
                            .id
                            .clone();
                        self.selected_game_id = Some(id);
                    }
                    self.audio.play(UiSound::Hover, &self.config.audio);
                }
                NavEvent::PageNext if !modal_open && !self.immersive_mode => {
                    self.page = match self.page {
                        ActivePage::Library => ActivePage::DriveRadar,
                        ActivePage::DriveRadar => ActivePage::Profile,
                        ActivePage::Profile => ActivePage::Overlay,
                        ActivePage::Overlay => ActivePage::Settings,
                        ActivePage::Settings => ActivePage::AppSettings,
                        ActivePage::AppSettings => ActivePage::Library,
                    };
                    self.audio.play(UiSound::Tab, &self.config.audio);
                }
                NavEvent::PagePrev if !modal_open && !self.immersive_mode => {
                    self.page = match self.page {
                        ActivePage::Library => ActivePage::AppSettings,
                        ActivePage::DriveRadar => ActivePage::Library,
                        ActivePage::Profile => ActivePage::DriveRadar,
                        ActivePage::Overlay => ActivePage::Profile,
                        ActivePage::Settings => ActivePage::Overlay,
                        ActivePage::AppSettings => ActivePage::Settings,
                    };
                    self.audio.play(UiSound::Tab, &self.config.audio);
                }
                _ => {}
            }
        }
    }

    fn cycle_tab(&mut self, dir: i32) {
        let tabs = [
            LibraryViewTab::All,
            LibraryViewTab::Favorites,
            LibraryViewTab::Pinned,
            LibraryViewTab::Recent,
        ];
        let cur = tabs.iter().position(|t| *t == self.active_tab).unwrap_or(0) as i32;
        let next = (cur + dir).rem_euclid(tabs.len() as i32) as usize;
        self.active_tab = tabs[next].clone();
        self.immersive_focus = 0;
        self.audio.play(UiSound::Tab, &self.config.audio);
    }
}

#[cfg(windows)]
fn set_windows_autostart(enable: bool) -> Result<(), String> {
    use winreg::RegKey;
    use winreg::enums::*;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(|e| format!("Registry error: {e}"))?;
    if enable {
        let exe = std::env::current_exe().map_err(|e| format!("Failed locating exe: {e}"))?;
        let val = format!("\"{}\" --background", exe.display());
        key.set_value("OLauncher", &val)
            .map_err(|e| format!("Failed setting Run key: {e}"))?;
    } else {
        let _ = key.delete_value("OLauncher");
    }
    Ok(())
}

/// Older builds registered autostart without `--background`, which popped the full window open
/// at every logon. Upgrade only entries that point at this exact executable, so a dev build can
/// never hijack an installed copy's entry.
#[cfg(windows)]
fn migrate_autostart_to_background() {
    use winreg::RegKey;
    use winreg::enums::*;
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        KEY_READ | KEY_WRITE,
    ) else {
        return;
    };
    let old = format!("\"{}\"", exe.display());
    if key.get_value::<String, _>("OLauncher").ok().as_deref() == Some(old.as_str()) {
        let _ = key.set_value("OLauncher", &format!("{old} --background"));
    }
}

#[cfg(not(windows))]
fn migrate_autostart_to_background() {}

#[cfg(not(windows))]
fn set_windows_autostart(_enable: bool) -> Result<(), String> {
    Err("Autostart is only supported on Windows.".to_string())
}

impl eframe::App for OLauncherApp {
    /// Runs before every `ui` call and, crucially, also while the window is hidden in the tray
    /// (eframe 0.38 skips `ui` entirely for hidden windows). Everything that must keep working
    /// while hidden lives here: tray commands, the global hotkey, close-to-tray, process
    /// reaping (playtime), background jobs and saves.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (focused, close_req) = ctx.input(|i| (i.focused, i.viewport().close_requested()));

        // eframe always shows the first frame; for `--background` launches hide it again.
        if self.background_hide_frames > 0 {
            self.background_hide_frames -= 1;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.request_repaint();
        }

        // Close-to-tray interception (enters True Sleep Mode to drop RAM footprint)
        if close_req && self.config.close_to_tray && !self.allow_real_quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden_to_tray = true;
            if self.config.sleep_mode_when_hidden {
                self.art.clear_memory_cache();
                trim_working_set();
                self.sleeping_low_ram = true;
            }
        }

        self.poll_tray_and_sleep(ctx, focused);

        if self.hidden_to_tray {
            // Keep the lightweight bookkeeping alive while hidden: reap exited game processes
            // (so playtime is measured at the real exit time, not when the window returns),
            // finish scans/updates, and flush saves.
            self.poll_background(ctx);
            ctx.request_repaint_after(Duration::from_millis(1500));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.1);
        self.last_frame = now;
        let time = self.start_time.elapsed().as_secs_f32();

        let (focused, screen, pointer_pos, had_pointer_move) = ctx.input(|i| {
            (
                i.focused,
                i.content_rect(),
                i.pointer.hover_pos(),
                i.pointer.delta().length_sq() > 0.25,
            )
        });

        // Tray/sleep handling lives in `App::logic`, which eframe keeps calling while the
        // window is hidden. While hidden no UI is drawn here.
        if self.hidden_to_tray {
            return;
        }

        if !self.immersive_mode && screen.width() >= 800.0 && screen.height() >= 500.0 {
            self.last_window_size = screen.size();
        }

        self.poll_background(ctx);
        if self.font_dirty {
            install_fonts_with_selection(ctx, &self.config.font_id);
            self.font_dirty = false;
            self.theme_dirty = true;
        }
        if self.theme_dirty {
            apply_theme_to_ctx(ctx, &self.config.theme);
            self.theme_dirty = false;
        }

        self.refresh_caches();
        let filtered_buf = std::mem::take(&mut self.cached_filtered);
        self.handle_shortcuts_and_gamepad(ctx, &filtered_buf, focused);
        self.cached_filtered = filtered_buf;
        self.refresh_caches();

        // Background shader + particles layer
        let pointer_norm = pointer_pos
            .map(|p| {
                [
                    (p.x / screen.width().max(1.0)).clamp(0.0, 1.0),
                    (p.y / screen.height().max(1.0)).clamp(0.0, 1.0),
                ]
            })
            .unwrap_or([0.5, 0.5]);

        let bg_painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::unique("olauncher_bg_shader"),
        ));
        let cur_hero = [
            self.hero_tint_current[0].round().clamp(0.0, 255.0) as u8,
            self.hero_tint_current[1].round().clamp(0.0, 255.0) as u8,
            self.hero_tint_current[2].round().clamp(0.0, 255.0) as u8,
        ];
        paint_backdrop(
            &bg_painter,
            BackdropParams {
                rect: screen,
                time,
                theme: &self.config.theme,
                effects: &self.config.effects,
                hero_tint: cur_hero,
                hero_blend: self.hero_tint_blend,
                pointer_norm,
                shader_ready: self.shader_ready,
            },
        );
        self.particles.update_and_paint(
            &bg_painter,
            screen,
            dt,
            time,
            &self.config.theme,
            &self.config.effects,
        );

        let mut target_hero_tint: Option<[u8; 3]> = None;
        let cur_lvl = level_from_xp(self.profile.xp).level;

        if self.immersive_mode {
            let (act, tint) = render_immersive_view(
                ui,
                &mut self.config,
                &self.library.games,
                &self.cached_filtered,
                &mut self.immersive_focus,
                &mut self.immersive_scroll,
                &mut self.active_tab,
                &mut self.quick_menu_open,
                &self.running_ids,
                self.gamepad.connected_name(),
                dt,
                &mut self.art,
            );
            target_hero_tint = tint;
            if act.dirty_config {
                self.config_dirty = true;
                self.theme_dirty = true;
            }
            if let Some(id) = act.launch_game {
                self.launch_by_id(&id, ctx);
            }
            if let Some(id) = act.toggle_fav {
                self.toggle_fav_by_id(&id);
            }
            if let Some(id) = act.open_info {
                self.open_game_info(&id, false);
            }
            if let Some(id) = act.open_detail {
                self.selected_game_id = Some(id.clone());
                self.detail_open_id = Some(id);
            }
            if act.start_scan {
                self.start_scan();
            }
            if act.toggle_overlay {
                if let Ok(mut g) = self.overlay_shared.lock() {
                    g.config = self.config.overlay.clone();
                    g.toggle_request = g.toggle_request.wrapping_add(1);
                }
                self.audio.play(UiSound::Toggle, &self.config.audio);
            }
            if act.open_profile {
                self.page = ActivePage::Profile;
            }
            if act.open_settings {
                self.page = ActivePage::Settings;
            }
            if act.exit_immersive {
                self.immersive_mode = false;
                self.quick_menu_open = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                self.audio.play(UiSound::Back, &self.config.audio);
            }
            if act.quit_app {
                self.allow_real_quit = true;
                self.flush_saves();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else {
            let theme = self.config.theme.clone();
            egui::Panel::top("top_chrome")
                .exact_size(50.0)
                .frame(
                    egui::Frame::new()
                        .fill(rgba(theme.surface, 0.72))
                        .stroke(Stroke::new(
                            1.0,
                            rgba(theme.border, theme.border_opacity * 0.45),
                        ))
                        .inner_margin(egui::Margin::symmetric(18, 0)),
                )
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        let (dot_r, _) =
                            ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                        ui.painter().circle_stroke(
                            dot_r.center(),
                            6.5,
                            Stroke::new(2.0, rgb(theme.accent)),
                        );
                        ui.painter().circle_filled(
                            dot_r.center(),
                            2.2,
                            rgb(theme.accent_secondary),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("OLauncher")
                                .font(semi_font(16.0))
                                .color(rgb(theme.text)),
                        );
                        ui.add_space(10.0);
                        let compact_nav = ctx.content_rect().width() < 1040.0;
                        if pill_button(
                            ui,
                            "Library",
                            self.page == ActivePage::Library,
                            &theme,
                            None,
                        )
                        .clicked()
                        {
                            self.page = ActivePage::Library;
                            self.audio.play(UiSound::Tab, &self.config.audio);
                        }
                        if pill_button(
                            ui,
                            if compact_nav { "Radar" } else { "Drive Radar" },
                            self.page == ActivePage::DriveRadar,
                            &theme,
                            Some([246, 198, 86]),
                        )
                        .clicked()
                        {
                            self.page = ActivePage::DriveRadar;
                            self.drives = enumerate_drives();
                            self.audio.play(UiSound::Tab, &self.config.audio);
                        }
                        if pill_button(
                            ui,
                            &if compact_nav {
                                format!("Lv.{cur_lvl}")
                            } else {
                                format!("Profile · Lv.{cur_lvl}")
                            },
                            self.page == ActivePage::Profile,
                            &theme,
                            Some(theme.accent_secondary),
                        )
                        .clicked()
                        {
                            self.page = ActivePage::Profile;
                            self.audio.play(UiSound::Tab, &self.config.audio);
                        }
                        if pill_button(
                            ui,
                            "Customize",
                            self.page == ActivePage::Settings,
                            &theme,
                            None,
                        )
                        .clicked()
                        {
                            self.page = ActivePage::Settings;
                            self.saved_themes = self.storage.list_custom_themes();
                            self.audio.play(UiSound::Tab, &self.config.audio);
                        }
                        if pill_button(
                            ui,
                            if compact_nav { "Overlay" } else { "Overlay · Beta" },
                            self.page == ActivePage::Overlay,
                            &theme,
                            Some(theme.accent_secondary),
                        )
                        .clicked()
                        {
                            self.page = ActivePage::Overlay;
                            self.audio.play(UiSound::Tab, &self.config.audio);
                        }
                        if pill_button(ui, "Roulette", self.roulette.open, &theme, None).clicked() {
                            self.roulette.open = true;
                            self.audio.play(UiSound::ModalOpen, &self.config.audio);
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let has_update = matches!(
                                self.update_phase,
                                UpdatePhase::Available(_) | UpdatePhase::Ready { .. }
                            );
                            let gear_resp = icon_button(
                                ui,
                                IconKind::Gear,
                                if has_update {
                                    "Settings & Updates (Update available!)"
                                } else {
                                    "Settings & Updates (Ctrl+,)"
                                },
                                30.0,
                                self.page == ActivePage::AppSettings,
                                &theme,
                            );
                            if has_update {
                                let dot = egui::Pos2::new(
                                    gear_resp.rect.right() - 5.0,
                                    gear_resp.rect.top() + 5.0,
                                );
                                ui.painter().circle_filled(dot, 3.8, rgb([106, 240, 178]));
                            }
                            if gear_resp.clicked() {
                                self.page = ActivePage::AppSettings;
                                self.cached_art_bytes = self.storage.art_cache_size_bytes();
                                self.audio.play(UiSound::Tab, &self.config.audio);
                            }
                            if icon_button(
                                ui,
                                IconKind::Expand,
                                "Enter Immersive Big Picture Mode (F11)",
                                30.0,
                                false,
                                &theme,
                            )
                            .clicked()
                            {
                                self.immersive_mode = true;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                                self.profile.total_immersive_entries =
                                    self.profile.total_immersive_entries.saturating_add(1);
                                self.profile_dirty = true;
                                self.check_progression();
                                self.audio.play(UiSound::Tab, &self.config.audio);
                            }
                            if icon_button(
                                ui,
                                IconKind::Volume(self.config.audio.enabled),
                                if self.config.audio.enabled {
                                    "Mute UI Audio"
                                } else {
                                    "Unmute UI Audio"
                                },
                                30.0,
                                false,
                                &theme,
                            )
                            .clicked()
                            {
                                self.config.audio.enabled = !self.config.audio.enabled;
                                self.config_dirty = true;
                            }
                            if icon_button(
                                ui,
                                IconKind::Search,
                                "Command Palette (Ctrl+K)",
                                30.0,
                                false,
                                &theme,
                            )
                            .clicked()
                            {
                                self.palette_open = true;
                                self.palette_selected_idx = 0;
                                self.palette_query.clear();
                                self.profile.total_palette_uses =
                                    self.profile.total_palette_uses.saturating_add(1);
                                self.profile_dirty = true;
                                self.audio.play(UiSound::ModalOpen, &self.config.audio);
                            }
                            if let Some(gp) = self.gamepad.connected_name() {
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::hover());
                                paint_icon(
                                    ui.painter(),
                                    r.center(),
                                    15.0,
                                    IconKind::Gamepad,
                                    rgb(theme.accent),
                                );
                                resp.on_hover_text(format!("Gamepad connected: {gp}"));
                            }
                        });
                    });
                });

            if self.config.show_status_bar {
                egui::Panel::bottom("status_bar")
                    .exact_size(26.0)
                    .frame(
                        egui::Frame::new()
                            .fill(rgba(theme.surface, 0.72))
                            .stroke(Stroke::new(
                                0.8,
                                rgba(theme.border, theme.border_opacity * 0.35),
                            ))
                            .inner_margin(egui::Margin::symmetric(16, 0)),
                    )
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} games  ·  {} drives  ·  RAM {:.1} MB  ·  {} textures",
                                    self.library.games.len(),
                                    self.drives.len(),
                                    self.cached_ram_mb,
                                    self.art.loaded_count(),
                                ))
                                .font(mono_font(10.0))
                                .color(rgb(theme.text_muted)),
                            );
                            if let Some(ref bp) = self.backfill_progress {
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Art backfill {}/{} ({})",
                                        bp.done, bp.total, bp.updated
                                    ))
                                    .font(mono_font(10.0))
                                    .color(rgb(theme.accent)),
                                )
                                .on_hover_text(format!("Checking: {}", bp.current_title));
                            }
                            if let Some(active) = self.running_procs.first() {
                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new(format!("RUNNING: {}", active.info.title))
                                        .font(mono_font(10.0))
                                        .color(rgb([106, 250, 174])),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{}  ·  {}",
                                            self.config.gpu_backend.label(),
                                            theme.preset_name
                                        ))
                                        .font(mono_font(10.0))
                                        .color(rgba(theme.text_muted, 0.8)),
                                    );
                                },
                            );
                        });
                    });
            }

            match self.page {
                ActivePage::Library => {
                    let mut actions = LibraryActions::default();
                    let show_sidebar_now = self.config.show_sidebar
                        && !(screen.width() < 1040.0 && self.detail_open_id.is_some());
                    if show_sidebar_now {
                        egui::Panel::left("library_sidebar")
                            .default_size(214.0)
                            .min_size(176.0)
                            .max_size(280.0)
                            .frame(
                                egui::Frame::new()
                                    .fill(rgba(theme.surface, 0.56))
                                    .stroke(Stroke::new(
                                        1.0,
                                        rgba(theme.border, theme.border_opacity * 0.35),
                                    ))
                                    .inner_margin(egui::Margin::symmetric(10, 10)),
                            )
                            .show(ui, |ui| {
                                let prev_tab = self.active_tab.clone();
                                render_sidebar(
                                    ui,
                                    &self.config,
                                    &self.cached_stats,
                                    &self.cached_sp_counts,
                                    &self.drives,
                                    &mut self.active_tab,
                                    &mut actions,
                                );
                                if self.active_tab != prev_tab {
                                    self.audio.play(UiSound::Tab, &self.config.audio);
                                }
                            });
                    }

                    if let Some(open_id) = self.detail_open_id.clone() {
                        self.sync_detail_draft(&open_id);
                        if let Some(pos) = self.library.games.iter().position(|g| g.id == open_id) {
                            let mut close_it = false;
                            let mut do_launch = false;
                            let mut do_folder = false;
                            let mut do_shortcut = false;
                            let mut do_info = false;
                            let mut do_cleanup = false;
                            let mut do_fetch = false;
                            let mut do_pick_cover = false;
                            let mut do_pick_hero = false;
                            let mut do_pick_logo = false;
                            let mut do_toggle_queue = false;
                            let mut do_pick_save_dir = false;
                            let mut do_vault_snap = false;
                            let mut do_vault_verify: Option<String> = None;
                            let mut do_vault_restore: Option<String> = None;
                            let mut do_open_config_lab = false;
                            let mut do_remove = false;
                            let is_running = self.running_ids.contains(&open_id);
                            let has_key = !self.config.steamgriddb_api_key.trim().is_empty();
                            let in_play_next = self
                                .config
                                .play_next_queue
                                .iter()
                                .any(|qid| qid == &open_id);

                            egui::Panel::right("detail_drawer")
                                .exact_size((screen.width() * 0.32).clamp(280.0, 342.0))
                                .frame(
                                    egui::Frame::new()
                                        .fill(rgba(theme.surface, 0.90))
                                        .stroke(Stroke::new(
                                            1.0,
                                            rgba(theme.border, theme.border_opacity * 0.6),
                                        ))
                                        .inner_margin(egui::Margin::same(16)),
                                )
                                .show(ui, |ui| {
                                    if self.detail_cached_id.as_deref() != Some(&open_id) {
                                        self.detail_auto_variants.clear();
                                        self.detail_captures.clear();
                                        self.detail_cached_id = Some(open_id.clone());
                                        self.detail_manifest =
                                            load_manifest(&self.storage.root, &open_id);
                                        let g_clone = self.library.games[pos].clone();
                                        let gid_clone = open_id.clone();
                                        let (tx, rx) = unbounded();
                                        self.detail_async_rx = Some(rx);
                                        thread::spawn(move || {
                                            let vars = detect_auto_variants(&g_clone);
                                            let caps = find_game_captures(&g_clone);
                                            let _ = tx.send((gid_clone, vars, caps));
                                        });
                                    }
                                    let game = &mut self.library.games[pos];
                                    let da = render_detail_drawer(
                                        ui,
                                        game,
                                        &self.config.collections,
                                        is_running,
                                        has_key,
                                        in_play_next,
                                        &self.detail_manifest,
                                        &self.detail_auto_variants,
                                        &self.detail_captures,
                                        &mut self.detail_tags_draft,
                                        &mut self.detail_confirm_delete,
                                        self.config.confirm_before_delete,
                                        &mut self.art,
                                        &theme,
                                    );
                                    close_it = da.close;
                                    do_launch = da.launch;
                                    do_folder = da.open_folder;
                                    do_shortcut = da.create_shortcut;
                                    do_info = da.open_info;
                                    do_cleanup = da.open_cleanup;
                                    do_fetch = da.fetch_sgdb;
                                    do_pick_cover = da.pick_cover;
                                    do_pick_hero = da.pick_hero;
                                    do_pick_logo = da.pick_logo;
                                    do_toggle_queue = da.toggle_play_next;
                                    do_pick_save_dir = da.pick_save_dir;
                                    do_vault_snap = da.vault_snapshot;
                                    do_vault_verify = da.vault_verify;
                                    do_vault_restore = da.vault_restore;
                                    do_open_config_lab = da.open_config_lab;
                                    do_remove = da.remove_entry;
                                    if let Some(v) = da.launch_variant {
                                        // Store temporarily in local via direct launch below
                                        self.launch_variant_for(&open_id, &v, ctx);
                                    }
                                    if da.add_variant_exe
                                        && let Some(p) = rfd::FileDialog::new()
                                            .add_filter("Executable", &["exe", "bat", "cmd"])
                                            .pick_file()
                                    {
                                        let name = p
                                            .file_stem()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("Custom")
                                            .to_string();
                                        let cwd = p
                                            .parent()
                                            .map(|d| d.to_string_lossy().to_string())
                                            .unwrap_or_default();
                                        let g = &mut self.library.games[pos];
                                        g.launch_variants.push(LaunchVariant {
                                            name,
                                            exe_path: p.to_string_lossy().to_string(),
                                            args: String::new(),
                                            cwd,
                                        });
                                        g.active_variant = Some(g.launch_variants.len() - 1);
                                        self.mark_library_dirty();
                                    }
                                    if let Some(cap) = da.open_capture {
                                        let _ = open::that(cap);
                                    }
                                    if da.dirty_library {
                                        self.mark_library_dirty();
                                    }
                                });

                            if do_launch {
                                self.launch_by_id(&open_id, ctx);
                            }
                            if do_info {
                                self.open_game_info(&open_id, false);
                            }
                            if do_cleanup {
                                self.open_cleanup_for(&open_id);
                            }
                            if do_folder
                                && let Err(e) = open_install_folder(&self.library.games[pos])
                            {
                                self.audio.play(UiSound::Error, &self.config.audio);
                                self.toast_err(e);
                            }
                            if do_shortcut {
                                let game_clone = self.library.games[pos].clone();
                                let tx = self.shortcut_tx.clone();
                                self.toast(format!(
                                    "Creating shortcut for {}...",
                                    game_clone.title
                                ));
                                thread::spawn(move || {
                                    let _ = tx.send(create_desktop_shortcut(&game_clone));
                                });
                            }
                            if do_fetch {
                                self.request_fetch_sgdb(&open_id);
                            }
                            if do_pick_cover
                                && let Some(p) = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                                    .pick_file()
                            {
                                self.library.games[pos].cover_path =
                                    Some(p.to_string_lossy().to_string());
                                self.art.invalidate_game(&open_id);
                                self.mark_library_dirty();
                            }
                            if do_pick_hero
                                && let Some(p) = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                                    .pick_file()
                            {
                                self.library.games[pos].hero_path =
                                    Some(p.to_string_lossy().to_string());
                                self.art.invalidate_game(&open_id);
                                self.mark_library_dirty();
                            }
                            if do_pick_logo
                                && let Some(p) = rfd::FileDialog::new()
                                    .add_filter("Transparent Logos", &["png", "webp"])
                                    .pick_file()
                            {
                                self.library.games[pos].logo_path =
                                    Some(p.to_string_lossy().to_string());
                                self.art.invalidate_game(&open_id);
                                self.mark_library_dirty();
                            }
                            if do_toggle_queue {
                                if let Some(qi) = self
                                    .config
                                    .play_next_queue
                                    .iter()
                                    .position(|id| id == &open_id)
                                {
                                    self.config.play_next_queue.remove(qi);
                                    self.toast("Removed from Play Next queue.");
                                } else {
                                    self.config.play_next_queue.push(open_id.clone());
                                    self.toast("Added to Play Next queue.");
                                }
                                self.config_dirty = true;
                                self.sp_version = self.sp_version.wrapping_add(1);
                                self.audio.play(UiSound::Toggle, &self.config.audio);
                            }
                            if do_pick_save_dir
                                && let Some(dir) = rfd::FileDialog::new().pick_folder()
                            {
                                self.library.games[pos].save_dir =
                                    dir.to_string_lossy().to_string();
                                self.library.games[pos].save_dir_confirmed = false;
                                self.mark_library_dirty();
                            }
                            if do_vault_snap && self.vault_op_rx.is_none() {
                                let g = &self.library.games[pos];
                                let data_dir = self.storage.root.clone();
                                let ol_root = self.storage.root.clone();
                                let gid = open_id.clone();
                                let save_dir = PathBuf::from(&g.save_dir);
                                let sync_dir = (!self.config.save_vault_sync_dir.trim().is_empty())
                                    .then(|| PathBuf::from(self.config.save_vault_sync_dir.trim()));
                                let (tx, rx) = unbounded();
                                self.vault_op_rx = Some(rx);
                                thread::spawn(move || {
                                    let res = create_snapshot(
                                        &data_dir,
                                        &ol_root,
                                        &gid,
                                        &save_dir,
                                        "Manual Snapshot",
                                        false,
                                        sync_dir.as_deref(),
                                    )
                                    .map(|s| {
                                        format!("Vault snapshot saved ({} files).", s.file_count)
                                    });
                                    let _ = tx.send(res);
                                });
                            }
                            if let Some(snap_id) = do_vault_verify
                                && self.vault_op_rx.is_none()
                                && let Some(snap) = self
                                    .detail_manifest
                                    .snapshots
                                    .iter()
                                    .find(|s| s.id == snap_id)
                                    .cloned()
                            {
                                let data_dir = self.storage.root.clone();
                                let (tx, rx) = unbounded();
                                self.vault_op_rx = Some(rx);
                                thread::spawn(move || {
                                    let res = verify_snapshot(&data_dir, &snap)
                                        .map(|()| "Vault snapshot SHA-256 verification passed!".to_string());
                                    let _ = tx.send(res);
                                });
                            }
                            if let Some(snap_id) = do_vault_restore
                                && self.vault_op_rx.is_none()
                            {
                                let data_dir = self.storage.root.clone();
                                let ol_root = self.storage.root.clone();
                                let gid = open_id.clone();
                                let (tx, rx) = unbounded();
                                self.vault_op_rx = Some(rx);
                                thread::spawn(move || {
                                    let res = restore_snapshot(
                                        &data_dir, &ol_root, &gid, &snap_id, false,
                                    )
                                    .map(|_| {
                                        "Save restored (pre-restore safety backup created)."
                                            .to_string()
                                    });
                                    let _ = tx.send(res);
                                });
                            }
                            if do_open_config_lab {
                                let g = &self.library.games[pos];
                                let title = g.title.clone();
                                let install = g.install_dir.as_deref().map(PathBuf::from);
                                self.config_lab_open = true;
                                self.config_lab_game_title = title.clone();
                                self.config_lab_files.clear();
                                self.config_lab_selected = None;
                                self.config_lab_orig_text.clear();
                                self.config_lab_raw_draft.clear();
                                self.config_lab_ini_entries.clear();
                                self.config_lab_ini_drafts.clear();
                                self.config_lab_error = None;
                                let (tx, rx) = unbounded();
                                self.config_lab_rx = Some(rx);
                                thread::spawn(move || {
                                    let _ = tx.send(discover_game_configs(
                                        &title,
                                        install.as_deref(),
                                    ));
                                });
                            }
                            if do_remove {
                                self.library.games.remove(pos);
                                self.detail_open_id = None;
                                self.detail_tags_game_id = None;
                                self.selected_game_id = None;
                                self.mark_library_dirty();
                                self.audio.play(UiSound::Cleanup, &self.config.audio);
                                self.toast("Removed custom entry.");
                            } else if close_it {
                                self.detail_open_id = None;
                                self.detail_tags_game_id = None;
                                self.audio.play(UiSound::Back, &self.config.audio);
                            }
                        }
                    }

                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 12)))
                        .show(ui, |ui| {
                            let prev_sort = self.config.sort_mode;
                            let prev_density = self.config.density;
                            render_library_main(
                                ui,
                                &mut self.config,
                                &self.cached_filtered,
                                &self.library.games,
                                self.selected_game_id.as_deref(),
                                &self.running_ids,
                                &mut self.search_query,
                                &mut self.search_focus_req,
                                &mut self.quick_filter,
                                self.scan_done_rx.is_some(),
                                self.backfill_job.is_some(),
                                &mut self.art,
                                &mut actions,
                            );
                            if self.config.sort_mode != prev_sort
                                || self.config.density != prev_density
                            {
                                self.config_dirty = true;
                                self.audio.play(UiSound::Filter, &self.config.audio);
                            }
                        });

                    if actions.sound_filter {
                        self.audio.play(UiSound::Filter, &self.config.audio);
                    }
                    if actions.hovered_game_id != self.last_hovered_id {
                        if actions.hovered_game_id.is_some() {
                            self.audio.play(UiSound::Hover, &self.config.audio);
                        }
                        self.last_hovered_id = actions.hovered_game_id.clone();
                    }
                    if let Some(hid) = actions
                        .hovered_game_id
                        .as_ref()
                        .or(self.selected_game_id.as_ref())
                        && let Some(g) = self.library.games.iter().find(|g| g.id == *hid)
                    {
                        target_hero_tint = Some(mix_rgb(theme.accent, g.source.badge_rgb(), 0.5));
                    }

                    if let Some(id) = actions.select_game {
                        self.selected_game_id = Some(id);
                        self.audio.play(UiSound::Select, &self.config.audio);
                    }
                    if let Some(id) = actions.open_detail {
                        self.detail_open_id = Some(id);
                    }
                    if let Some(id) = actions.open_info {
                        self.open_game_info(&id, false);
                    }
                    if let Some(id) = actions.open_cleanup {
                        self.open_cleanup_for(&id);
                    }
                    if let Some(id) = actions.fetch_sgdb {
                        self.request_fetch_sgdb(&id);
                    }
                    if let Some(id) = actions.launch_game {
                        self.launch_by_id(&id, ctx);
                    }
                    if let Some(id) = actions.toggle_fav {
                        self.toggle_fav_by_id(&id);
                    }
                    if let Some(id) = actions.toggle_pin
                        && let Some(g) = self.library.games.iter_mut().find(|g| g.id == id)
                    {
                        g.pinned = !g.pinned;
                        self.mark_library_dirty();
                        self.audio.play(UiSound::Toggle, &self.config.audio);
                        self.check_progression();
                    }
                    if let Some(id) = actions.toggle_hide {
                        let mut toast_msg = None;
                        if let Some(g) = self.library.games.iter_mut().find(|g| g.id == id) {
                            g.hidden = !g.hidden;
                            toast_msg = Some(if g.hidden {
                                "Hidden from library."
                            } else {
                                "Restored to library."
                            });
                            self.mark_library_dirty();
                        }
                        if let Some(msg) = toast_msg {
                            self.audio.play(UiSound::Toggle, &self.config.audio);
                            self.toast(msg);
                        }
                    }
                    if let Some(id) = actions.open_folder
                        && let Some(g) = self.library.games.iter().find(|g| g.id == id)
                        && let Err(e) = open_install_folder(g)
                    {
                        self.audio.play(UiSound::Error, &self.config.audio);
                        self.toast_err(e);
                    }
                    if let Some(cid) = actions.delete_collection {
                        self.config.collections.retain(|c| c.id != cid);
                        for g in &mut self.library.games {
                            g.collections.retain(|c| c != &cid);
                        }
                        if self.active_tab == LibraryViewTab::Collection(cid) {
                            self.active_tab = LibraryViewTab::All;
                        }
                        self.config_dirty = true;
                        self.mark_library_dirty();
                        self.toast("Deleted collection.");
                    }
                    if actions.open_smart_playlist_builder {
                        self.sp_builder_open = true;
                        self.sp_builder_name.clear();
                        self.sp_builder_rules.clear();
                        self.audio.play(UiSound::ModalOpen, &self.config.audio);
                    }
                    if let Some(spid) = actions.delete_smart_playlist {
                        self.config.smart_playlists.retain(|sp| sp.id != spid);
                        if self.active_tab == LibraryViewTab::SmartPlaylist(spid) {
                            self.active_tab = LibraryViewTab::All;
                        }
                        self.config_dirty = true;
                        self.sp_version = self.sp_version.wrapping_add(1);
                        self.toast("Deleted smart playlist.");
                    }
                    if actions.start_scan {
                        self.start_scan();
                    }
                    if actions.start_backfill {
                        self.start_backfill_manual();
                    }
                    if actions.open_add_game {
                        self.add_game_draft.open = true;
                        self.audio.play(UiSound::ModalOpen, &self.config.audio);
                    }
                    if actions.open_add_collection {
                        self.add_col_draft.open = true;
                        self.audio.play(UiSound::ModalOpen, &self.config.audio);
                    }
                }

                ActivePage::DriveRadar => {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 18)))
                        .show(ui, |ui| {
                            let rkey = (self.library_version, self.drives.len());
                            if self.cached_radar_key != rkey {
                                self.cached_radar =
                                    build_drive_radar(&self.drives, &self.library.games);
                                self.cached_radar_key = rkey;
                            }
                            let dact = render_drive_radar_view(
                                ui,
                                &self.cached_radar,
                                &self.drives,
                                &self.library.games,
                                &mut self.relocate_targets,
                                self.relocate_progress.as_ref(),
                                self.cached_vault_bytes,
                                &theme,
                            );
                            match dact {
                                DriveRadarAction::None => {}
                                DriveRadarAction::OpenCleanup(id) => self.open_cleanup_for(&id),
                                DriveRadarAction::InspectGame(id) => {
                                    self.open_game_info(&id, false)
                                }
                                DriveRadarAction::RelocateGame {
                                    game_id,
                                    target_drive,
                                } => {
                                    if let (Some(g), Some(d)) = (
                                        self.library
                                            .games
                                            .iter()
                                            .find(|g| g.id == game_id)
                                            .cloned(),
                                        self.drives
                                            .iter()
                                            .find(|d| d.letter.eq_ignore_ascii_case(&target_drive))
                                            .cloned(),
                                    ) {
                                        match start_relocate_job(g.clone(), d, &self.storage.root) {
                                            Ok(rx) => {
                                                self.relocate_rx = Some(rx);
                                                self.toast(format!(
                                                    "Relocating {} to {target_drive}...",
                                                    g.title
                                                ));
                                            }
                                            Err(e) => {
                                                self.audio.play(UiSound::Error, &self.config.audio);
                                                self.toast_err(e);
                                            }
                                        }
                                    }
                                }
                            }
                        });
                }

                ActivePage::Profile => {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 18)))
                        .show(ui, |ui| {
                            let pact = render_profile_view(
                                ui,
                                &mut self.profile_tab,
                                &mut self.profile,
                                &self.cached_snapshot,
                                &self.config,
                                &self.library.games,
                                &self.journal,
                                &mut self.blender,
                                self.ach_sync_rx.is_some(),
                                &mut self.ach_search,
                                &mut self.ach_status,
                                &mut self.ach_cat,
                                &mut self.ach_page,
                            );
                            if pact.dirty_profile {
                                self.mark_profile_dirty();
                            }
                            if pact.sound_toggle {
                                self.audio.play(UiSound::Toggle, &self.config.audio);
                            }
                            if pact.sound_filter {
                                self.audio.play(UiSound::Filter, &self.config.audio);
                            }
                            if pact.sync_achievements {
                                self.start_achievement_sync(false);
                            }
                            if pact.export_card {
                                self.export_profile_card();
                            }
                            if let Some(ctab) = pact.open_customize_tab {
                                self.page = ActivePage::Settings;
                                self.settings_tab = ctab;
                                self.audio.play(UiSound::Tab, &self.config.audio);
                            }
                            if pact.export_journal_csv
                                && let Some(p) = rfd::FileDialog::new()
                                    .set_file_name("olauncher_sessions.csv")
                                    .add_filter("CSV", &["csv"])
                                    .save_file()
                            {
                                match std::fs::write(&p, self.journal.export_csv()) {
                                    Ok(()) => self.toast(format!("Exported journal CSV to {}", p.display())),
                                    Err(e) => self.toast_err(format!("Failed exporting CSV: {e}")),
                                }
                            }
                            if pact.export_journal_json
                                && let Some(p) = rfd::FileDialog::new()
                                    .set_file_name("olauncher_sessions.json")
                                    .add_filter("JSON", &["json"])
                                    .save_file()
                            {
                                match self
                                    .journal
                                    .export_privacy_json()
                                    .and_then(|j| std::fs::write(&p, j).map_err(|e| e.to_string()))
                                {
                                    Ok(()) => self.toast(format!("Exported journal JSON to {}", p.display())),
                                    Err(e) => self.toast_err(format!("Failed exporting JSON: {e}")),
                                }
                            }
                            if let Some(summary) = pact.export_rewind {
                                match crate::ui::rewind_view::export_rewind_card_png(
                                    &summary,
                                    &self.profile.username,
                                    &self.config.theme,
                                ) {
                                    Ok(p) => self.toast(format!("Saved Rewind card to {}", p.display())),
                                    Err(e) => self.toast_err(e),
                                }
                            }
                            if pact.open_settings_tab {
                                self.page = ActivePage::AppSettings;
                                self.app_settings_tab = AppSettingsTab::ScannerIntegrations;
                                self.audio.play(UiSound::Tab, &self.config.audio);
                            }
                            if pact.back_to_library {
                                self.page = ActivePage::Library;
                                self.audio.play(UiSound::Back, &self.config.audio);
                            }
                        });
                }

                ActivePage::Overlay => {
                    let overlay_status = self
                        .overlay_shared
                        .lock()
                        .map(|g| g.status.clone())
                        .unwrap_or_default();
                    let overlay_hw = self
                        .overlay_shared
                        .lock()
                        .map(|g| g.hardware.clone())
                        .unwrap_or_default();
                    let selected_id = self.overlay_game_id.clone();
                    let og_key = (
                        self.library_version,
                        self.running_ids.len(),
                        selected_id.clone(),
                    );
                    if self.cached_overlay_games_key != og_key {
                        let mut idxs: Vec<usize> = self
                            .library
                            .games
                            .iter()
                            .enumerate()
                            .filter(|(_, g)| g.installed && !g.hidden)
                            .map(|(i, _)| i)
                            .collect();
                        if let Some(ref sid) = selected_id
                            && !idxs.iter().any(|&i| self.library.games[i].id == *sid)
                            && let Some(pos) =
                                self.library.games.iter().position(|g| g.id == *sid)
                        {
                            idxs.push(pos);
                        }
                        let running_ids_ref = &self.running_ids;
                        let games_ref = &self.library.games;
                        idxs.sort_by(|&a, &b| {
                            let ga = &games_ref[a];
                            let gb = &games_ref[b];
                            running_ids_ref
                                .contains(&gb.id)
                                .cmp(&running_ids_ref.contains(&ga.id))
                                .then_with(|| gb.last_played_epoch.cmp(&ga.last_played_epoch))
                                .then_with(|| ga.title.to_lowercase().cmp(&gb.title.to_lowercase()))
                        });
                        self.cached_overlay_games = idxs;
                        self.cached_overlay_games_key = og_key;
                    }
                    let tracked_label = self.running_procs.first().map(|p| p.info.title.clone());
                    let tools_dir_display = self
                        .storage
                        .root
                        .join("tools")
                        .to_string_lossy()
                        .to_string();
                    let tips_for_view: Option<OverlayTips> = selected_id
                        .as_ref()
                        .and_then(|id| self.overlay_tips.get(id).cloned());
                    let tips_loading = selected_id
                        .as_ref()
                        .is_some_and(|id| self.overlay_tips_loading.contains(id));
                    let pm_hint = self.overlay_pm_hint.clone();
                    let pm_downloading = self.overlay_pm_downloading;
                    let language_label = self.config.language.label();
                    let mut oact = OverlayActions::default();
                    {
                        let overlay_cfg = &mut self.config.overlay;
                        let overlay_tab = &mut self.overlay_tab;
                        let overlay_search = &mut self.overlay_game_search;
                        let games_slice = &self.library.games;
                        let game_indices = &self.cached_overlay_games;
                        let theme_ref = &self.config.theme;
                        egui::CentralPanel::default()
                            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 18)))
                            .show(ui, |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt("overlay_beta_scroll")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        let input = OverlayViewInput {
                                            games: games_slice,
                                            game_indices,
                                            selected_game_id: selected_id.as_deref(),
                                            tracked_label: tracked_label.as_deref(),
                                            status: &overlay_status,
                                            hardware: &overlay_hw,
                                            available: true,
                                            tips: tips_for_view.as_ref(),
                                            tips_loading,
                                            presentmon_downloading: pm_downloading,
                                            tools_dir: &tools_dir_display,
                                            presentmon_version_hint: &pm_hint,
                                            language_label,
                                        };
                                        oact = render_overlay_view(
                                            ui,
                                            overlay_cfg,
                                            overlay_tab,
                                            overlay_search,
                                            &input,
                                            theme_ref,
                                        );
                                    });
                            });
                    }
                    if oact.dirty_config {
                        self.config_dirty = true;
                        if let Ok(mut g) = self.overlay_shared.lock() {
                            g.config = self.config.overlay.clone();
                        }
                    }
                    if oact.sound_toggle {
                        self.audio.play(UiSound::Toggle, &self.config.audio);
                    }
                    if oact.sound_click {
                        self.audio.play(UiSound::Tab, &self.config.audio);
                    }
                    if let Some(id) = oact.select_game {
                        self.overlay_game_id = Some(id.clone());
                        self.overlay_tips_attempt.remove(&id);
                        self.start_overlay_tips_fetch(&id);
                    }
                    if oact.toggle_overlay {
                        if let Ok(mut g) = self.overlay_shared.lock() {
                            g.config = self.config.overlay.clone();
                            g.toggle_request = g.toggle_request.wrapping_add(1);
                        }
                        self.audio.play(UiSound::Toggle, &self.config.audio);
                    }
                    if oact.refresh_tips {
                        if let Some(id) = self.overlay_game_id.clone() {
                            self.overlay_tips_attempt.remove(&id);
                            self.start_overlay_tips_fetch(&id);
                        } else {
                            self.toast("Select a game to fetch tips.");
                        }
                    }
                    if oact.download_presentmon && !self.overlay_pm_downloading {
                        self.overlay_pm_downloading = true;
                        let tools_dir = self.storage.root.join("tools");
                        let tx = self.overlay_pm_tx.clone();
                        self.toast("Downloading PresentMon from GitHub...");
                        thread::spawn(move || {
                            let res = download_presentmon(&tools_dir)
                                .map(|(p, v)| (p.to_string_lossy().to_string(), v));
                            let _ = tx.send(res);
                        });
                    }
                    if oact.locate_presentmon
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("PresentMon executable", &["exe"])
                            .set_title("Locate PresentMon.exe")
                            .pick_file()
                    {
                        self.config.overlay.presentmon_path = path.to_string_lossy().to_string();
                        self.config_dirty = true;
                    }
                    if oact.clear_presentmon {
                        self.config.overlay.presentmon_path.clear();
                        self.config_dirty = true;
                    }
                    if let Some(url) = oact.open_url {
                        if !url.starts_with("https://") {
                            self.audio.play(UiSound::Error, &self.config.audio);
                            self.toast_err("Blocked a link that is not HTTPS.");
                        } else if let Err(e) = open::that(&url) {
                            self.audio.play(UiSound::Error, &self.config.audio);
                            self.toast_err(format!("Failed opening link: {e}"));
                        }
                    }
                    ctx.request_repaint_after(Duration::from_millis(250));
                }

                ActivePage::Settings => {
                    let best_streak = self.profile.best_streak;
                    let ach_cnt = self.profile.unlocked_achievements.len();
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 18)))
                        .show(ui, |ui| {
                            let sact = render_settings_view(
                                ui,
                                &mut self.settings_tab,
                                &mut self.config,
                                cur_lvl,
                                best_streak,
                                ach_cnt,
                                &self.saved_themes,
                                &self.storage,
                                &mut self.custom_theme_name,
                            );
                            if sact.dirty_config {
                                self.config_dirty = true;
                            }
                            if sact.theme_changed {
                                self.theme_dirty = true;
                            }
                            if sact.font_changed {
                                self.font_dirty = true;
                            }
                            if sact.refresh_themes {
                                self.saved_themes = self.storage.list_custom_themes();
                            }
                            if sact.sound_toggle {
                                self.audio.play(UiSound::Toggle, &self.config.audio);
                            }
                            if let Some(snd) = sact.test_sound {
                                self.audio.play(snd, &self.config.audio);
                            }
                            if let Some(t) = sact.track_theme
                                && push_unique_tracked(&mut self.profile.themes_tried, &t)
                            {
                                self.mark_profile_dirty();
                                self.check_progression();
                            }
                            if let Some(f) = sact.track_font
                                && push_unique_tracked(&mut self.profile.fonts_tried, &f)
                            {
                                self.mark_profile_dirty();
                                self.check_progression();
                            }
                            if let Some(c) = sact.track_cursor
                                && push_unique_tracked(&mut self.profile.cursors_tried, &c)
                            {
                                self.mark_profile_dirty();
                                self.check_progression();
                            }
                            if let Some(s) = sact.track_shader
                                && push_unique_tracked(&mut self.profile.shaders_tried, &s)
                            {
                                self.mark_profile_dirty();
                                self.check_progression();
                            }
                            if let Some(p) = sact.track_particle
                                && push_unique_tracked(&mut self.profile.particles_tried, &p)
                            {
                                self.mark_profile_dirty();
                                self.check_progression();
                            }
                            if let Some(a) = sact.track_audio
                                && push_unique_tracked(&mut self.profile.audio_profiles_tried, &a)
                            {
                                self.mark_profile_dirty();
                                self.check_progression();
                            }
                            if let Some(msg) = sact.toast {
                                self.toast(msg);
                            }
                            if sact.open_app_settings {
                                self.page = ActivePage::AppSettings;
                                self.cached_art_bytes = self.storage.art_cache_size_bytes();
                                self.audio.play(UiSound::Tab, &self.config.audio);
                            }
                            if sact.back_to_library {
                                self.page = ActivePage::Library;
                                self.audio.play(UiSound::Back, &self.config.audio);
                            }
                        });
                }

                ActivePage::AppSettings => {
                    let missing_art_cnt = self.cached_stats.missing_art_count;
                    let offline_cnt = self.cached_stats.offline_count;
                    let update_status = self.update_status_line();
                    let update_installed = crate::updater::is_installed_layout();
                    let update_ui = UpdateUiState {
                        version: env!("CARGO_PKG_VERSION"),
                        status: &update_status,
                        installed: update_installed,
                        busy: self.update_busy(),
                        can_install: update_installed
                            && matches!(self.update_phase, UpdatePhase::Ready { .. }),
                        can_download: matches!(self.update_phase, UpdatePhase::Available(_)),
                    };
                    let overlay_hotkey_ok = self
                        .overlay_shared
                        .lock()
                        .map(|g| g.status.hotkey_ok)
                        .unwrap_or(false);
                    let tray_hotkey_ok = self.tray.hotkey_ok();
                    let scan_running = self.scan_done_rx.is_some();
                    let mut aact = AppSettingsActions::default();
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 18)))
                        .show(ui, |ui| {
                            let inp = AppSettingsInput {
                                games: &self.library.games,
                                drives: &self.drives,
                                hw_profile: &self.hw_profile,
                                active_gpu_label: &self.active_gpu_label,
                                missing_art_count: missing_art_cnt,
                                offline_count: offline_cnt,
                                loaded_textures: self.art.loaded_count(),
                                cached_ram_mb: self.cached_ram_mb,
                                cached_art_bytes: self.cached_art_bytes,
                                storage: &self.storage,
                                update: &update_ui,
                                update_phase: &self.update_phase,
                                tray_hotkey_ok,
                                overlay_hotkey_ok,
                                scan_running,
                            };
                            aact = render_app_settings_view(
                                ui,
                                &mut self.app_settings_tab,
                                &mut self.app_settings_ui,
                                &mut self.config,
                                &inp,
                                &mut self.blender,
                            );
                        });
                    if aact.dirty_config {
                        self.config_dirty = true;
                        self.tray.set_hotkey(
                            self.config.global_hotkey_enabled,
                            &self.config.summon_hotkey,
                        );
                        if let Ok(mut g) = self.overlay_shared.lock() {
                            g.config = self.config.overlay.clone();
                        }
                    }
                    if aact.dirty_library {
                        self.library_version = self.library_version.wrapping_add(1);
                    }
                    if aact.sound_toggle {
                        self.audio.play(UiSound::Toggle, &self.config.audio);
                    }
                    if let Some(enable) = aact.toggle_autostart {
                        match set_windows_autostart(enable) {
                            Ok(()) => self.toast(if enable {
                                "Enabled start with Windows."
                            } else {
                                "Disabled start with Windows."
                            }),
                            Err(e) => {
                                self.config.start_with_windows = !enable;
                                self.audio.play(UiSound::Error, &self.config.audio);
                                self.toast_err(e);
                            }
                        }
                    }
                    if aact.check_updates {
                        self.start_update_check(true);
                    }
                    if aact.download_update
                        && let UpdatePhase::Available(release) = self.update_phase.clone()
                    {
                        self.update_modal_open = true;
                        self.start_update_download(release);
                    }
                    if aact.install_update {
                        self.install_update_now(ctx);
                    }
                    if let Some(imported) = aact.imported_library {
                        self.library = imported;
                        self.mark_library_dirty();
                        self.check_progression();
                    }
                    if aact.reset_profile {
                        self.profile = ProfileState::default();
                        self.mark_profile_dirty();
                        self.toast("Profile progression reset.");
                    }
                    if aact.start_scan {
                        self.start_scan();
                    }
                    if aact.start_backfill {
                        self.start_backfill_manual();
                    }
                    if aact.sync_achievements {
                        self.start_achievement_sync(false);
                    }
                    if aact.clear_art_cache {
                        self.clear_art_cache_and_links();
                    }
                    if aact.open_config_dir
                        && let Err(e) = open::that(&self.storage.root)
                    {
                        self.toast_err(format!("Failed opening data folder: {e}"));
                    }
                    if aact.open_updates_dir {
                        let up_dir = crate::updater::updates_dir();
                        let _ = std::fs::create_dir_all(&up_dir);
                        if let Err(e) = open::that(&up_dir) {
                            self.toast_err(format!("Failed opening updates folder: {e}"));
                        }
                    }
                    if let Some(url) = aact.open_url
                        && url.starts_with("https://")
                    {
                        let _ = open::that(&url);
                    }
                    if let Some(msg) = aact.toast {
                        self.toast(msg);
                    }
                    if aact.open_customize {
                        self.page = ActivePage::Settings;
                        self.saved_themes = self.storage.list_custom_themes();
                        self.audio.play(UiSound::Tab, &self.config.audio);
                    }
                    if aact.back_to_library {
                        self.page = ActivePage::Library;
                        self.audio.play(UiSound::Back, &self.config.audio);
                    }
                }
            }
        }

        // Dynamic Per-Game Adaptive Palette: derive glowing accent from open/hovered cover art
        if self.config.adaptive_palette
            && target_hero_tint.is_none()
            && let Some(active_id) = self
                .detail_open_id
                .as_ref()
                .or(self.last_hovered_id.as_ref())
        {
            target_hero_tint = self.art.get_adaptive_accent(active_id);
        }

        // Blend dynamic hero tint smoothly
        let t_rgb = target_hero_tint.unwrap_or(self.config.theme.accent);
        let t_blend = if target_hero_tint.is_some() { 1.0 } else { 0.0 };
        let k = (dt * 3.5).min(1.0);
        for c in 0..3 {
            self.hero_tint_current[c] += (t_rgb[c] as f32 - self.hero_tint_current[c]) * k;
        }
        self.hero_tint_blend += (t_blend - self.hero_tint_blend) * k;

        // Game Info (?) Modal
        if let Some(ref info_id) = self.info_open_id.clone()
            && let Some(game) = self
                .library
                .games
                .iter()
                .find(|g| g.id == *info_id)
                .cloned()
        {
            let ext_ach = self
                .profile
                .external_achievements
                .iter()
                .find(|e| e.game_id == *info_id);
            let loading = self.info_loading_ids.contains(info_id);
            let ma = render_game_info_modal(
                ctx,
                &game,
                self.info_cache.get(info_id),
                loading,
                &self.hw_profile,
                &self.drives,
                ext_ach,
                &self.config.theme,
            );
            if ma.refresh {
                self.open_game_info(info_id, true);
            }
            if ma.close {
                self.info_open_id = None;
                self.audio.play(UiSound::ModalClose, &self.config.audio);
            }
        }

        // Revo-style Cleanup Modal
        if self.cleanup_state.open {
            let ca = render_cleanup_modal(
                ctx,
                &mut self.cleanup_state,
                &self.config.theme,
                self.config.confirm_before_delete,
            );
            if ca.rescan {
                let gid = self.cleanup_state.game_id.clone();
                self.open_cleanup_for(&gid);
            }
            if ca.run_official_uninstaller
                && let Some(ref scan) = self.cleanup_state.scan_result
                && let Some(ref u) = scan.uninstaller
            {
                if let Err(e) = run_official_uninstaller(u) {
                    self.audio.play(UiSound::Error, &self.config.audio);
                    self.toast_err(e);
                } else {
                    self.toast(format!(
                        "Launched official uninstaller for {}",
                        scan.game_title
                    ));
                }
            }
            if ca.execute_cleanup
                && let Some(ref scan) = self.cleanup_state.scan_result
            {
                let targets = scan.targets.clone();
                let permanent = self.cleanup_state.permanent;
                let root = self.storage.root.clone();
                self.cleanup_state.executing = true;
                let (tx, rx) = unbounded();
                self.cleanup_exec_rx = Some(rx);
                thread::spawn(move || {
                    let res = execute_cleanup(&targets, permanent, &root);
                    let _ = tx.send(res);
                });
            }
            if ca.close {
                self.cleanup_state.open = false;
                self.audio.play(UiSound::ModalClose, &self.config.audio);
            }
        }

        // Modals & overlays
        if let Some(new_game) =
            render_add_game_modal(ctx, &mut self.add_game_draft, &self.config.theme)
        {
            self.selected_game_id = Some(new_game.id.clone());
            self.library.games.push(new_game);
            self.mark_library_dirty();
            self.audio.play(UiSound::Favorite, &self.config.audio);
            self.check_progression();
            self.toast("Added game to library.");
        }
        if let Some(new_col) =
            render_add_collection_modal(ctx, &mut self.add_col_draft, &self.config.theme)
        {
            let name = new_col.name.clone();
            self.config.collections.push(new_col);
            self.config_dirty = true;
            self.check_progression();
            self.toast(format!("Created collection '{name}'."));
        }
        if self.palette_open {
            match render_overlay_palette(
                ctx,
                &mut self.palette_query,
                &mut self.palette_selected_idx,
                &self.library.games,
                &self.config.theme,
                cur_lvl,
                self.profile.best_streak,
                self.profile.unlocked_achievements.len(),
            ) {
                OverlayPaletteAction::None => {}
                OverlayPaletteAction::Close => {
                    self.palette_open = false;
                }
                OverlayPaletteAction::LaunchGame(id) => {
                    self.palette_open = false;
                    self.launch_by_id(&id, ctx);
                }
                OverlayPaletteAction::InspectGame(id) => {
                    self.palette_open = false;
                    self.open_game_info(&id, false);
                }
                OverlayPaletteAction::OpenRoulette => {
                    self.palette_open = false;
                    self.roulette.open = true;
                }
                OverlayPaletteAction::TriggerRescan => {
                    self.palette_open = false;
                    self.start_scan();
                }
                OverlayPaletteAction::TriggerBackfill => {
                    self.palette_open = false;
                    self.start_backfill_manual();
                }
                OverlayPaletteAction::TriggerSyncAchievements => {
                    self.palette_open = false;
                    self.start_achievement_sync(false);
                }
                OverlayPaletteAction::ExportProfileCard => {
                    self.palette_open = false;
                    self.export_profile_card();
                }
                OverlayPaletteAction::SwitchTab(tab) => {
                    self.palette_open = false;
                    match tab {
                        PaletteTab::Immersive => {
                            self.immersive_mode = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                        }
                        PaletteTab::Library => {
                            self.immersive_mode = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                            self.page = ActivePage::Library;
                        }
                        PaletteTab::DriveRadar => {
                            self.immersive_mode = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                            self.drives = enumerate_drives();
                            self.page = ActivePage::DriveRadar;
                        }
                        PaletteTab::Profile => {
                            self.immersive_mode = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                            self.page = ActivePage::Profile;
                        }
                        PaletteTab::Overlay => {
                            self.immersive_mode = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                            self.page = ActivePage::Overlay;
                        }
                        PaletteTab::Settings => {
                            self.immersive_mode = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                            self.page = ActivePage::Settings;
                            self.saved_themes = self.storage.list_custom_themes();
                            self.cached_art_bytes = self.storage.art_cache_size_bytes();
                        }
                        PaletteTab::AppSettings => {
                            self.immersive_mode = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                            self.page = ActivePage::AppSettings;
                            self.saved_themes = self.storage.list_custom_themes();
                            self.cached_art_bytes = self.storage.art_cache_size_bytes();
                        }
                    }
                }
                OverlayPaletteAction::ApplyTheme(name) => {
                    self.palette_open = false;
                    let ach_cnt = self.profile.unlocked_achievements.len();
                    let req = crate::progression::theme_requirement(&name);
                    if req.is_met(cur_lvl, self.profile.best_streak, ach_cnt) {
                        if let Some((preset, sh, pt, snd)) = find_preset_by_name(&name) {
                            apply_preset_bundle(
                                &mut self.config.theme,
                                &mut self.config.effects,
                                &mut self.config.audio.profile,
                                preset,
                                sh,
                                pt,
                                snd,
                            );
                            self.config_dirty = true;
                            self.theme_dirty = true;
                            if push_unique_tracked(&mut self.profile.themes_tried, &name) {
                                self.mark_profile_dirty();
                                self.check_progression();
                            }
                            self.toast(format!("Applied theme: {name}"));
                        }
                    } else {
                        self.toast_err(format!("Theme '{name}' unlocks at {}.", req.label()));
                    }
                }
            }
        }

        if self.roulette.open {
            match render_wheel_roulette_modal(
                ctx,
                &mut self.roulette,
                &self.library.games,
                &self.info_cache,
                &self.config.play_next_queue,
                &self.config.theme,
                &mut self.art,
                &mut self.blender,
                dt,
            ) {
                WheelRouletteAction::None => {}
                WheelRouletteAction::Sound(snd) => {
                    self.audio.play(snd, &self.config.audio);
                }
                WheelRouletteAction::Launch(id) => {
                    self.roulette.open = false;
                    self.launch_by_id(&id, ctx);
                }
                WheelRouletteAction::Inspect(id) => {
                    self.roulette.open = false;
                    self.open_game_info(&id, false);
                }
            }
        }

        if let Some(ref prog) = self.scan_progress {
            render_scan_progress_pill(ctx, prog, &self.config.theme);
        }

        if self.sp_builder_open {
            let mut keep = true;
            let theme = self.config.theme.clone();
            egui::Window::new("Smart Playlist Builder")
                .open(&mut keep)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .fixed_size(Vec2::new(430.0, 340.0))
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Playlist Name")
                            .font(body_font(11.5))
                            .color(rgb(theme.text_muted)),
                    );
                    ui.add(egui::TextEdit::singleline(&mut self.sp_builder_name).desired_width(f32::INFINITY));
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "RULES ({}/{MAX_RULES_PER_PLAYLIST})",
                            self.sp_builder_rules.len()
                        ))
                        .font(mono_font(10.0))
                        .color(rgb(theme.accent)),
                    );
                    let mut rm_rule: Option<usize> = None;
                    for (i, r) in self.sp_builder_rules.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(r.label()).font(body_font(11.5)).color(rgb(theme.text)));
                            if ui.small_button("x").clicked() {
                                rm_rule = Some(i);
                            }
                        });
                    }
                    if let Some(i) = rm_rule {
                        self.sp_builder_rules.remove(i);
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);
                    const RULE_KINDS: &[&str] = &[
                        "Unplayed only",
                        "Min Playtime (hrs)",
                        "Max Playtime (hrs)",
                        "Max HLTB (hrs)",
                        "Min Size (GB)",
                        "Max Size (GB)",
                        "Untouched (days)",
                        "Has Tag",
                        "Source is",
                        "Min Rating (1-5)",
                        "Completion Status",
                        "Favorites only",
                    ];
                    egui::ComboBox::from_id_salt("sp_rule_kind")
                        .selected_text(RULE_KINDS[self.sp_builder_rule_kind.min(RULE_KINDS.len() - 1)])
                        .width(200.0)
                        .show_ui(ui, |ui| {
                            for (i, lbl) in RULE_KINDS.iter().enumerate() {
                                ui.selectable_value(&mut self.sp_builder_rule_kind, i, *lbl);
                            }
                        });
                    match self.sp_builder_rule_kind {
                        1..=6 | 9 => {
                            ui.add(egui::DragValue::new(&mut self.sp_builder_rule_num).range(0.0..=5000.0));
                        }
                        7 => {
                            ui.add(egui::TextEdit::singleline(&mut self.sp_builder_rule_text).hint_text("tag name"));
                        }
                        8 => {
                            egui::ComboBox::from_id_salt("sp_rule_src")
                                .selected_text(self.sp_builder_rule_source.label())
                                .show_ui(ui, |ui| {
                                    for &s in GameSource::ALL {
                                        ui.selectable_value(&mut self.sp_builder_rule_source, s, s.label());
                                    }
                                });
                        }
                        10 => {
                            egui::ComboBox::from_id_salt("sp_rule_st")
                                .selected_text(self.sp_builder_rule_status.label())
                                .show_ui(ui, |ui| {
                                    for &st in CompletionStatus::ALL {
                                        ui.selectable_value(&mut self.sp_builder_rule_status, st, st.label());
                                    }
                                });
                        }
                        _ => {}
                    }
                    ui.add_space(6.0);
                    if ui
                        .add_enabled(
                            self.sp_builder_rules.len() < MAX_RULES_PER_PLAYLIST,
                            egui::Button::new("+ Add Rule"),
                        )
                        .clicked()
                    {
                        let rule = match self.sp_builder_rule_kind {
                            0 => PlaylistRule::UnplayedOnly,
                            1 => PlaylistRule::MinPlaytimeHours(self.sp_builder_rule_num),
                            2 => PlaylistRule::MaxPlaytimeHours(self.sp_builder_rule_num),
                            3 => PlaylistRule::MaxHltbHours(self.sp_builder_rule_num),
                            4 => PlaylistRule::MinSizeGb(self.sp_builder_rule_num),
                            5 => PlaylistRule::MaxSizeGb(self.sp_builder_rule_num),
                            6 => PlaylistRule::UntouchedDays(self.sp_builder_rule_num.max(0.0) as u32),
                            7 => PlaylistRule::HasTag(self.sp_builder_rule_text.trim().to_string()),
                            8 => PlaylistRule::SourceIs(self.sp_builder_rule_source),
                            9 => PlaylistRule::MinRating(self.sp_builder_rule_num.clamp(1.0, 5.0) as u8),
                            10 => PlaylistRule::StatusIs(self.sp_builder_rule_status),
                            _ => PlaylistRule::FavoriteOnly,
                        };
                        self.sp_builder_rules.push(rule);
                    }
                    ui.add_space(10.0);
                    let can_save = !self.sp_builder_name.trim().is_empty() && !self.sp_builder_rules.is_empty();
                    if ui
                        .add_enabled(can_save, egui::Button::new("Create Smart Playlist"))
                        .clicked()
                    {
                        let n = self.sp_builder_name.trim().to_string();
                        let id = format!(
                            "sp_{}",
                            crate::storage::fnv1a_hex(&format!("{n}:{}", now_epoch()))
                        );
                        self.config.smart_playlists.push(SmartPlaylist {
                            id: id.clone(),
                            name: n,
                            rules: std::mem::take(&mut self.sp_builder_rules),
                            builtin: false,
                        });
                        self.active_tab = LibraryViewTab::SmartPlaylist(id);
                        self.config_dirty = true;
                        self.sp_version = self.sp_version.wrapping_add(1);
                        self.sp_builder_open = false;
                        self.toast("Created smart playlist.");
                    }
                });
            if !keep {
                self.sp_builder_open = false;
            }
        }

        if self.config_lab_open {
            let mut keep = true;
            let theme = self.config.theme.clone();
            egui::Window::new(format!("Config Lab - {}", self.config_lab_game_title))
                .open(&mut keep)
                .collapsible(false)
                .resizable(true)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_size(Vec2::new(720.0, 480.0))
                .show(ctx, |ui| {
                    if self.config_lab_rx.is_some() {
                        ui.label(
                            RichText::new("Scanning game and AppData folders for config files...")
                                .font(body_font(12.0))
                                .color(rgb(theme.text_muted)),
                        );
                        return;
                    }
                    if let Some(ref err) = self.config_lab_error {
                        ui.label(RichText::new(err).font(body_font(11.5)).color(rgb([246, 138, 138])));
                    }
                    ui.columns(2, |cols| {
                        cols[0].label(RichText::new("DISCOVERED CONFIGS").font(mono_font(10.0)).color(rgb(theme.accent)));
                        egui::ScrollArea::vertical().id_salt("cfg_lab_list").max_height(380.0).show(&mut cols[0], |ui| {
                            if self.config_lab_files.is_empty() {
                                ui.label(RichText::new("No editable config files found (INI/CFG/JSON/TOML/XML <= 1 MB).").font(body_font(11.0)).color(rgb(theme.text_muted)));
                            }
                            let mut pick_idx: Option<usize> = None;
                            for (i, cf) in self.config_lab_files.iter().enumerate() {
                                let name = cf.path.file_name().and_then(|n| n.to_str()).unwrap_or("config");
                                let lbl = if cf.has_backup { format!("{name} [bak]") } else { name.to_string() };
                                if ui
                                    .selectable_label(self.config_lab_selected == Some(i), lbl)
                                    .on_hover_text(format!(
                                        "{} ({})",
                                        cf.path.display(),
                                        crate::storage::format_bytes(cf.size_bytes)
                                    ))
                                    .clicked()
                                {
                                    pick_idx = Some(i);
                                }
                            }
                            if let Some(i) = pick_idx {
                                let path = self.config_lab_files[i].path.clone();
                                match read_safe_config_text(&path) {
                                    Ok(txt) => {
                                        self.config_lab_selected = Some(i);
                                        self.config_lab_orig_text = txt.clone();
                                        self.config_lab_raw_draft = txt.clone();
                                        self.config_lab_ini_entries = parse_ini_entries(&txt);
                                        self.config_lab_ini_drafts = self
                                            .config_lab_ini_entries
                                            .iter()
                                            .map(|e| (e.line_idx, e.value.clone()))
                                            .collect();
                                        self.config_lab_error = None;
                                    }
                                    Err(e) => self.config_lab_error = Some(e),
                                }
                            }
                        });

                        if let Some(sel) = self.config_lab_selected
                            && let Some(cf) = self.config_lab_files.get(sel).cloned()
                        {
                            let proposed = if cf.format == ConfigFormat::IniLike {
                                patch_ini_lines(&self.config_lab_orig_text, &self.config_lab_ini_drafts)
                            } else {
                                self.config_lab_raw_draft.clone()
                            };
                            let diffs = simple_line_diff(&self.config_lab_orig_text, &proposed);
                            cols[1].horizontal(|ui| {
                                if ui.add_enabled(!diffs.is_empty(), egui::Button::new("Save (with .bak)")).clicked() {
                                    match write_config_with_backup(&cf.path, &proposed) {
                                        Ok(()) => {
                                            self.config_lab_orig_text = proposed.clone();
                                            if let Some(item) = self.config_lab_files.get_mut(sel) {
                                                item.has_backup = true;
                                            }
                                            self.config_lab_error = None;
                                            self.toast("Config saved with verified .olauncher.bak backup.");
                                        }
                                        Err(e) => self.config_lab_error = Some(e),
                                    }
                                }
                                if ui.add_enabled(cf.has_backup, egui::Button::new("Rollback Backup")).clicked() {
                                    match rollback_config_backup(&cf.path).and_then(|()| read_safe_config_text(&cf.path)) {
                                        Ok(txt) => {
                                            self.config_lab_orig_text = txt.clone();
                                            self.config_lab_raw_draft = txt.clone();
                                            self.config_lab_ini_entries = parse_ini_entries(&txt);
                                            self.config_lab_ini_drafts = self
                                                .config_lab_ini_entries
                                                .iter()
                                                .map(|e| (e.line_idx, e.value.clone()))
                                                .collect();
                                            self.config_lab_error = None;
                                            self.toast("Rolled back config from backup.");
                                        }
                                        Err(e) => self.config_lab_error = Some(e),
                                    }
                                }
                            });
                            cols[1].label(RichText::new(format!("{} pending line change(s)", diffs.len())).font(mono_font(9.5)).color(rgb(theme.accent)));
                            if !diffs.is_empty() {
                                egui::CollapsingHeader::new(
                                    RichText::new("Inline Diff Preview")
                                        .font(mono_font(9.2))
                                        .color(rgb(theme.accent_secondary)),
                                )
                                .id_salt("cfg_lab_diff")
                                .show(&mut cols[1], |ui| {
                                    for (ln, before, after) in diffs.iter().take(20) {
                                        ui.label(
                                            RichText::new(format!("L{ln}: - {before}"))
                                                .font(mono_font(9.0))
                                                .color(rgb([246, 138, 138])),
                                        );
                                        ui.label(
                                            RichText::new(format!("L{ln}: + {after}"))
                                                .font(mono_font(9.0))
                                                .color(rgb([106, 240, 178])),
                                        );
                                    }
                                });
                            }
                            egui::ScrollArea::vertical().id_salt("cfg_lab_edit").max_height(330.0).show(&mut cols[1], |ui| {
                                if cf.format == ConfigFormat::IniLike {
                                    for (idx, ent) in self.config_lab_ini_entries.iter().enumerate() {
                                        if let Some((_, val)) = self.config_lab_ini_drafts.get_mut(idx) {
                                            ui.horizontal(|ui| {
                                                let lbl = if ent.section.is_empty() {
                                                    ent.key.clone()
                                                } else {
                                                    format!("[{}] {}", ent.section, ent.key)
                                                };
                                                ui.label(RichText::new(lbl).font(mono_font(9.5)).color(rgb(theme.text_muted)));
                                                ui.add(egui::TextEdit::singleline(val).desired_width(140.0));
                                            });
                                        }
                                    }
                                } else {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.config_lab_raw_draft)
                                            .font(mono_font(10.0))
                                            .desired_rows(18)
                                            .desired_width(f32::INFINITY),
                                    );
                                }
                            });
                        } else {
                            cols[1].label(RichText::new("Select a config file on the left to inspect and edit safely.").font(body_font(11.5)).color(rgb(theme.text_muted)));
                        }
                    });
                });
            if !keep {
                self.config_lab_open = false;
            }
        }

        if self.update_modal_open {
            let theme = self.config.theme.clone();
            let installed = crate::updater::is_installed_layout();
            let action = render_update_modal(
                ctx,
                &self.update_phase,
                installed,
                &theme,
                &mut self.update_modal_open,
            );
            match action {
                UpdateModalAction::None => {}
                UpdateModalAction::Download => {
                    if let UpdatePhase::Available(release) = self.update_phase.clone() {
                        self.start_update_download(release);
                    }
                }
                UpdateModalAction::Install => self.install_update_now(ctx),
                UpdateModalAction::OpenFolder => {
                    let folder = crate::updater::updates_dir();
                    match open::that(&folder) {
                        Ok(()) => {
                            self.update_modal_open = false;
                            self.toast(format!("Update saved to {}", folder.display()));
                        }
                        Err(e) => {
                            self.audio.play(UiSound::Error, &self.config.audio);
                            self.toast_err(format!("Failed opening updates folder: {e}"));
                        }
                    }
                }
            }
        }

        // Toast notifications stack
        if !self.toasts.is_empty() {
            let theme = &self.config.theme;
            let mut dismiss_idx = None;
            egui::Area::new(egui::Id::unique("olauncher_toasts"))
                .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -36.0))
                .show(ctx, |ui| {
                    for (i, toast) in self.toasts.iter().enumerate().rev().take(3) {
                        let border_col = if toast.is_error {
                            rgb([246, 108, 108])
                        } else {
                            rgba(theme.accent, 0.55)
                        };
                        let resp = egui::Frame::new()
                            .fill(rgba(theme.surface_elevated, 0.94))
                            .stroke(Stroke::new(1.0, border_col))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.label(RichText::new(&toast.text).font(body_font(12.0)).color(
                                    if toast.is_error {
                                        rgb([255, 168, 168])
                                    } else {
                                        rgb(theme.text)
                                    },
                                ));
                            })
                            .response;
                        if resp.interact(egui::Sense::click()).clicked() {
                            dismiss_idx = Some(i);
                        }
                        ui.add_space(6.0);
                    }
                });
            if let Some(i) = dismiss_idx {
                self.toasts.remove(i);
            }
        }

        self.cursor
            .update_and_paint(ctx, dt, time, &self.config.cursor, &self.config.theme);

        // Adaptive low-footprint repaint pacing
        let animating = self.scan_done_rx.is_some()
            || self.backfill_job.is_some()
            || self.cleanup_state.scanning
            || self.cleanup_state.executing
            || self.ach_sync_rx.is_some()
            || !self.info_loading_ids.is_empty()
            || !self.toasts.is_empty()
            || self.update_modal_open
            || matches!(
                self.update_phase,
                UpdatePhase::Checking | UpdatePhase::Downloading { .. }
            )
            || (self.config.effects.shader_style != crate::models::ShaderStyle::Off)
            || (self.config.effects.particle_style != crate::models::ParticleStyle::Off)
            || (self.config.cursor.shape != crate::models::CursorShape::System && focused);

        if self.config.effects.pause_when_unfocused && !focused && self.scan_done_rx.is_none() {
            ctx.request_repaint_after(Duration::from_millis(500));
        } else if self.config.low_motion_idle && !had_pointer_move && !self.immersive_mode {
            ctx.request_repaint_after(Duration::from_millis(66));
        } else if animating {
            let ms = match self.config.effects.quality_mode {
                QualityMode::Eco => 33,
                QualityMode::Balanced => 16,
                QualityMode::Fluid => 8,
            };
            ctx.request_repaint_after(Duration::from_millis(ms));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self) {
        self.overlay_controller.shutdown();
        if let Some(ref job) = self.backfill_job {
            job.cancel();
        }
        if self.last_window_size.x >= 800.0 && self.last_window_size.y >= 500.0 {
            self.config.window_width = self.last_window_size.x;
            self.config.window_height = self.last_window_size.y;
            self.config_dirty = true;
        }
        self.flush_saves();
    }
}
