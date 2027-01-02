//! Visual & Audio Customization Studio (Themes, Typography/Layout, Effects, Cursor, Audio).
//! App updates, startup, hotkeys, scanner, API keys, and diagnostics live in `app_settings_view.rs`.

use crate::audio::UiSound;
use crate::models::{
    AppConfig, CursorShape, ParticleStyle, QualityMode, ShaderStyle, SoundProfile, ThemeConfig,
};
use crate::progression::{
    cursor_requirement, font_requirement, particle_requirement, shader_requirement,
    theme_requirement,
};
use crate::storage::{StoragePaths, read_json, write_json_atomic};
use crate::theme::{
    FONT_CATALOG, all_builtin_presets, all_unlockable_presets, apply_preset_bundle,
    preset_obsidian, rgb, rgb_to_hex, rgba,
};
use crate::ui::components::{IconKind, body_font, mono_font, paint_icon, pill_button, semi_font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Theme,
    Layout,
    Effects,
    Cursor,
    Audio,
}

impl SettingsTab {
    pub const ALL: &'static [SettingsTab] = &[
        SettingsTab::Theme,
        SettingsTab::Layout,
        SettingsTab::Effects,
        SettingsTab::Cursor,
        SettingsTab::Audio,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::Theme => "Theme & Colors",
            SettingsTab::Layout => "Typography & Layout",
            SettingsTab::Effects => "Effects & Motion",
            SettingsTab::Cursor => "Cursor Studio",
            SettingsTab::Audio => "Audio Lab",
        }
    }

    pub fn icon(self) -> IconKind {
        match self {
            SettingsTab::Theme => IconKind::Palette,
            SettingsTab::Layout => IconKind::Layers,
            SettingsTab::Effects => IconKind::Sparkles,
            SettingsTab::Cursor => IconKind::Cursor,
            SettingsTab::Audio => IconKind::Volume(true),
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
    pub theme_changed: bool,
    pub font_changed: bool,
    pub refresh_themes: bool,
    pub test_sound: Option<UiSound>,
    pub sound_toggle: bool,
    pub toast: Option<String>,
    pub back_to_library: bool,
    pub open_app_settings: bool,
    pub track_theme: Option<String>,
    pub track_font: Option<String>,
    pub track_cursor: Option<String>,
    pub track_shader: Option<String>,
    pub track_particle: Option<String>,
    pub track_audio: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_view(
    ui: &mut Ui,
    tab: &mut SettingsTab,
    config: &mut AppConfig,
    user_level: u32,
    best_streak: u32,
    unlocked_ach_count: usize,
    saved_themes: &[(String, ThemeConfig)],
    storage: &StoragePaths,
    custom_theme_name: &mut String,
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
            if pill_button(ui, "Settings & Updates", false, &theme, Some(theme.accent)).clicked() {
                act.open_app_settings = true;
            }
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
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(152.0, 32.0), Sense::click());
            let bg = if active {
                rgba(theme.accent, 0.2)
            } else if resp.hovered() {
                rgba(theme.surface_elevated, 0.9)
            } else {
                rgba(theme.surface, (theme.surface_opacity * 0.65).clamp(0.35, 0.85))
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
        .id_salt("customize_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let card_frame = egui::Frame::new()
                .fill(rgba(theme.surface, (theme.surface_opacity * 0.85).clamp(0.45, 0.95)))
                .stroke(Stroke::new(1.0, rgba(theme.border, theme.border_opacity)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(22));
            let panel_w = ui.available_width().max(420.0);

            match *tab {
                SettingsTab::Theme => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
                        section_title(ui, "CORE THEME PRESETS (ALWAYS UNLOCKED)", &theme);
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                            for (preset, sh, pt, snd) in all_builtin_presets() {
                                let is_cur = config.theme.preset_name == preset.preset_name;
                                if draw_preset_swatch(ui, preset, is_cur, true, "", &theme).clicked()
                                {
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
                                let resp = draw_preset_swatch(
                                    ui,
                                    preset,
                                    is_cur,
                                    unlocked,
                                    &req.label(),
                                    &theme,
                                );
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
                        if palette_changed {
                            act.dirty_config = true;
                            act.theme_changed = true;
                        }

                        ui.add_space(14.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(custom_theme_name)
                                    .hint_text("My Custom Theme")
                                    .desired_width(200.0),
                            );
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
                            if ui.button("Reset to Obsidian").clicked() {
                                config.theme = preset_obsidian();
                                act.dirty_config = true;
                                act.theme_changed = true;
                            }
                        });
                    });
                }

                SettingsTab::Layout => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 46.0);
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
                                if ui
                                    .add_enabled(ok, egui::Button::selectable(active, label))
                                    .clicked()
                                {
                                    config.font_id = f.id.to_string();
                                    act.dirty_config = true;
                                    act.font_changed = true;
                                    act.sound_toggle = true;
                                    act.track_font = Some(f.id.to_string());
                                }
                            }
                        });

                        ui.add_space(16.0);
                        section_title(ui, "UI SCALE (APPLIED ON RELEASE)", &theme);
                        let draft_id = egui::Id::unique("ui_scale_draft_val");
                        let mut draft_scale = ui
                            .ctx()
                            .data(|d| d.get_temp::<f32>(draft_id))
                            .unwrap_or(config.theme.ui_scale);
                        let sresp = ui.add(
                            egui::Slider::new(&mut draft_scale, 0.85..=1.30)
                                .fixed_decimals(2)
                                .suffix("x")
                                .text("UI Scale"),
                        );
                        if sresp.dragged() || sresp.has_focus() {
                            ui.ctx().data_mut(|d| d.insert_temp(draft_id, draft_scale));
                        }
                        if sresp.drag_stopped() || (sresp.lost_focus() && (draft_scale - config.theme.ui_scale).abs() > 0.004) {
                            config.theme.ui_scale = draft_scale;
                            ui.ctx().data_mut(|d| d.remove::<f32>(draft_id));
                            act.dirty_config = true;
                            act.theme_changed = true;
                        }
                        if (draft_scale - config.theme.ui_scale).abs() > 0.004 {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Pending scale: {draft_scale:.2}x (release slider or click Apply)"))
                                        .font(mono_font(10.0))
                                        .color(rgb(theme.accent)),
                                );
                                if ui.small_button("Apply").clicked() {
                                    config.theme.ui_scale = draft_scale;
                                    ui.ctx().data_mut(|d| d.remove::<f32>(draft_id));
                                    act.dirty_config = true;
                                    act.theme_changed = true;
                                }
                            });
                        }

                        ui.add_space(14.0);
                        section_title(ui, "CARDS & CHROME", &theme);
                        let mut lc = false;
                        lc |= ui.add(egui::Slider::new(&mut config.theme.card_radius, 2.0..=22.0).text("Card Corner Radius")).changed();
                        lc |= ui.add(egui::Slider::new(&mut config.theme.card_spacing, 8.0..=26.0).text("Card Spacing")).changed();
                        lc |= ui.add(egui::Slider::new(&mut config.theme.surface_opacity, 0.35..=1.0).text("Panel Opacity")).changed();
                        lc |= ui.add(egui::Slider::new(&mut config.theme.border_opacity, 0.05..=1.0).text("Border Opacity")).changed();
                        lc |= ui.add(egui::Slider::new(&mut config.theme.glow_intensity, 0.0..=1.5).text("Hover Glow Intensity")).changed();
                        if lc {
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
                        if ui.checkbox(&mut config.adaptive_palette, "Dynamic Per-Game Adaptive Palette (match glow to cover art)").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
                        }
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
                        if ui.checkbox(&mut config.low_motion_idle, "Reduce idle repaint rate (extra low footprint)").changed() {
                            act.dirty_config = true;
                            act.sound_toggle = true;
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
                        let is_custom = config.cursor.shape != CursorShape::System;
                        ui.add_space(12.0);
                        ui.add_enabled_ui(is_custom, |ui| {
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
                        });

                        ui.add_space(14.0);
                        section_title(ui, "LIVE TEST PAD", &theme);
                        let (pad, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width().min(560.0), 120.0),
                            Sense::click_and_drag(),
                        );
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
                            if is_custom {
                                "Glide and click here to test trail, smoothing, glow, and ripple"
                            } else {
                                "Pick a custom cursor shape above to unlock sliders & test effects"
                            },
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
                        let audio_on = config.audio.enabled;
                        ui.add_enabled_ui(audio_on, |ui| {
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
                            section_title(ui, "SOUNDBOARD PREVIEW", &theme);
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                for &snd in UiSound::ALL {
                                    if ui.button(snd.label()).clicked() {
                                        act.test_sound = Some(snd);
                                    }
                                }
                            });
                        });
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
    if unlocked && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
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
