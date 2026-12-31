use crate::audio::UiSound;
use crate::models::{
    AppConfig, AppLanguage, CursorShape, DriveInfo, GameEntry, GameSource, GpuBackend, LibraryData,
    ParticleStyle, QualityMode, ShaderStyle, SoundProfile, StartupView, ThemeConfig,
};
use crate::progression::{
    cursor_requirement, font_requirement, particle_requirement, shader_requirement,
    theme_requirement,
};
use crate::storage::{StoragePaths, format_bytes, read_json, write_json_atomic};
use crate::theme::{
    FONT_CATALOG, all_builtin_presets, all_unlockable_presets, apply_preset_bundle,
    preset_obsidian, rgb, rgb_to_hex, rgba,
};
use crate::ui::components::{IconKind, body_font, mono_font, paint_icon, pill_button, semi_font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Theme,
    Effects,
    Cursor,
    Audio,
    Scanner,
    Data,
}

impl SettingsTab {
    pub const ALL: &'static [SettingsTab] = &[
        SettingsTab::General,
        SettingsTab::Theme,
        SettingsTab::Effects,
        SettingsTab::Cursor,
        SettingsTab::Audio,
        SettingsTab::Scanner,
        SettingsTab::Data,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Theme => "Theme & Colors",
            SettingsTab::Effects => "Effects & Motion",
            SettingsTab::Cursor => "Cursor Studio",
            SettingsTab::Audio => "Audio Lab",
            SettingsTab::Scanner => "Scanner & APIs",
            SettingsTab::Data => "Data & Backup",
        }
    }

    pub fn icon(self) -> IconKind {
        match self {
            SettingsTab::General => IconKind::Layers,
            SettingsTab::Theme => IconKind::Palette,
            SettingsTab::Effects => IconKind::Sparkles,
            SettingsTab::Cursor => IconKind::Cursor,
            SettingsTab::Audio => IconKind::Volume(true),
            SettingsTab::Scanner => IconKind::Drive,
            SettingsTab::Data => IconKind::Database,
        }
    }
}

pub struct UpdateUiState<'a> {
    pub version: &'a str,
    pub status: &'a str,
    pub installed: bool,
    pub busy: bool,
    pub can_install: bool,
    pub can_download: bool,
}

#[derive(Default)]
pub struct SettingsActions {
    pub dirty_config: bool,
    pub dirty_library: bool,
    pub theme_changed: bool,
    pub font_changed: bool,
    pub refresh_themes: bool,
    pub test_sound: Option<UiSound>,
    pub sound_toggle: bool,
    pub start_scan: bool,
    pub start_backfill: bool,
    pub sync_achievements: bool,
    pub clear_art_cache: bool,
    pub open_config_dir: bool,
    pub reset_profile: bool,
    pub toggle_autostart: Option<bool>,
    pub check_updates: bool,
    pub download_update: bool,
    pub install_update: bool,
    pub toast: Option<String>,
    pub back_to_library: bool,
    pub track_theme: Option<String>,
    pub track_font: Option<String>,
    pub track_cursor: Option<String>,
    pub track_shader: Option<String>,
    pub track_particle: Option<String>,
    pub track_audio: Option<String>,
    pub imported_library: Option<LibraryData>,
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_view(
    ui: &mut Ui,
    tab: &mut SettingsTab,
    config: &mut AppConfig,
    games: &[GameEntry],
    drives: &[DriveInfo],
    active_gpu_label: &str,
    user_level: u32,
    best_streak: u32,
    unlocked_ach_count: usize,
    missing_art_count: usize,
    offline_count: usize,
    loaded_textures: usize,
    cached_ram_mb: f64,
    cached_art_bytes: u64,
    saved_themes: &[(String, ThemeConfig)],
    storage: &StoragePaths,
    update: &UpdateUiState<'_>,
    custom_theme_name: &mut String,
    reveal_api_key: &mut bool,
    confirm_reset_profile: &mut bool,
    new_scan_dir: &mut String,
    new_exclude_dir: &mut String,
) -> SettingsActions {
    let mut act = SettingsActions::default();
    let theme = config.theme.clone();

    ui.horizontal(|ui| {
        if pill_button(ui, "Back to Library", false, &theme, None).clicked() {
            act.back_to_library = true;
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new("Customization Studio")
                .font(semi_font(20.0))
                .color(rgb(theme.text)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "Lv. {user_level}  ·  {unlocked_ach_count} Achievements"
                ))
                .font(mono_font(10.5))
                .color(rgb(theme.accent)),
            );
        });
    });
    ui.add_space(10.0);

    // Tab bar
    ui.horizontal_wrapped(|ui| {
        for &t in SettingsTab::ALL {
            let active = *tab == t;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(138.0, 32.0), Sense::click());
            let bg = if active {
                rgba(theme.accent, 0.2)
            } else if resp.hovered() {
                rgba(theme.surface_elevated, 0.9)
            } else {
                rgba(theme.surface, 0.55)
            };
            let stroke = if active {
                rgba(theme.accent, 0.8)
            } else {
                rgba(theme.border, theme.border_opacity * 0.6)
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
                semi_font(11.5),
                if active {
                    rgb(theme.text)
                } else {
                    rgb(theme.text_muted)
                },
            );
            if resp.clicked() {
                *tab = t;
            }
        }
    });

    ui.add_space(10.0);

    egui::ScrollArea::vertical()
        .id_salt("settings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let card_frame = egui::Frame::new()
                .fill(rgba(theme.surface, 0.80))
                .stroke(Stroke::new(1.0, rgba(theme.border, theme.border_opacity)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(22));
            let panel_w = ui.available_width().max(420.0);

            match *tab {
                SettingsTab::General => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "GRAPHICS & RENDER BACKEND (VULKAN / DX12)", &theme);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("Active adapter: {active_gpu_label}"))
                                .font(mono_font(11.0))
                                .color(rgb(theme.text_muted)),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for &gb in GpuBackend::ALL {
                                if pill_button(ui, gb.label(), config.gpu_backend == gb, &theme, None).clicked() {
                                    config.gpu_backend = gb;
                                    act.dirty_config = true;
                                    act.sound_toggle = true;
                                    act.toast = Some(format!("GPU backend set to {}. Restart OLauncher to apply.", gb.label()));
                                }
                            }
                        });
                        ui.label(
                            RichText::new("Vulkan is bundled natively alongside DirectX 12. Changing backends takes effect after restarting OLauncher.")
                                .font(body_font(11.0))
                                .color(rgb(theme.text_muted)),
                        );

                        ui.add_space(16.0);
                        section_title(ui, "TYPOGRAPHY & UNLOCKABLE FONTS", &theme);
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for f in FONT_CATALOG {
                                let req = font_requirement(f.id);
                                let ok = req.is_met(user_level, best_streak, unlocked_ach_count);
                                let active = config.font_id == f.id;
                                let label = if ok {
                                    f.label.to_string()
                                } else {
                                    format!("{} [{}]", f.label, req.label())
                                };
                                let btn = ui.add_enabled(
                                    ok,
                                    egui::Button::selectable(active, label),
                                );
                                if btn.clicked() {
                                    config.font_id = f.id.to_string();
                                    act.dirty_config = true;
                                    act.font_changed = true;
                                    act.sound_toggle = true;
                                    act.track_font = Some(f.id.to_string());
                                }
                            }
                        });

                        ui.add_space(16.0);
                        section_title(ui, "STARTUP & WINDOW BEHAVIOR", &theme);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Default Startup View:");
                            egui::ComboBox::from_id_salt("startup_view_combo")
                                .selected_text(config.startup_view.label())
                                .width(160.0)
                                .show_ui(ui, |ui| {
                                    for &sv in StartupView::ALL {
                                        if ui.selectable_value(&mut config.startup_view, sv, sv.label()).changed() {
                                            config.start_in_immersive = sv == StartupView::Immersive;
                                            act.dirty_config = true;
                                            act.sound_toggle = true;
                                        }
                                    }
                                });
                        });
                        if ui.checkbox(&mut config.start_with_windows, "Start OLauncher automatically with Windows").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                            act.toggle_autostart = Some(config.start_with_windows);
                        }
                        if ui.checkbox(&mut config.minimize_on_launch, "Minimize OLauncher after launching a game").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.close_to_tray, "Close to System Tray (mini-launcher with top 5 games)").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.sleep_mode_when_hidden, "True Sleep Mode when hidden or playing (unload textures & trim RAM)").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.global_hotkey_enabled, "Global summon hotkey: Ctrl+Shift+G (restart to toggle)").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.adaptive_palette, "Dynamic Per-Game Adaptive Palette (match glow to selected cover art)").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.gamepad_enabled, "Enable controller / gamepad navigation").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }

                        ui.add_space(16.0);
                        section_title(ui, "LANGUAGE (BETA)", &theme);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Language (Beta):");
                            egui::ComboBox::from_id_salt("app_language_combo")
                                .selected_text(config.language.label())
                                .width(160.0)
                                .show_ui(ui, |ui| {
                                    for &lang in AppLanguage::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut config.language,
                                                lang,
                                                lang.label(),
                                            )
                                            .changed()
                                        {
                                            act.dirty_config = true;
                                            act.sound_toggle = true;
                                        }
                                    }
                                });
                        });
                        ui.label(
                            RichText::new("Filters game tips, Steam News, and patch notes to match this language (hiding non-matching entries such as Russian/Cyrillic or CJK). Additional languages and translation will be added later.")
                                .font(body_font(11.0))
                                .color(rgb(theme.text_muted)),
                        );

                        ui.add_space(16.0);
                        section_title(ui, "UPDATES & VERSION", &theme);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "OLauncher v{}  -  {} build",
                                update.version,
                                if update.installed { "Installed" } else { "Portable" }
                            ))
                            .font(mono_font(11.0))
                            .color(rgb(theme.text)),
                        );
                        ui.label(
                            RichText::new(update.status)
                                .font(body_font(11.0))
                                .color(rgb(theme.text_muted)),
                        );
                        if !update.installed {
                            ui.label(
                                RichText::new("Portable build: updates download to %LOCALAPPDATA%\\OLauncher\\updates for manual replacement. Run the installer for automatic in-place updates.")
                                    .font(body_font(11.0))
                                    .color(rgb(theme.text_muted)),
                            );
                        }
                        if ui.checkbox(&mut config.auto_update, "Automatically check for and download updates in the background").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let check = ui.add_enabled(!update.busy, egui::Button::new("Check for Updates"));
                            if check.clicked() {
                                act.check_updates = true;
                                act.sound_toggle = true;
                            }
                            if update.can_download && pill_button(ui, "Download Update", true, &theme, None).clicked() {
                                act.download_update = true;
                                act.sound_toggle = true;
                            }
                            if update.can_install && pill_button(ui, "Install & Restart", true, &theme, None).clicked() {
                                act.install_update = true;
                            }
                        });

                        ui.add_space(16.0);
                        section_title(ui, "LIBRARY & QUALITY OF LIFE", &theme);
                        ui.add_space(6.0);
                        if ui.checkbox(&mut config.show_offline_games, "Show games from disconnected / offline drives").changed() {
                            act.dirty_config = true;
                            act.dirty_library = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.show_info_button_on_cards, "Show small ? game info button on cards").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.auto_backfill_art, "Automatically backfill missing covers & hero art (Steam public CDN)").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.confirm_before_delete, "Require confirmation before cleanup or deleting a custom entry").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.low_motion_idle, "Lower background framerate when idle (extra low footprint)").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                        if ui.checkbox(&mut config.show_clock_in_immersive, "Show local clock in Immersive Mode").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
                    });
                }

                SettingsTab::Theme => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "CORE THEME PRESETS (ALWAYS UNLOCKED)", &theme);
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                            for (preset, sh, pt, snd) in all_builtin_presets() {
                                let is_cur = config.theme.preset_name == preset.preset_name;
                                if draw_preset_swatch(ui, preset, is_cur, true, "", &theme).clicked() {
                                    let name = preset.preset_name.clone();
                                    apply_preset_bundle(
                                        &mut config.theme,
                                        &mut config.effects,
                                        &mut config.audio.profile,
                                        preset.clone(),
                                        *sh,
                                        *pt,
                                        *snd,
                                    );
                                    act.dirty_config = true;
                                    act.theme_changed = true;
                                    act.track_theme = Some(name);
                                }
                            }
                        });

                        ui.add_space(16.0);
                        section_title(ui, "UNLOCKABLE THEMES (EARN XP, STREAKS & ACHIEVEMENTS)", &theme);
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                            for (preset, sh, pt, snd) in all_unlockable_presets() {
                                let req = theme_requirement(&preset.preset_name);
                                let unlocked = req.is_met(user_level, best_streak, unlocked_ach_count);
                                let is_cur = config.theme.preset_name == preset.preset_name;
                                let resp = draw_preset_swatch(ui, preset, is_cur, unlocked, &req.label(), &theme);
                                if unlocked && resp.clicked() {
                                    let name = preset.preset_name.clone();
                                    apply_preset_bundle(
                                        &mut config.theme,
                                        &mut config.effects,
                                        &mut config.audio.profile,
                                        preset.clone(),
                                        *sh,
                                        *pt,
                                        *snd,
                                    );
                                    act.dirty_config = true;
                                    act.theme_changed = true;
                                    act.track_theme = Some(name);
                                }
                            }
                        });

                        if !saved_themes.is_empty() {
                            ui.add_space(14.0);
                            section_title(ui, "SAVED CUSTOM THEMES", &theme);
                            ui.horizontal_wrapped(|ui| {
                                for (name, tcfg) in saved_themes {
                                    let resp = pill_button(
                                        ui,
                                        name,
                                        config.theme.preset_name == *name,
                                        &theme,
                                        Some(tcfg.accent),
                                    );
                                    if resp.clicked() {
                                        config.theme = tcfg.clone();
                                        act.dirty_config = true;
                                        act.theme_changed = true;
                                    }
                                    resp.context_menu(|ui| {
                                        if ui.button("Delete Theme").clicked() {
                                            let path = storage.themes_dir.join(format!(
                                                "{}.json",
                                                crate::storage::sanitize_filename(name)
                                            ));
                                            let _ = std::fs::remove_file(path);
                                            act.refresh_themes = true;
                                            act.toast = Some(format!("Deleted theme '{name}'."));
                                            ui.close();
                                        }
                                    });
                                }
                            });
                        }

                        ui.add_space(16.0);
                        section_title(ui, "CUSTOM PALETTE", &theme);
                        ui.add_space(6.0);
                        let mut palette_changed = false;
                        egui::Grid::new("palette_grid")
                            .num_columns(3)
                            .spacing([26.0, 10.0])
                            .show(ui, |ui| {
                                color_row(ui, "Background", &mut config.theme.bg, &mut palette_changed);
                                color_row(ui, "Surface", &mut config.theme.surface, &mut palette_changed);
                                color_row(ui, "Elevated", &mut config.theme.surface_elevated, &mut palette_changed);
                                ui.end_row();
                                color_row(ui, "Primary Text", &mut config.theme.text, &mut palette_changed);
                                color_row(ui, "Muted Text", &mut config.theme.text_muted, &mut palette_changed);
                                color_row(ui, "Border", &mut config.theme.border, &mut palette_changed);
                                ui.end_row();
                                color_row(ui, "Primary Accent", &mut config.theme.accent, &mut palette_changed);
                                color_row(ui, "Secondary Accent", &mut config.theme.accent_secondary, &mut palette_changed);
                                color_row(ui, "Glow Halo", &mut config.theme.glow, &mut palette_changed);
                                ui.end_row();
                            });

                        ui.add_space(16.0);
                        section_title(ui, "LAYOUT & CHROME", &theme);
                        ui.add_space(6.0);
                        if ui.add(egui::Slider::new(&mut config.theme.ui_scale, 0.85..=1.3).text("UI Scale")).changed() {
                            palette_changed = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.theme.card_radius, 2.0..=22.0).text("Card Corner Radius")).changed() {
                            palette_changed = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.theme.card_spacing, 8.0..=26.0).text("Card Spacing")).changed() {
                            palette_changed = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.theme.surface_opacity, 0.35..=1.0).text("Panel Opacity")).changed() {
                            palette_changed = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.theme.border_opacity, 0.05..=1.0).text("Border Opacity")).changed() {
                            palette_changed = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.theme.glow_intensity, 0.0..=1.5).text("Hover Glow Intensity")).changed() {
                            palette_changed = true;
                        }
                        if palette_changed {
                            act.dirty_config = true;
                            act.theme_changed = true;
                        }
                        ui.add_space(6.0);
                        if ui.checkbox(&mut config.theme.show_card_badges, "Show source badges on cards").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.theme.show_drive_badges, "Show drive badges on cards").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.theme.show_hero_spotlight, "Show Hero Spotlight banner").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.show_sidebar, "Show left sidebar").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.show_status_bar, "Show bottom status bar").changed() {
                            act.dirty_config = true;
                        }

                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(custom_theme_name).hint_text("My Custom Theme").desired_width(200.0));
                            if ui.button("Save Preset").clicked() {
                                let name = if custom_theme_name.trim().is_empty() {
                                    "Custom Theme".to_string()
                                } else {
                                    custom_theme_name.trim().to_string()
                                };
                                config.theme.preset_name = name.clone();
                                match storage.save_theme_file(&name, &config.theme) {
                                    Ok(_) => {
                                        act.toast = Some(format!("Saved theme '{name}'."));
                                        act.dirty_config = true;
                                        act.refresh_themes = true;
                                    }
                                    Err(e) => act.toast = Some(e),
                                }
                            }
                            if ui.button("Export JSON").clicked()
                                && let Some(p) = rfd::FileDialog::new()
                                    .set_file_name("olauncher_theme.json")
                                    .add_filter("JSON", &["json"])
                                    .save_file()
                            {
                                act.toast = Some(match write_json_atomic(&p, &config.theme) {
                                    Ok(()) => format!("Exported theme to {}", p.display()),
                                    Err(e) => e,
                                });
                            }
                            if ui.button("Import JSON").clicked()
                                && let Some(p) = rfd::FileDialog::new()
                                    .add_filter("JSON", &["json"])
                                    .pick_file()
                            {
                                if let Some(imported) = read_json::<ThemeConfig>(&p) {
                                    config.theme = imported;
                                    act.dirty_config = true;
                                    act.theme_changed = true;
                                    act.toast = Some("Imported theme.".to_string());
                                } else {
                                    act.toast = Some("Invalid theme JSON file.".to_string());
                                }
                            }
                        });
                    });
                }

                SettingsTab::Effects => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "BACKGROUND SHADER", &theme);
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for &st in ShaderStyle::ALL {
                                let req = shader_requirement(st);
                                let ok = req.is_met(user_level, best_streak, unlocked_ach_count);
                                let label = if ok { st.label().to_string() } else { format!("{} [{}]", st.label(), req.label()) };
                                if ui.add_enabled(ok, egui::Button::selectable(config.effects.shader_style == st, label)).clicked() {
                                    config.effects.shader_style = st;
                                    act.dirty_config = true;
                                    act.sound_toggle = true;
                                    act.track_shader = Some(st.id_key().to_string());
                                }
                            }
                        });
                        ui.add_space(8.0);
                        if ui.add(egui::Slider::new(&mut config.effects.shader_speed, 0.0..=2.5).text("Shader Speed")).changed() {
                            act.dirty_config = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.effects.shader_intensity, 0.0..=1.5).text("Shader Intensity")).changed() {
                            act.dirty_config = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.effects.vignette, 0.0..=1.0).text("Vignette")).changed() {
                            act.dirty_config = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.effects.film_grain, 0.0..=0.5).text("Film Grain")).changed() {
                            act.dirty_config = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.effects.hero_tint_strength, 0.0..=1.0).text("Dynamic Hero Tint")).changed() {
                            act.dirty_config = true;
                        }

                        ui.add_space(16.0);
                        section_title(ui, "PARTICLES", &theme);
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for &ps in ParticleStyle::ALL {
                                let req = particle_requirement(ps);
                                let ok = req.is_met(user_level, best_streak, unlocked_ach_count);
                                let label = if ok { ps.label().to_string() } else { format!("{} [{}]", ps.label(), req.label()) };
                                if ui.add_enabled(ok, egui::Button::selectable(config.effects.particle_style == ps, label)).clicked() {
                                    config.effects.particle_style = ps;
                                    act.dirty_config = true;
                                    act.sound_toggle = true;
                                    act.track_particle = Some(ps.id_key().to_string());
                                }
                            }
                        });
                        ui.add_space(8.0);
                        if ui.add(egui::Slider::new(&mut config.effects.particle_density, 0.0..=1.0).text("Particle Density")).changed() {
                            act.dirty_config = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.effects.particle_speed, 0.1..=2.5).text("Particle Speed")).changed() {
                            act.dirty_config = true;
                        }

                        ui.add_space(16.0);
                        section_title(ui, "PERFORMANCE & MOTION", &theme);
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for &qm in QualityMode::ALL {
                                if pill_button(ui, qm.label(), config.effects.quality_mode == qm, &theme, None).clicked() {
                                    config.effects.quality_mode = qm;
                                    act.dirty_config = true;
                                    act.sound_toggle = true;
                                }
                            }
                        });
                        ui.add_space(8.0);
                        if ui.add(egui::Slider::new(&mut config.effects.card_hover_lift, 0.0..=14.0).text("Card Hover Lift")).changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.effects.smooth_animations, "Enable smooth spring animations").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.effects.pause_when_unfocused, "Pause animations when unfocused (low footprint)").changed() {
                            act.dirty_config = true;
                        }
                    });
                }

                SettingsTab::Cursor => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "CURSOR SHAPE", &theme);
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for &cs in CursorShape::ALL {
                                let req = cursor_requirement(cs);
                                let ok = req.is_met(user_level, best_streak, unlocked_ach_count);
                                let label = if ok { cs.label().to_string() } else { format!("{} [{}]", cs.label(), req.label()) };
                                if ui.add_enabled(ok, egui::Button::selectable(config.cursor.shape == cs, label)).clicked() {
                                    config.cursor.shape = cs;
                                    act.dirty_config = true;
                                    act.sound_toggle = true;
                                    act.track_cursor = Some(cs.id_key().to_string());
                                }
                            }
                        });
                        ui.add_space(12.0);
                        if ui.add(egui::Slider::new(&mut config.cursor.size, 0.6..=2.0).text("Scale")).changed() {
                            act.dirty_config = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.cursor.smoothness, 0.0..=0.88).text("Smoothing / Inertia")).changed() {
                            act.dirty_config = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.cursor.opacity, 0.25..=1.0).text("Opacity")).changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.cursor.trail_enabled, "Enable motion trail").changed() {
                            act.dirty_config = true;
                        }
                        if config.cursor.trail_enabled
                            && ui.add(egui::Slider::new(&mut config.cursor.trail_length, 4..=36).text("Trail Length")).changed()
                        {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.cursor.glow_enabled, "Enable ambient accent glow").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.cursor.click_ripple, "Enable click ripple wave").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.cursor.hover_morph, "Morph over interactive controls").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.cursor.use_theme_accent, "Match theme accent color").changed() {
                            act.dirty_config = true;
                        }
                        if !config.cursor.use_theme_accent {
                            color_row(ui, "Custom Cursor Color", &mut config.cursor.custom_color, &mut act.dirty_config);
                        }

                        ui.add_space(14.0);
                        section_title(ui, "LIVE TEST PAD", &theme);
                        let (pad, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(560.0), 120.0), Sense::hover());
                        ui.painter().rect(
                            pad,
                            CornerRadius::same(12),
                            rgba(theme.bg, 0.65),
                            Stroke::new(1.0, rgba(theme.accent, 0.4)),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().text(
                            pad.center(),
                            Align2::CENTER_CENTER,
                            "Glide and click here to test trail, smoothing, glow, and ripple",
                            body_font(12.0),
                            rgb(theme.text_muted),
                        );
                    });
                }

                SettingsTab::Audio => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "FLAT UI AUDIO ENGINE", &theme);
                        ui.label(
                            RichText::new("Minimal, matte, dry micro-clicks and tactile cues engineered for clean UI feedback.")
                                .font(body_font(11.5))
                                .color(rgb(theme.text_muted)),
                        );
                        ui.add_space(6.0);
                        if ui.checkbox(&mut config.audio.enabled, "Enable UI sound effects").changed() {
                            act.dirty_config = true;
                        }
                        if ui.add(egui::Slider::new(&mut config.audio.volume, 0.0..=1.0).text("Master Volume")).changed() {
                            act.dirty_config = true;
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new("Profile").font(body_font(11.5)).color(rgb(theme.text_muted)));
                        ui.horizontal_wrapped(|ui| {
                            for &sp in SoundProfile::ALL {
                                if pill_button(ui, sp.label(), config.audio.profile == sp, &theme, None).clicked() {
                                    config.audio.profile = sp;
                                    act.dirty_config = true;
                                    act.test_sound = Some(UiSound::Select);
                                    act.track_audio = Some(sp.id_key().to_string());
                                }
                            }
                        });
                        ui.add_space(10.0);
                        if ui.checkbox(&mut config.audio.play_on_hover, "Hover micro-tick").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.audio.play_on_click, "Select / Back / Tab / Toggle / Filter / Modal clicks").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.audio.play_on_launch, "Game launch confirmation").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.audio.play_on_achievement, "Achievement / Level Up / Streak cues").changed() {
                            act.dirty_config = true;
                        }
                        if ui.checkbox(&mut config.audio.play_on_alerts, "Scan done / Error / Cleanup / Notify cues").changed() {
                            act.dirty_config = true;
                        }
                        ui.add_space(12.0);
                        section_title(ui, "SOUNDBOARD PREVIEW (17 UI CUES)", &theme);
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for &snd in UiSound::ALL {
                                if ui.button(snd.label()).clicked() {
                                    act.test_sound = Some(snd);
                                }
                            }
                        });
                    });
                }

                SettingsTab::Scanner => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "LAUNCHERS & SOURCES", &theme);
                        ui.add_space(6.0);
                        egui::Grid::new("scanner_sources_grid")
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

                        ui.add_space(14.0);
                        section_title(ui, "DRIVES", &theme);
                        ui.add_space(4.0);
                        for d in drives {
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

                        ui.add_space(14.0);
                        section_title(ui, "CUSTOM SCAN FOLDERS", &theme);
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(new_scan_dir).hint_text("e.g. D:\\PortableGames").desired_width(280.0));
                            if ui.button("Add").clicked() && !new_scan_dir.trim().is_empty() {
                                config.scanner.custom_scan_dirs.push(new_scan_dir.trim().to_string());
                                new_scan_dir.clear();
                                act.dirty_config = true;
                            }
                            if ui.button("Browse...").clicked()
                                && let Some(dir) = rfd::FileDialog::new().pick_folder()
                            {
                                config.scanner.custom_scan_dirs.push(dir.to_string_lossy().to_string());
                                act.dirty_config = true;
                            }
                        });
                        let mut remove_scan = None;
                        for (idx, p) in config.scanner.custom_scan_dirs.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(p).font(mono_font(11.0)));
                                if ui.small_button("Remove").clicked() {
                                    remove_scan = Some(idx);
                                }
                            });
                        }
                        if let Some(i) = remove_scan {
                            config.scanner.custom_scan_dirs.remove(i);
                            act.dirty_config = true;
                        }

                        ui.add_space(10.0);
                        section_title(ui, "EXCLUDED FOLDERS", &theme);
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(new_exclude_dir).hint_text("e.g. E:\\Work").desired_width(280.0));
                            if ui.button("Add").clicked() && !new_exclude_dir.trim().is_empty() {
                                config.scanner.excluded_dirs.push(new_exclude_dir.trim().to_string());
                                new_exclude_dir.clear();
                                act.dirty_config = true;
                            }
                            if ui.button("Browse...").clicked()
                                && let Some(dir) = rfd::FileDialog::new().pick_folder()
                            {
                                config.scanner.excluded_dirs.push(dir.to_string_lossy().to_string());
                                act.dirty_config = true;
                            }
                        });
                        let mut remove_ex = None;
                        for (idx, p) in config.scanner.excluded_dirs.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(p).font(mono_font(11.0)));
                                if ui.small_button("Remove").clicked() {
                                    remove_ex = Some(idx);
                                }
                            });
                        }
                        if let Some(i) = remove_ex {
                            config.scanner.excluded_dirs.remove(i);
                            act.dirty_config = true;
                        }

                        ui.add_space(14.0);
                        section_title(ui, "STEAM WEB API (OPTIONAL ACHIEVEMENT SYNC)", &theme);
                        ui.label(
                            RichText::new("Optional: add your Steam Web API key + SteamID64 to pull real unlocked achievements for your Steam games. Stored locally in config.json.")
                                .font(body_font(11.0))
                                .color(rgb(theme.text_muted)),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut config.steam_web_api_key)
                                        .password(!*reveal_api_key)
                                        .hint_text("Steam Web API Key")
                                        .desired_width(240.0),
                                )
                                .changed()
                            {
                                act.dirty_config = true;
                            }
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut config.steam_id_64)
                                        .hint_text("SteamID64 or vanity name")
                                        .desired_width(180.0),
                                )
                                .changed()
                            {
                                act.dirty_config = true;
                            }
                            if ui.button("Auto-Detect ID").on_hover_text("Read SteamID64 from local Steam loginusers.vdf").clicked() {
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

                        ui.add_space(14.0);
                        section_title(ui, "STEAMGRIDDB ARTWORK (OPTIONAL)", &theme);
                        ui.label(
                            RichText::new("Optional SteamGridDB API key for non-Steam fallback artwork. Backfill automatically checks Steam public CDN first without needing a key.")
                                .font(body_font(11.0))
                                .color(rgb(theme.text_muted)),
                        );
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut config.steamgriddb_api_key)
                                        .password(!*reveal_api_key)
                                        .hint_text("SteamGridDB API Key")
                                        .desired_width(290.0),
                                )
                                .changed()
                            {
                                act.dirty_config = true;
                            }
                            ui.checkbox(reveal_api_key, "Reveal keys");
                        });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Run Smart Scan Across All Drives").clicked() {
                                act.start_scan = true;
                            }
                            if ui.button("Backfill Missing Art").clicked() {
                                act.start_backfill = true;
                            }
                        });
                    });
                }

                SettingsTab::Data => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "LIVE FOOTPRINT", &theme);
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("Process RAM:  {cached_ram_mb:.1} MB")).font(mono_font(12.5)).color(rgb(theme.accent)));
                        ui.label(RichText::new(format!("GPU Backend:  {active_gpu_label}")).font(mono_font(12.0)));
                        ui.label(RichText::new(format!("Unified Games:  {} ({offline_count} offline, {missing_art_count} missing art)", games.len())).font(mono_font(12.0)));
                        ui.label(RichText::new(format!("GPU Textures:  {loaded_textures}")).font(mono_font(12.0)));
                        ui.label(RichText::new(format!("Disk Art Cache:  {}", format_bytes(cached_art_bytes))).font(mono_font(12.0)));
                        ui.label(RichText::new(format!("Config Dir:  {}", storage.root.display())).font(mono_font(10.5)).color(rgb(theme.text_muted)));

                        ui.add_space(14.0);
                        section_title(ui, "SCAN HEALTH SUMMARY", &theme);
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for &src in GameSource::ALL {
                                let cnt = games.iter().filter(|g| g.source == src).count();
                                if cnt > 0 {
                                    ui.label(
                                        RichText::new(format!("{}: {cnt}", src.label()))
                                            .font(mono_font(11.0))
                                            .color(rgb(src.badge_rgb())),
                                    );
                                }
                            }
                        });

                        ui.add_space(14.0);
                        section_title(ui, "MAINTENANCE & BACKUP", &theme);
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Open Config Folder").clicked() {
                                act.open_config_dir = true;
                            }
                            if ui.button("Backfill Missing Art").clicked() {
                                act.start_backfill = true;
                            }
                            if ui.button("Clear Art Cache").clicked() {
                                act.clear_art_cache = true;
                            }
                            if ui.button("Export Library JSON").clicked()
                                && let Some(p) = rfd::FileDialog::new()
                                    .set_file_name("olauncher_library_backup.json")
                                    .add_filter("JSON", &["json"])
                                    .save_file()
                            {
                                let data = LibraryData {
                                    games: games.to_vec(),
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
                                    act.toast = Some(format!("Imported {} games from backup.", imported.games.len()));
                                    act.imported_library = Some(imported);
                                } else {
                                    act.toast = Some("Invalid library backup JSON.".to_string());
                                }
                            }
                            if ui.button("Export Style Pack (.obundle.json)").on_hover_text("Share your theme, FX, cursor & audio preset with friends (zero API keys or personal data)").clicked()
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
                                    act.theme_changed = true;
                                    act.font_changed = true;
                                    act.toast = Some(format!("Applied Style Pack: {}", bundle.name));
                                } else {
                                    act.toast = Some("Invalid OLauncher Style Pack file.".to_string());
                                }
                            }
                            if ui.button("Reset Theme to Obsidian").clicked() {
                                config.theme = preset_obsidian();
                                act.dirty_config = true;
                                act.theme_changed = true;
                                act.toast = Some("Reset theme to Obsidian Minimal.".to_string());
                            }
                        });

                        ui.add_space(14.0);
                        section_title(ui, "PROFILE PROGRESS RESET", &theme);
                        if *confirm_reset_profile {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Reset XP, level, streaks, and built-in achievements?").color(rgb([255, 168, 168])));
                                if ui.button(RichText::new("Confirm Reset").color(rgb([246, 108, 108]))).clicked() {
                                    act.reset_profile = true;
                                    *confirm_reset_profile = false;
                                }
                                if ui.button("Cancel").clicked() {
                                    *confirm_reset_profile = false;
                                }
                            });
                        } else if ui.button(RichText::new("Reset Profile Progression...").color(rgb([246, 138, 138]))).clicked() {
                            *confirm_reset_profile = true;
                        }
                    });
                }
            }
            ui.add_space(24.0);
        });

    act
}

fn section_title(ui: &mut Ui, text: &str, theme: &ThemeConfig) {
    ui.label(
        RichText::new(text)
            .font(mono_font(10.5))
            .color(rgb(theme.accent)),
    );
}

fn color_row(ui: &mut Ui, label: &str, col: &mut [u8; 3], dirty: &mut bool) {
    ui.horizontal(|ui| {
        if ui.color_edit_button_srgb(col).changed() {
            *dirty = true;
        }
        ui.label(format!("{label}  {}", rgb_to_hex(*col)));
    });
}

fn draw_preset_swatch(
    ui: &mut Ui,
    preset: &ThemeConfig,
    selected: bool,
    unlocked: bool,
    req_label: &str,
    cur: &ThemeConfig,
) -> egui::Response {
    let size = Vec2::new(152.0, 68.0);
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if unlocked {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let cr = CornerRadius::same(10);
    ui.painter().rect(
        rect,
        cr,
        rgb(preset.bg),
        Stroke::new(
            if selected { 2.0 } else { 1.0 },
            if selected {
                rgb(preset.accent)
            } else if unlocked && resp.hovered() {
                rgba(cur.accent, 0.7)
            } else {
                rgba(preset.border, 0.7)
            },
        ),
        egui::StrokeKind::Inside,
    );
    let inner = Rect::from_min_size(
        rect.left_top() + Vec2::new(10.0, 10.0),
        Vec2::new(56.0, 22.0),
    );
    ui.painter()
        .rect_filled(inner, CornerRadius::same(5), rgb(preset.surface_elevated));
    ui.painter().circle_filled(
        Pos2::new(rect.right() - 28.0, rect.top() + 20.0),
        7.0,
        rgb(preset.accent),
    );
    ui.painter().circle_filled(
        Pos2::new(rect.right() - 16.0, rect.top() + 20.0),
        5.0,
        rgb(preset.accent_secondary),
    );
    ui.painter().text(
        Pos2::new(rect.left() + 10.0, rect.bottom() - 15.0),
        Align2::LEFT_CENTER,
        &preset.preset_name,
        semi_font(11.5),
        Color32::from_rgb(preset.text[0], preset.text[1], preset.text[2]),
    );
    if !unlocked {
        ui.painter()
            .rect_filled(rect, cr, Color32::from_rgba_unmultiplied(6, 7, 10, 165));
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            format!("LOCKED · {req_label}"),
            mono_font(9.5),
            rgb([246, 198, 86]),
        );
    }
    resp
}
