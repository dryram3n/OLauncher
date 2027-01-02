//! Dedicated App Settings & Updates view, cleanly separated from visual Customization.

use crate::game_info::HardwareProfile;
use crate::models::{
    AppConfig, AppLanguage, DriveInfo, GameEntry, GameSource, GpuBackend, LibraryData,
    StartupView, ThemeConfig,
};
use crate::storage::{StoragePaths, format_bytes, read_json, write_json_atomic};
use crate::theme::{rgb, rgba};
use crate::ui::blender_assets::{BlenderAssets, BlenderSprite, draw_sprite_rect};
use crate::ui::components::{IconKind, body_font, mono_font, paint_icon, pill_button, semi_font};
use crate::ui::settings_view::UpdateUiState;
use crate::updater::{ReleaseNoteBlock, UpdatePhase, parse_release_notes};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, RichText, Sense, Stroke, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppSettingsTab {
    #[default]
    UpdatesAbout,
    GeneralStartup,
    HotkeysInput,
    ScannerIntegrations,
    SystemDiagnostics,
}

impl AppSettingsTab {
    pub const ALL: &'static [AppSettingsTab] = &[
        AppSettingsTab::UpdatesAbout,
        AppSettingsTab::GeneralStartup,
        AppSettingsTab::HotkeysInput,
        AppSettingsTab::ScannerIntegrations,
        AppSettingsTab::SystemDiagnostics,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AppSettingsTab::UpdatesAbout => "Updates & About",
            AppSettingsTab::GeneralStartup => "General & Startup",
            AppSettingsTab::HotkeysInput => "Hotkeys & Input",
            AppSettingsTab::ScannerIntegrations => "Scanner & APIs",
            AppSettingsTab::SystemDiagnostics => "System & Data",
        }
    }

    pub fn icon(self) -> IconKind {
        match self {
            AppSettingsTab::UpdatesAbout => IconKind::Sparkles,
            AppSettingsTab::GeneralStartup => IconKind::Layers,
            AppSettingsTab::HotkeysInput => IconKind::Gamepad,
            AppSettingsTab::ScannerIntegrations => IconKind::Drive,
            AppSettingsTab::SystemDiagnostics => IconKind::Database,
        }
    }
}

#[derive(Default)]
pub struct AppSettingsActions {
    pub dirty_config: bool,
    pub dirty_library: bool,
    pub sound_toggle: bool,
    pub start_scan: bool,
    pub start_backfill: bool,
    pub sync_achievements: bool,
    pub clear_art_cache: bool,
    pub open_config_dir: bool,
    pub open_updates_dir: bool,
    pub open_url: Option<String>,
    pub reset_profile: bool,
    pub toggle_autostart: Option<bool>,
    pub check_updates: bool,
    pub download_update: bool,
    pub install_update: bool,
    pub toast: Option<String>,
    pub back_to_library: bool,
    pub open_customize: bool,
    pub imported_library: Option<LibraryData>,
}

pub struct AppSettingsInput<'a> {
    pub games: &'a [GameEntry],
    pub drives: &'a [DriveInfo],
    pub hw_profile: &'a HardwareProfile,
    pub active_gpu_label: &'a str,
    pub missing_art_count: usize,
    pub offline_count: usize,
    pub loaded_textures: usize,
    pub cached_ram_mb: f64,
    pub cached_art_bytes: u64,
    pub storage: &'a StoragePaths,
    pub update: &'a UpdateUiState<'a>,
    pub update_phase: &'a UpdatePhase,
    pub tray_hotkey_ok: bool,
    pub overlay_hotkey_ok: bool,
    pub scan_running: bool,
}

#[derive(Default)]
pub struct AppSettingsUiState {
    pub reveal_steam_key: bool,
    pub reveal_sgdb_key: bool,
    pub confirm_clear_cache: bool,
    pub confirm_reset_profile: bool,
    pub new_scan_dir: String,
    pub new_exclude_dir: String,
}

fn section_title(ui: &mut Ui, text: &str, theme: &ThemeConfig) {
    ui.label(
        RichText::new(text)
            .font(mono_font(10.5))
            .color(rgb(theme.accent)),
    );
}

fn status_pill(ui: &mut Ui, text: &str, color: [u8; 3]) {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), mono_font(9.0), rgb(color));
    let (r, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 14.0, 20.0), Sense::hover());
    ui.painter().rect(
        r,
        CornerRadius::same(10),
        rgba(color, 0.14),
        Stroke::new(1.0, rgba(color, 0.5)),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        mono_font(9.0),
        rgb(color),
    );
}

pub fn render_app_settings_view(
    ui: &mut Ui,
    tab: &mut AppSettingsTab,
    ui_state: &mut AppSettingsUiState,
    config: &mut AppConfig,
    input: &AppSettingsInput<'_>,
    blender: &mut BlenderAssets,
) -> AppSettingsActions {
    let mut act = AppSettingsActions::default();
    let theme = config.theme.clone();
    let ctx = ui.ctx().clone();

    ui.horizontal(|ui| {
        if pill_button(ui, "Back to Library", false, &theme, None).clicked() {
            act.back_to_library = true;
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new("Settings & Updates")
                .font(semi_font(20.0))
                .color(rgb(theme.text)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if pill_button(ui, "Open Customize", false, &theme, Some(theme.accent_secondary))
                .clicked()
            {
                act.open_customize = true;
            }
            ui.label(
                RichText::new(format!(
                    "v{} ({})",
                    input.update.version,
                    if input.update.installed {
                        "Installed"
                    } else {
                        "Portable"
                    }
                ))
                .font(mono_font(10.0))
                .color(rgb(theme.text_muted)),
            );
        });
    });
    ui.add_space(10.0);

    // Sub-tab bar
    ui.horizontal_wrapped(|ui| {
        for &t in AppSettingsTab::ALL {
            let active = *tab == t;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(146.0, 32.0), Sense::click());
            let bg = if active {
                rgba(theme.accent, 0.2)
            } else if resp.hovered() {
                rgba(theme.surface_elevated, 0.9)
            } else {
                rgba(theme.surface, (theme.surface_opacity * 0.65).clamp(0.35, 0.85))
            };
            let stroke = if active {
                rgba(theme.accent, 0.82)
            } else {
                rgba(theme.border, theme.border_opacity * 0.55)
            };
            ui.painter().rect(
                rect,
                CornerRadius::same(10),
                bg,
                Stroke::new(1.0, stroke),
                egui::StrokeKind::Inside,
            );
            paint_icon(
                ui.painter(),
                Pos2::new(rect.left() + 16.0, rect.center().y),
                13.0,
                t.icon(),
                if active {
                    rgb(theme.accent)
                } else {
                    rgb(theme.text_muted)
                },
            );
            ui.painter().text(
                Pos2::new(rect.left() + 32.0, rect.center().y),
                Align2::LEFT_CENTER,
                t.label(),
                semi_font(11.3),
                if active {
                    rgb(theme.text)
                } else {
                    rgb(theme.text_muted)
                },
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                *tab = t;
            }
        }
    });

    ui.add_space(10.0);

    egui::ScrollArea::vertical()
        .id_salt("app_settings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let card_frame = egui::Frame::new()
                .fill(rgba(theme.surface, (theme.surface_opacity * 0.85).clamp(0.45, 0.95)))
                .stroke(Stroke::new(1.0, rgba(theme.border, theme.border_opacity)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(22));
            let panel_w = ui.available_width().max(420.0);

            match *tab {
                AppSettingsTab::UpdatesAbout => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        ui.horizontal(|ui| {
                            let (er, _) =
                                ui.allocate_exact_size(Vec2::splat(78.0), Sense::hover());
                            if let Some(tex) = blender.get(&ctx, BlenderSprite::BrandEmblem) {
                                draw_sprite_rect(ui.painter(), tex, er, Color32::WHITE);
                            } else {
                                ui.painter().circle_stroke(
                                    er.center(),
                                    28.0,
                                    Stroke::new(3.0, rgb(theme.accent)),
                                );
                            }
                            ui.add_space(12.0);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("OLauncher")
                                            .font(semi_font(22.0))
                                            .color(rgb(theme.text)),
                                    );
                                    status_pill(
                                        ui,
                                        &format!("v{}", input.update.version),
                                        theme.accent,
                                    );
                                    status_pill(
                                        ui,
                                        if input.update.installed {
                                            "INSTALLED BUILD"
                                        } else {
                                            "PORTABLE BUILD"
                                        },
                                        theme.accent_secondary,
                                    );
                                });
                                ui.label(
                                    RichText::new(
                                        "Low-footprint unified Windows game launcher written in pure Rust (egui + wgpu).",
                                    )
                                    .font(body_font(11.5))
                                    .color(rgb(theme.text_muted)),
                                );
                                ui.label(
                                    RichText::new(format!("Active renderer: {}", input.active_gpu_label))
                                        .font(mono_font(10.0))
                                        .color(rgb(theme.text_muted)),
                                );
                            });
                        });

                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(12.0);
                        section_title(ui, "SOFTWARE UPDATES", &theme);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(input.update.status)
                                .font(semi_font(12.0))
                                .color(rgb(theme.text)),
                        );
                        if !input.update.installed {
                            ui.label(
                                RichText::new("Portable mode downloads verified builds to %LOCALAPPDATA%\\OLauncher\\updates for manual replacement. Use the installer for automatic in-place swaps.")
                                    .font(body_font(10.5))
                                    .color(rgb(theme.text_muted)),
                            );
                        }
                        ui.add_space(4.0);
                        if ui
                            .checkbox(
                                &mut config.auto_update,
                                "Automatically check for and download updates in the background",
                            )
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(!input.update.busy, egui::Button::new("Check for Updates"))
                                .clicked()
                            {
                                act.check_updates = true;
                                act.sound_toggle = true;
                            }
                            if input.update.can_download
                                && pill_button(ui, "Download Update", true, &theme, None).clicked()
                            {
                                act.download_update = true;
                                act.sound_toggle = true;
                            }
                            if input.update.can_install
                                && pill_button(ui, "Install & Restart", true, &theme, None).clicked()
                            {
                                act.install_update = true;
                            }
                            if ui.button("Open Updates Folder").clicked() {
                                act.open_updates_dir = true;
                            }
                        });

                        let notes_text = match input.update_phase {
                            UpdatePhase::Available(rel)
                            | UpdatePhase::Ready { release: rel, .. }
                            | UpdatePhase::Downloading { release: rel, .. } => {
                                Some((rel.version.to_string(), rel.notes.as_str()))
                            }
                            _ => None,
                        };
                        if let Some((ver, raw_notes)) = notes_text {
                            let blocks = parse_release_notes(raw_notes);
                            if !blocks.is_empty() {
                                ui.add_space(12.0);
                                section_title(ui, &format!("RELEASE NOTES (v{ver})"), &theme);
                                egui::Frame::new()
                                    .fill(rgba(theme.bg, 0.55))
                                    .stroke(Stroke::new(
                                        1.0,
                                        rgba(theme.border, theme.border_opacity * 0.35),
                                    ))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(egui::Margin::same(12))
                                    .show(ui, |ui| {
                                        for block in blocks.into_iter().take(18) {
                                            match block {
                                                ReleaseNoteBlock::Heading(h) => {
                                                    ui.add_space(3.0);
                                                    ui.label(
                                                        RichText::new(h)
                                                            .font(semi_font(12.0))
                                                            .color(rgb(theme.accent)),
                                                    );
                                                }
                                                ReleaseNoteBlock::Bullet(b) => {
                                                    ui.label(
                                                        RichText::new(format!("• {b}"))
                                                            .font(body_font(10.8))
                                                            .color(rgb(theme.text)),
                                                    );
                                                }
                                                ReleaseNoteBlock::Paragraph(p) => {
                                                    ui.label(
                                                        RichText::new(p)
                                                            .font(body_font(10.8))
                                                            .color(rgb(theme.text_muted)),
                                                    );
                                                }
                                            }
                                        }
                                    });
                            }
                        }

                        ui.add_space(16.0);
                        section_title(ui, "LINKS & PROJECT", &theme);
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for (lbl, url) in [
                                ("GitHub Repository", "https://github.com/dryram3n/OLauncher"),
                                ("Releases Page", "https://github.com/dryram3n/OLauncher/releases"),
                                ("Report an Issue", "https://github.com/dryram3n/OLauncher/issues"),
                            ] {
                                if ui.button(lbl).clicked() {
                                    act.open_url = Some(url.to_string());
                                }
                            }
                        });
                    });
                }

                AppSettingsTab::GeneralStartup => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "STARTUP & WINDOW BEHAVIOR", &theme);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Default Startup View:");
                            egui::ComboBox::from_id_salt("app_startup_view_combo")
                                .selected_text(config.startup_view.label())
                                .width(170.0)
                                .show_ui(ui, |ui| {
                                    for &sv in StartupView::ALL {
                                        if ui
                                            .selectable_value(&mut config.startup_view, sv, sv.label())
                                            .changed()
                                        {
                                            config.start_in_immersive = sv == StartupView::Immersive;
                                            act.dirty_config = true;
                                            act.sound_toggle = true;
                                        }
                                    }
                                });
                        });
                        ui.add_space(4.0);
                        if ui
                            .checkbox(&mut config.start_with_windows, "Start OLauncher automatically with Windows")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                            act.toggle_autostart = Some(config.start_with_windows);
                        }
                        if ui
                            .checkbox(&mut config.minimize_on_launch, "Minimize OLauncher after launching a game")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui
                            .checkbox(&mut config.close_to_tray, "Close to System Tray (mini-launcher with top 5 games)")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui
                            .checkbox(&mut config.sleep_mode_when_hidden, "True Sleep Mode when hidden or playing (unload textures & trim RAM)")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }

                        ui.add_space(16.0);
                        section_title(ui, "LIBRARY & QUALITY OF LIFE", &theme);
                        ui.add_space(6.0);
                        if ui
                            .checkbox(&mut config.show_offline_games, "Show games from disconnected / offline drives")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.dirty_library = true;
                            act.sound_toggle = true;
                        }
                        if ui
                            .checkbox(&mut config.show_info_button_on_cards, "Show small ? game info button on cards")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui
                            .checkbox(&mut config.auto_backfill_art, "Automatically backfill missing covers & hero art (Steam public CDN)")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui
                            .checkbox(&mut config.confirm_before_delete, "Require confirmation before cleanup or deleting custom entries")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui
                            .checkbox(&mut config.show_clock_in_immersive, "Show local clock in Immersive Mode")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui
                            .checkbox(&mut config.gamepad_enabled, "Enable controller / gamepad navigation")
                            .changed()
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }

                        ui.add_space(16.0);
                        section_title(ui, "LANGUAGE (BETA)", &theme);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Language:");
                            egui::ComboBox::from_id_salt("app_settings_lang_combo")
                                .selected_text(config.language.label())
                                .width(160.0)
                                .show_ui(ui, |ui| {
                                    for &lang in AppLanguage::ALL {
                                        if ui
                                            .selectable_value(&mut config.language, lang, lang.label())
                                            .changed()
                                        {
                                            act.dirty_config = true;
                                            act.sound_toggle = true;
                                        }
                                    }
                                });
                        });
                        ui.label(
                            RichText::new("Filters game tips, Steam News, and patch notes to match this language.")
                                .font(body_font(10.5))
                                .color(rgb(theme.text_muted)),
                        );
                    });
                }

                AppSettingsTab::HotkeysInput => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "GLOBAL HOTKEYS", &theme);
                        ui.add_space(8.0);

                        let summon_parsed = crate::hotkey::parse_hotkey(&config.summon_hotkey);
                        let overlay_parsed = crate::hotkey::parse_hotkey(&config.overlay.hotkey);
                        let collision = config.global_hotkey_enabled
                            && config.overlay.hotkey_enabled
                            && summon_parsed.is_some()
                            && summon_parsed == overlay_parsed;
                        if collision {
                            egui::Frame::new()
                                .fill(rgba([246, 108, 108], 0.14))
                                .stroke(Stroke::new(1.0, rgba([246, 108, 108], 0.55)))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Hotkey conflict: Summon and Overlay share the same key combo. Pick two distinct shortcuts.")
                                            .font(semi_font(11.0))
                                            .color(rgb([246, 148, 148])),
                                    );
                                });
                            ui.add_space(8.0);
                        }

                        ui.horizontal(|ui| {
                            if ui
                                .checkbox(&mut config.global_hotkey_enabled, "Global summon hotkey (Show / Immersive)")
                                .changed()
                            {
                                act.dirty_config = true;
                                act.sound_toggle = true;
                            }
                            if config.global_hotkey_enabled {
                                let (txt, col) = if input.tray_hotkey_ok {
                                    ("REGISTERED", [106, 240, 178])
                                } else {
                                    ("CONFLICT / UNAVAILABLE", [246, 198, 86])
                                };
                                status_pill(ui, txt, col);
                            }
                        });
                        if config.global_hotkey_enabled
                            && crate::hotkey::hotkey_capture_button(
                                ui,
                                "settings_summon",
                                &mut config.summon_hotkey,
                                "Ctrl+Shift+G",
                            )
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui
                                .checkbox(&mut config.overlay.hotkey_enabled, "In-Game Overlay toggle hotkey")
                                .changed()
                            {
                                act.dirty_config = true;
                                act.sound_toggle = true;
                            }
                            if config.overlay.hotkey_enabled {
                                let (txt, col) = if input.overlay_hotkey_ok {
                                    ("REGISTERED", [106, 240, 178])
                                } else {
                                    ("CONFLICT / UNAVAILABLE", [246, 198, 86])
                                };
                                status_pill(ui, txt, col);
                            }
                        });
                        if config.overlay.hotkey_enabled
                            && crate::hotkey::hotkey_capture_button(
                                ui,
                                "settings_overlay",
                                &mut config.overlay.hotkey,
                                crate::overlay::OVERLAY_HOTKEY_LABEL,
                            )
                        {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }

                        ui.add_space(16.0);
                        section_title(ui, "KEYBOARD & GAMEPAD SHORTCUTS", &theme);
                        ui.add_space(6.0);
                        egui::Grid::new("shortcuts_table")
                            .num_columns(3)
                            .spacing([28.0, 6.0])
                            .striped(true)
                            .show(ui, |ui| {
                                ui.label(RichText::new("Action").font(mono_font(9.5)).color(rgb(theme.accent)));
                                ui.label(RichText::new("Keyboard").font(mono_font(9.5)).color(rgb(theme.accent)));
                                ui.label(RichText::new("Gamepad").font(mono_font(9.5)).color(rgb(theme.accent)));
                                ui.end_row();
                                for (action, kb, gp) in [
                                    ("Command Palette", "Ctrl+K", "View / Select"),
                                    ("Settings & Updates", "Ctrl+,", "-"),
                                    ("Toggle Immersive Mode", "F11", "Menu / Start"),
                                    ("Navigate Games", "Arrow Keys", "D-Pad / Left Stick"),
                                    ("Launch Selected", "Enter", "A / Cross"),
                                    ("Back / Close Top Modal", "Esc", "B / Circle"),
                                    ("Switch Library Filter Tab", "Tab", "LB / RB"),
                                    ("Spin Roulette Wheel", "Space (in modal)", "A / Cross"),
                                ] {
                                    ui.label(action);
                                    ui.label(RichText::new(kb).font(mono_font(10.5)));
                                    ui.label(RichText::new(gp).font(mono_font(10.5)).color(rgb(theme.text_muted)));
                                    ui.end_row();
                                }
                            });
                    });
                }

                AppSettingsTab::ScannerIntegrations => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        let idle = !input.scan_running;
                        if input.scan_running {
                            ui.label(
                                RichText::new("Scan currently running... scanner controls are temporarily locked.")
                                    .font(semi_font(11.0))
                                    .color(rgb([246, 198, 86])),
                            );
                            ui.add_space(6.0);
                        }
                        section_title(ui, "LAUNCHERS & SOURCES", &theme);
                        ui.add_space(6.0);
                        ui.add_enabled_ui(idle, |ui| {
                            egui::Grid::new("app_scanner_sources_grid")
                                .num_columns(3)
                                .spacing([28.0, 6.0])
                                .show(ui, |ui| {
                                    if ui.checkbox(&mut config.scanner.scan_steam, "Steam").changed() { act.dirty_config = true; }
                                    if ui.checkbox(&mut config.scanner.scan_epic, "Epic / Heroic").changed() { act.dirty_config = true; }
                                    if ui.checkbox(&mut config.scanner.scan_gog, "GOG Galaxy").changed() { act.dirty_config = true; }
                                    ui.end_row();
                                    if ui.checkbox(&mut config.scanner.scan_ubisoft, "Ubisoft Connect").changed() { act.dirty_config = true; }
                                    if ui.checkbox(&mut config.scanner.scan_ea, "EA App / Origin").changed() { act.dirty_config = true; }
                                    if ui.checkbox(&mut config.scanner.scan_battlenet, "Battle.net").changed() { act.dirty_config = true; }
                                    ui.end_row();
                                    if ui.checkbox(&mut config.scanner.scan_riot, "Riot Games").changed() { act.dirty_config = true; }
                                    if ui.checkbox(&mut config.scanner.scan_xbox, "Xbox / Store").changed() { act.dirty_config = true; }
                                    if ui.checkbox(&mut config.scanner.scan_other_launchers, "itch / Amazon / MC").changed() { act.dirty_config = true; }
                                    ui.end_row();
                                    if ui.checkbox(&mut config.scanner.scan_emulators, "Emulators & ROMs").changed() { act.dirty_config = true; }
                                    if ui.checkbox(&mut config.scanner.scan_standalone, "Smart Standalone").changed() { act.dirty_config = true; }
                                    if ui.checkbox(&mut config.scanner.deep_drive_scan, "Deep Drive Scan").changed() { act.dirty_config = true; }
                                    ui.end_row();
                                });
                            ui.add_space(10.0);
                            if ui.add(egui::Slider::new(&mut config.scanner.max_standalone_depth, 1..=5).text("Max Folder Depth")).changed() {
                                act.dirty_config = true;
                            }
                            if ui.add(egui::Slider::new(&mut config.scanner.min_confidence, 30..=95).text("Min Confidence Score")).changed() {
                                act.dirty_config = true;
                            }
                            ui.add_space(12.0);
                            section_title(ui, "DRIVES", &theme);
                            for d in input.drives {
                                let mut enabled = !config.scanner.excluded_drives.iter().any(|e| e.eq_ignore_ascii_case(&d.letter));
                                let label = format!(
                                    "{} ({}) - {} free / {}",
                                    d.letter,
                                    d.label,
                                    format_bytes(d.free_bytes),
                                    format_bytes(d.total_bytes),
                                );
                                if ui.checkbox(&mut enabled, label).changed() {
                                    if enabled {
                                        config.scanner.excluded_drives.retain(|e| !e.eq_ignore_ascii_case(&d.letter));
                                    } else {
                                        config.scanner.excluded_drives.push(d.letter.clone());
                                    }
                                    act.dirty_config = true;
                                }
                            }
                            ui.add_space(12.0);
                            section_title(ui, "CUSTOM SCAN FOLDERS", &theme);
                            ui.horizontal(|ui| {
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut ui_state.new_scan_dir)
                                        .hint_text("e.g. D:\\PortableGames")
                                        .desired_width(280.0),
                                );
                                let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if (ui.button("Add").clicked() || enter) && !ui_state.new_scan_dir.trim().is_empty() {
                                    config.scanner.custom_scan_dirs.push(ui_state.new_scan_dir.trim().to_string());
                                    ui_state.new_scan_dir.clear();
                                    act.dirty_config = true;
                                }
                                if ui.button("Browse...").clicked()
                                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                                {
                                    config.scanner.custom_scan_dirs.push(dir.to_string_lossy().to_string());
                                    act.dirty_config = true;
                                }
                            });
                            let mut rm_scan = None;
                            for (i, p) in config.scanner.custom_scan_dirs.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(p).font(mono_font(10.5)));
                                    if ui.small_button("Remove").clicked() {
                                        rm_scan = Some(i);
                                    }
                                });
                            }
                            if let Some(i) = rm_scan {
                                config.scanner.custom_scan_dirs.remove(i);
                                act.dirty_config = true;
                            }
                            ui.add_space(10.0);
                            section_title(ui, "EXCLUDED FOLDERS", &theme);
                            ui.horizontal(|ui| {
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut ui_state.new_exclude_dir)
                                        .hint_text("e.g. E:\\Work")
                                        .desired_width(280.0),
                                );
                                let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if (ui.button("Add").clicked() || enter) && !ui_state.new_exclude_dir.trim().is_empty() {
                                    config.scanner.excluded_dirs.push(ui_state.new_exclude_dir.trim().to_string());
                                    ui_state.new_exclude_dir.clear();
                                    act.dirty_config = true;
                                }
                                if ui.button("Browse...").clicked()
                                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                                {
                                    config.scanner.excluded_dirs.push(dir.to_string_lossy().to_string());
                                    act.dirty_config = true;
                                }
                            });
                            let mut rm_ex = None;
                            for (i, p) in config.scanner.excluded_dirs.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(p).font(mono_font(10.5)));
                                    if ui.small_button("Remove").clicked() {
                                        rm_ex = Some(i);
                                    }
                                });
                            }
                            if let Some(i) = rm_ex {
                                config.scanner.excluded_dirs.remove(i);
                                act.dirty_config = true;
                            }
                        });

                        ui.add_space(16.0);
                        section_title(ui, "STEAM WEB API (OPTIONAL ACHIEVEMENT SYNC)", &theme);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut config.steam_web_api_key)
                                        .password(!ui_state.reveal_steam_key)
                                        .hint_text("Steam Web API Key")
                                        .desired_width(240.0),
                                )
                                .changed()
                            {
                                act.dirty_config = true;
                            }
                            if ui
                                .button(if ui_state.reveal_steam_key { "Hide" } else { "Reveal" })
                                .clicked()
                            {
                                ui_state.reveal_steam_key = !ui_state.reveal_steam_key;
                            }
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut config.steam_id_64)
                                        .hint_text("SteamID64 or vanity")
                                        .desired_width(175.0),
                                )
                                .changed()
                            {
                                act.dirty_config = true;
                            }
                            if ui.button("Auto-Detect ID").clicked() {
                                if let Some(id) = crate::achievements_sync::detect_local_steam_id64() {
                                    config.steam_id_64 = id.clone();
                                    act.dirty_config = true;
                                    act.sound_toggle = true;
                                    act.toast = Some(format!("Detected SteamID64: {id}"));
                                } else {
                                    act.toast = Some("Could not find local Steam loginusers.vdf.".to_string());
                                }
                            }
                            if ui.button("Sync Now").clicked() {
                                act.sync_achievements = true;
                            }
                        });

                        ui.add_space(12.0);
                        section_title(ui, "STEAMGRIDDB ARTWORK (OPTIONAL)", &theme);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut config.steamgriddb_api_key)
                                        .password(!ui_state.reveal_sgdb_key)
                                        .hint_text("SteamGridDB API Key")
                                        .desired_width(290.0),
                                )
                                .changed()
                            {
                                act.dirty_config = true;
                            }
                            if ui
                                .button(if ui_state.reveal_sgdb_key { "Hide" } else { "Reveal" })
                                .clicked()
                            {
                                ui_state.reveal_sgdb_key = !ui_state.reveal_sgdb_key;
                            }
                        });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.add_enabled(idle, egui::Button::new("Run Smart Scan Across All Drives")).clicked() {
                                act.start_scan = true;
                            }
                            if ui.button("Backfill Missing Art").clicked() {
                                act.start_backfill = true;
                            }
                        });
                    });
                }

                AppSettingsTab::SystemDiagnostics => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "GRAPHICS & RENDER BACKEND (VULKAN / DX12)", &theme);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Active adapter: {}", input.active_gpu_label))
                                .font(mono_font(11.0))
                                .color(rgb(theme.text_muted)),
                        );
                        ui.horizontal_wrapped(|ui| {
                            for &gb in GpuBackend::ALL {
                                if pill_button(ui, gb.label(), config.gpu_backend == gb, &theme, None).clicked() {
                                    config.gpu_backend = gb;
                                    act.dirty_config = true;
                                    act.sound_toggle = true;
                                    act.toast = Some(format!(
                                        "GPU backend set to {}. Restart OLauncher to apply.",
                                        gb.label()
                                    ));
                                }
                            }
                        });

                        ui.add_space(14.0);
                        section_title(ui, "HARDWARE PROFILE", &theme);
                        let hw = input.hw_profile;
                        ui.label(RichText::new(format!("GPU: {}", hw.gpu_name)).font(mono_font(11.0)));
                        ui.label(RichText::new(format!("CPU: {} ({} threads)", hw.cpu_name, hw.cpu_cores)).font(mono_font(11.0)));
                        ui.label(RichText::new(format!("RAM: {} GB  ·  OS: {}", hw.ram_gb, hw.os_name)).font(mono_font(11.0)));

                        ui.add_space(14.0);
                        section_title(ui, "LIVE FOOTPRINT", &theme);
                        ui.label(
                            RichText::new(format!("Process RAM: {:.1} MB", input.cached_ram_mb))
                                .font(mono_font(12.0))
                                .color(rgb(theme.accent)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Unified Games: {} ({} offline, {} missing art)",
                                input.games.len(),
                                input.offline_count,
                                input.missing_art_count
                            ))
                            .font(mono_font(11.0)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "GPU Textures: {}  ·  Disk Art Cache: {}",
                                input.loaded_textures,
                                format_bytes(input.cached_art_bytes)
                            ))
                            .font(mono_font(11.0)),
                        );
                        ui.label(
                            RichText::new(format!("Data Dir: {}", input.storage.root.display()))
                                .font(mono_font(10.0))
                                .color(rgb(theme.text_muted)),
                        );

                        ui.add_space(12.0);
                        ui.horizontal_wrapped(|ui| {
                            for &src in GameSource::ALL {
                                let cnt = input.games.iter().filter(|g| g.source == src).count();
                                if cnt > 0 {
                                    ui.label(
                                        RichText::new(format!("{}: {cnt}", src.label()))
                                            .font(mono_font(10.5))
                                            .color(rgb(src.badge_rgb())),
                                    );
                                }
                            }
                        });

                        ui.add_space(16.0);
                        section_title(ui, "MAINTENANCE & BACKUP", &theme);
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Open Data Folder").clicked() {
                                act.open_config_dir = true;
                            }
                            if ui.button("Open Updates Folder").clicked() {
                                act.open_updates_dir = true;
                            }
                            if ui.button("Export Library JSON").clicked()
                                && let Some(p) = rfd::FileDialog::new()
                                    .set_file_name("olauncher_library_backup.json")
                                    .add_filter("JSON", &["json"])
                                    .save_file()
                            {
                                let data = LibraryData {
                                    games: input.games.to_vec(),
                                    scan_version: 1,
                                };
                                act.toast = Some(match write_json_atomic(&p, &data) {
                                    Ok(()) => format!("Exported library backup to {}", p.display()),
                                    Err(e) => e,
                                });
                            }
                            if ui.button("Import Library JSON").clicked()
                                && let Some(p) = rfd::FileDialog::new()
                                    .add_filter("JSON", &["json"])
                                    .pick_file()
                            {
                                if let Some(imported) = read_json::<LibraryData>(&p) {
                                    act.toast = Some(format!(
                                        "Imported {} games from backup.",
                                        imported.games.len()
                                    ));
                                    act.imported_library = Some(imported);
                                } else {
                                    act.toast = Some("Invalid library backup JSON.".to_string());
                                }
                            }
                            if ui.button("Export Style Pack (.obundle.json)").clicked()
                                && let Some(p) = rfd::FileDialog::new()
                                    .set_file_name("my_olauncher_style.obundle.json")
                                    .add_filter("OLauncher Style Pack", &["json"])
                                    .save_file()
                            {
                                let bundle = crate::models::ThemeBundle::from_config(
                                    config.theme.preset_name.clone(),
                                    config,
                                );
                                act.toast = Some(match write_json_atomic(&p, &bundle) {
                                    Ok(()) => format!("Exported Style Pack to {}", p.display()),
                                    Err(e) => e,
                                });
                            }
                            if ui.button("Import Style Pack...").clicked()
                                && let Some(p) = rfd::FileDialog::new()
                                    .add_filter("OLauncher Style Pack", &["json"])
                                    .pick_file()
                            {
                                if let Some(bundle) = read_json::<crate::models::ThemeBundle>(&p) {
                                    bundle.apply_to_config(config);
                                    act.dirty_config = true;
                                    act.toast = Some(format!("Applied Style Pack: {}", bundle.name));
                                } else {
                                    act.toast = Some("Invalid Style Pack file.".to_string());
                                }
                            }
                        });

                        ui.add_space(14.0);
                        section_title(ui, "DESTRUCTIVE ACTIONS", &theme);
                        if ui_state.confirm_clear_cache {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Clear cached cover/hero images on disk?").color(rgb([246, 198, 86])));
                                if ui.button("Confirm Clear").clicked() {
                                    act.clear_art_cache = true;
                                    ui_state.confirm_clear_cache = false;
                                }
                                if ui.button("Cancel").clicked() {
                                    ui_state.confirm_clear_cache = false;
                                }
                            });
                        } else if ui.button("Clear Disk Art Cache...").clicked() {
                            ui_state.confirm_clear_cache = true;
                        }

                        ui.add_space(4.0);
                        if ui_state.confirm_reset_profile {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Reset XP, level, streaks, and built-in achievements?").color(rgb([255, 168, 168])));
                                if ui.button(RichText::new("Confirm Reset").color(rgb([246, 108, 108]))).clicked() {
                                    act.reset_profile = true;
                                    ui_state.confirm_reset_profile = false;
                                }
                                if ui.button("Cancel").clicked() {
                                    ui_state.confirm_reset_profile = false;
                                }
                            });
                        } else if ui.button(RichText::new("Reset Profile Progression...").color(rgb([246, 138, 138]))).clicked() {
                            ui_state.confirm_reset_profile = true;
                        }
                    });
                }
            }
            ui.add_space(24.0);
        });

    act
}
