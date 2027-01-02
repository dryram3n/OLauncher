use crate::models::{
    CrosshairStyle, GameEntry, OverlayAnchor, OverlayConfig, OverlayCustomConfig, OverlayPreset,
    ThemeConfig,
};
use crate::overlay::{
    FpsSourceState, HudBlock, HudContent, HudPalette, HudTone, OVERLAY_HOTKEY_LABEL,
    OverlayHardware, OverlayMetrics, OverlayStatus, OverlayTips, TechInfo, TechScanState,
    build_tip_pool_with_hotkey, compose_hud,
};
use crate::theme::{mix_rgb, rgb, rgba};
use crate::ui::components::{body_font, mono_font, semi_font};
use eframe::egui::{self, Align2, CornerRadius, Pos2, Rect, RichText, Stroke, Ui, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlaySubTab {
    #[default]
    QuickSetup,
    HudBuilder,
    Telemetry,
    TipsLookups,
}

impl OverlaySubTab {
    pub const ALL: &'static [OverlaySubTab] = &[
        OverlaySubTab::QuickSetup,
        OverlaySubTab::HudBuilder,
        OverlaySubTab::Telemetry,
        OverlaySubTab::TipsLookups,
    ];

    pub fn label(self) -> &'static str {
        match self {
            OverlaySubTab::QuickSetup => "Quick Setup",
            OverlaySubTab::HudBuilder => "HUD Builder & Widgets",
            OverlaySubTab::Telemetry => "Telemetry & PresentMon",
            OverlaySubTab::TipsLookups => "Tips & Lookups",
        }
    }
}

#[derive(Default)]
pub struct OverlayActions {
    pub dirty_config: bool,
    pub toggle_overlay: bool,
    pub refresh_tips: bool,
    pub download_presentmon: bool,
    pub locate_presentmon: bool,
    pub clear_presentmon: bool,
    pub open_url: Option<String>,
    pub select_game: Option<String>,
    pub sound_toggle: bool,
    pub sound_click: bool,
}

pub struct OverlayViewInput<'a> {
    pub games: &'a [GameEntry],
    pub game_indices: &'a [usize],
    pub selected_game_id: Option<&'a str>,
    pub tracked_label: Option<&'a str>,
    pub status: &'a OverlayStatus,
    pub hardware: &'a OverlayHardware,
    pub available: bool,
    pub tips: Option<&'a OverlayTips>,
    pub tips_loading: bool,
    pub presentmon_downloading: bool,
    pub tools_dir: &'a str,
    pub presentmon_version_hint: &'a str,
    pub language_label: &'a str,
}

const GOOD_RGB: [u8; 3] = [106, 240, 178];
const WARN_RGB: [u8; 3] = [246, 198, 86];
const BAD_RGB: [u8; 3] = [246, 108, 108];

fn dash(v: String) -> String {
    if v.trim().is_empty() {
        "--".to_string()
    } else {
        v
    }
}

fn tone_rgb(tone: HudTone, p: &HudPalette) -> [u8; 3] {
    match tone {
        HudTone::Normal => p.text,
        HudTone::Accent => p.accent,
        HudTone::Accent2 => p.accent2,
        HudTone::Good => GOOD_RGB,
        HudTone::Warn => WARN_RGB,
        HudTone::Bad => BAD_RGB,
        HudTone::Muted => p.muted,
    }
}

fn card(ui: &mut Ui, theme: &ThemeConfig, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(rgba(theme.surface, (theme.surface_opacity * 0.72).clamp(0.42, 0.92)))
        .stroke(Stroke::new(
            1.0,
            rgba(theme.border, theme.border_opacity * 0.48),
        ))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn section_header(ui: &mut Ui, theme: &ThemeConfig, text: &str, right: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(text.to_uppercase())
                .font(mono_font(9.5))
                .color(rgb(theme.accent)),
        );
        if let Some(tag) = right {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(tag)
                        .font(mono_font(8.5))
                        .color(rgb(theme.text_muted)),
                );
            });
        }
    });
    ui.add_space(5.0);
}

fn badge(ui: &mut Ui, text: &str, color: [u8; 3]) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), mono_font(8.8), rgb(color));
    let size = Vec2::new(galley.size().x + 14.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(9),
        rgba(color, 0.16),
        Stroke::new(1.0, rgba(color, 0.55)),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        mono_font(8.8),
        rgb(color),
    );
}

fn chip_text(ui: &mut Ui, text: &str, color: [u8; 3], dot: bool) {
    let dot_space = if dot { 10.0 } else { 0.0 };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), mono_font(9.0), rgb(color));
    let size = Vec2::new(galley.size().x + 16.0 + dot_space, 22.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(11),
        rgba(color, 0.12),
        Stroke::new(1.0, rgba(color, 0.38)),
        egui::StrokeKind::Inside,
    );
    let text_x = if dot {
        let dc = Pos2::new(rect.left() + 10.0, rect.center().y);
        ui.painter().circle_filled(dc, 3.0, rgb(color));
        rect.center().x + 5.0
    } else {
        rect.center().x
    };
    ui.painter().text(
        Pos2::new(text_x, rect.center().y),
        Align2::CENTER_CENTER,
        text,
        mono_font(9.0),
        rgb(color),
    );
}

fn switch_row(ui: &mut Ui, theme: &ThemeConfig, label: &str, hint: &str, value: &mut bool) -> bool {
    let mut changed = false;
    let full_w = ui.available_width();
    let sw_w = 34.0;
    let sw_h = 19.0;
    let text_w = (full_w - sw_w - 12.0).max(80.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(text_w, 0.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.set_width(text_w);
                ui.label(
                    RichText::new(label)
                        .font(semi_font(12.0))
                        .color(rgb(theme.text)),
                );
                if !hint.is_empty() {
                    ui.label(
                        RichText::new(hint)
                            .font(body_font(10.0))
                            .color(rgb(theme.text_muted)),
                    );
                }
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(sw_w, sw_h), egui::Sense::click());
            if resp.clicked() {
                *value = !*value;
                changed = true;
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let t = ui.ctx().animate_bool(resp.id, *value);
            let bg = if *value {
                rgb(mix_rgb(theme.surface_elevated, theme.accent, t * 0.85))
            } else {
                rgba(theme.surface_elevated, 0.9)
            };
            let stroke_col = if resp.hovered() {
                rgba(theme.accent, 0.75)
            } else if *value {
                rgba(theme.accent, 0.65)
            } else {
                rgba(theme.border, theme.border_opacity * 0.6)
            };
            ui.painter().rect(
                rect,
                CornerRadius::same(10),
                bg,
                Stroke::new(1.0, stroke_col),
                egui::StrokeKind::Inside,
            );
            let knob_x = egui::lerp(rect.left() + 9.5..=rect.right() - 9.5, t);
            let knob_col = if *value {
                rgb(theme.bg)
            } else {
                rgb(theme.text_muted)
            };
            ui.painter()
                .circle_filled(Pos2::new(knob_x, rect.center().y), 6.2, knob_col);
        });
    });
    changed
}

fn kv_row(
    ui: &mut Ui,
    theme: &ThemeConfig,
    label: &str,
    value: &str,
    value_color: Option<[u8; 3]>,
) {
    let full_w = ui.available_width();
    let label_w = (full_w * 0.36).clamp(84.0, 136.0);
    let val_w = (full_w - label_w - 8.0).max(40.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(label_w, 0.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_max_width(label_w);
                ui.add(
                    egui::Label::new(
                        RichText::new(label)
                            .font(mono_font(9.2))
                            .color(rgb(theme.text_muted)),
                    )
                    .truncate(),
                );
            },
        );
        ui.allocate_ui_with_layout(
            Vec2::new(val_w, 0.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.set_max_width(val_w);
                ui.add(
                    egui::Label::new(
                        RichText::new(value)
                            .font(semi_font(11.2))
                            .color(rgb(value_color.unwrap_or(theme.text))),
                    )
                    .truncate(),
                );
            },
        );
    });
}

fn metric_tile(
    ui: &mut Ui,
    theme: &ThemeConfig,
    width: f32,
    label: &str,
    value: &str,
    color: Option<[u8; 3]>,
) {
    egui::Frame::new()
        .fill(rgba(theme.bg, 0.45))
        .stroke(Stroke::new(
            1.0,
            rgba(theme.border, theme.border_opacity * 0.3),
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(9, 7))
        .show(ui, |ui| {
            ui.set_width((width - 18.0).max(40.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(label.to_uppercase())
                        .font(mono_font(8.2))
                        .color(rgb(theme.text_muted)),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(value)
                            .font(semi_font(12.0))
                            .color(rgb(color.unwrap_or(theme.text))),
                    )
                    .truncate(),
                );
            });
        });
}

fn info_banner(ui: &mut Ui, color: [u8; 3], title: &str, body: &str) {
    egui::Frame::new()
        .fill(rgba(color, 0.11))
        .stroke(Stroke::new(1.0, rgba(color, 0.42)))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .font(semi_font(11.0))
                    .color(rgb(color)),
            );
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    RichText::new(body)
                        .font(body_font(9.8))
                        .color(rgb([224, 232, 240])),
                )
                .wrap(),
            );
        });
}

fn render_anchor_picker(ui: &mut Ui, config: &mut OverlayConfig, theme: &ThemeConfig) -> bool {
    let mut changed = false;
    let screen_w = (ui.available_width()).clamp(150.0, 210.0);
    let screen_h = (screen_w * 9.0 / 16.0).round();
    ui.horizontal(|ui| {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(screen_w, screen_h), egui::Sense::click());
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(7),
            rgba(theme.bg, 0.72),
            Stroke::new(1.0, rgba(theme.border, theme.border_opacity * 0.55)),
            egui::StrokeKind::Inside,
        );
        let mid_col = rgba(theme.text_muted, 0.12);
        p.hline(
            rect.x_range().shrink(8.0),
            rect.center().y,
            Stroke::new(1.0, mid_col),
        );
        p.vline(
            rect.center().x,
            rect.y_range().shrink(8.0),
            Stroke::new(1.0, mid_col),
        );

        let inset_x = 22.0;
        let inset_y = 14.0;
        let corners = [
            (
                OverlayAnchor::TopLeft,
                Pos2::new(rect.left() + inset_x, rect.top() + inset_y),
            ),
            (
                OverlayAnchor::TopRight,
                Pos2::new(rect.right() - inset_x, rect.top() + inset_y),
            ),
            (
                OverlayAnchor::BottomLeft,
                Pos2::new(rect.left() + inset_x, rect.bottom() - inset_y),
            ),
            (
                OverlayAnchor::BottomRight,
                Pos2::new(rect.right() - inset_x, rect.bottom() - inset_y),
            ),
        ];

        let hover_pos = resp.hover_pos();
        let mut hovering_corner = false;
        for (anchor, center) in corners {
            let active = config.anchor == anchor;
            let pill = Rect::from_center_size(center, Vec2::new(28.0, 14.0));
            let hit = pill.expand(8.0);
            let hovered = hover_pos.is_some_and(|hp| hit.contains(hp));
            hovering_corner |= hovered;
            let fill = if active {
                rgba(theme.accent, 0.34)
            } else if hovered {
                rgba(theme.accent, 0.16)
            } else {
                rgba(theme.surface_elevated, 0.55)
            };
            let stroke = if active {
                Stroke::new(1.4, rgb(theme.accent))
            } else if hovered {
                Stroke::new(1.0, rgba(theme.accent, 0.65))
            } else {
                Stroke::new(1.0, rgba(theme.border, theme.border_opacity * 0.5))
            };
            p.rect(
                pill,
                CornerRadius::same(4),
                fill,
                stroke,
                egui::StrokeKind::Inside,
            );
            if active {
                p.rect_filled(
                    Rect::from_center_size(
                        Pos2::new(pill.left() + 6.0, pill.center().y),
                        Vec2::new(4.0, 4.0),
                    ),
                    CornerRadius::same(2),
                    rgb(theme.accent),
                );
            }
            if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
                && hit.contains(pos)
                && config.anchor != anchor
            {
                config.anchor = anchor;
                changed = true;
            }
        }
        if hovering_corner {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        ui.add_space(6.0);
        ui.vertical(|ui| {
            for a in OverlayAnchor::ALL {
                if ui
                    .selectable_label(config.anchor == *a, a.label())
                    .clicked()
                    && config.anchor != *a
                {
                    config.anchor = *a;
                    changed = true;
                }
            }
        });
    });
    changed
}

fn draw_crosshair_preview(ui: &mut Ui, cfg: &crate::models::OverlayCrosshairConfig, size_px: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(size_px, size_px), egui::Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(8),
        rgba([12, 16, 22], 0.92),
        Stroke::new(1.0, rgba([255, 255, 255], 0.14)),
        egui::StrokeKind::Inside,
    );
    // Subtle dark scene crosslines
    p.hline(
        rect.x_range().shrink(8.0),
        rect.center().y,
        Stroke::new(1.0, rgba([160, 180, 200], 0.08)),
    );
    p.vline(
        rect.center().x,
        rect.y_range().shrink(8.0),
        Stroke::new(1.0, rgba([160, 180, 200], 0.08)),
    );
    if !cfg.enabled {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "OFF",
            mono_font(9.5),
            rgb([120, 134, 148]),
        );
        return;
    }
    let c = rect.center();
    let op = cfg.opacity.clamp(0.1, 1.0);
    let col = rgba(cfg.color, op);
    let outline_col = rgba([0, 0, 0], op * 0.9);
    let sz = cfg.size.clamp(2.0, 28.0);
    let gap = cfg.gap.clamp(0.0, 20.0);
    let th = cfg.thickness.clamp(1.0, 6.0);

    let draw_shape = |p: &egui::Painter, stroke_col: egui::Color32, extra: f32| {
        let s = Stroke::new(th + extra, stroke_col);
        match cfg.style {
            CrosshairStyle::Dot => {
                p.circle_filled(c, (th * 0.85).max(1.8) + extra * 0.5, stroke_col);
            }
            CrosshairStyle::CircleDot => {
                p.circle_stroke(c, sz.max(4.0), s);
                p.circle_filled(c, (th * 0.65).max(1.5) + extra * 0.5, stroke_col);
            }
            CrosshairStyle::Cross | CrosshairStyle::TCross => {
                p.line_segment([Pos2::new(c.x - gap - sz, c.y), Pos2::new(c.x - gap, c.y)], s);
                p.line_segment([Pos2::new(c.x + gap, c.y), Pos2::new(c.x + gap + sz, c.y)], s);
                p.line_segment([Pos2::new(c.x, c.y + gap), Pos2::new(c.x, c.y + gap + sz)], s);
                if cfg.style == CrosshairStyle::Cross {
                    p.line_segment([Pos2::new(c.x, c.y - gap - sz), Pos2::new(c.x, c.y - gap)], s);
                }
            }
        }
    };
    if cfg.outline {
        draw_shape(p, outline_col, 2.0);
    }
    draw_shape(p, col, 0.0);
}

fn render_hud_preview(
    ui: &mut Ui,
    config: &OverlayConfig,
    status: &OverlayStatus,
    hw: &OverlayHardware,
    tips: Option<&OverlayTips>,
    theme: &ThemeConfig,
) {
    let using_sample = status.source != FpsSourceState::Live;
    let mut preview_hw = hw.clone();
    if preview_hw.cpu_usage_pct.is_none() {
        preview_hw.cpu_usage_pct = Some(38.0);
    }
    if preview_hw.gpu_usage_pct.is_none() {
        preview_hw.gpu_usage_pct = Some(86.0);
    }
    if preview_hw.vram_used_gb.is_none() {
        preview_hw.vram_used_gb = Some(6.8);
    }
    let preview_status = if using_sample {
        let target_ms = if hw.refresh_hz > 0 {
            1000.0 / hw.refresh_hz as f32
        } else {
            16.6
        };
        let sample_fps = (1000.0 / target_ms * 0.94).round();
        let sample_graph: Vec<f32> = (0..42)
            .map(|i| {
                let wave = ((i as f32 * 0.55).sin() * 0.08 + 1.0) * target_ms * 1.04;
                if i == 19 || i == 33 {
                    wave * 1.55
                } else {
                    wave
                }
            })
            .collect();
        OverlayStatus {
            visible: true,
            hotkey_ok: status.hotkey_ok,
            source: FpsSourceState::Live,
            source_detail: "Preview telemetry".to_string(),
            presentmon_path: status.presentmon_path.clone(),
            target_label: if !status.target_label.trim().is_empty()
                && status.target_label != "Overlay hidden"
            {
                status.target_label.clone()
            } else {
                tips.map(|t| t.title.clone())
                    .unwrap_or_else(|| "Sample Game".to_string())
            },
            tracked_game: true,
            pinned_note: status
                .pinned_note
                .clone()
                .or_else(|| Some("Finish Act II temple puzzle".to_string())),
            metrics: OverlayMetrics {
                fps: sample_fps,
                fps_avg: (sample_fps - 2.0).max(1.0),
                frametime_ms: 1000.0 / sample_fps.max(1.0),
                low_1pct: (sample_fps * 0.80).round(),
                low_01pct: (sample_fps * 0.64).round(),
                worst_ms: target_ms * 1.65,
                best_ms: target_ms * 0.88,
                sample_count: 4280,
                session_secs: 2540.0,
                generated_pct: 50.0,
                frame_gen_kind: "DLSS-G".to_string(),
                frame_gen_active: true,
                frame_gen_x: 2.0,
                dropped_recent: 0,
                present_mode: "Hardware: Independent Flip".to_string(),
                graph: sample_graph,
            },
            tech: TechInfo {
                state: TechScanState::Ok,
                upscalers: vec!["NVIDIA DLSS".to_string()],
                frame_gen: vec!["NVIDIA DLSS Frame Generation".to_string()],
                modules_scanned: 142,
                ..Default::default()
            },
            live_tips: Vec::new(),
            ..Default::default()
        }
    } else {
        status.clone()
    };

    let accent = match config.preset {
        OverlayPreset::Custom if !config.custom.use_theme_accent => config.custom.accent,
        _ => theme.accent,
    };
    let palette = HudPalette {
        accent,
        accent2: theme.accent_secondary,
        bg: theme.bg,
        text: theme.text,
        muted: theme.text_muted,
    };
    let fetched: Vec<String> = tips
        .map(|t| t.items.iter().map(|i| i.text.clone()).collect())
        .unwrap_or_default();
    let pool = build_tip_pool_with_hotkey(&preview_status.live_tips, &fetched, &config.hotkey);
    let content: HudContent =
        compose_hud(config, accent, &palette, &preview_hw, &preview_status, &pool, 0);

    let bg_col = mix_rgb(theme.bg, theme.accent, 0.03);
    egui::Frame::new()
        .fill(rgb(bg_col))
        .stroke(Stroke::new(
            1.0,
            rgba(theme.border, theme.border_opacity * 0.36),
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            let stage_w = ui.available_width();
            ui.set_width(stage_w);
            let op = content.opacity.clamp(0.4, 1.0);
            let card_bg = rgba(mix_rgb(palette.bg, [255, 255, 255], 0.03), op);
            let border_c = rgba(mix_rgb(palette.accent, palette.bg, 0.4), op * 0.85);

            if content.flags.horizontal_strip && !content.strip_items.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    egui::Frame::new()
                        .fill(card_bg)
                        .stroke(Stroke::new(1.0, border_c))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(egui::Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let (dr, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                                ui.painter().circle_filled(dr.center(), 3.2, rgb(GOOD_RGB));
                                for (i, (lbl, val, tone)) in content.strip_items.iter().enumerate() {
                                    if i > 0 {
                                        let (sr, _) = ui.allocate_exact_size(
                                            Vec2::new(1.0, 12.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().vline(
                                            sr.center().x,
                                            sr.y_range(),
                                            Stroke::new(1.0, rgba(palette.muted, 0.3)),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(lbl)
                                            .font(mono_font(8.2))
                                            .color(rgb(palette.muted)),
                                    );
                                    ui.label(
                                        RichText::new(val)
                                            .font(semi_font(10.5))
                                            .color(rgb(tone_rgb(*tone, &palette))),
                                    );
                                }
                            });
                        });
                });
            } else {
                let card_w = (content.flags.width_logical * 0.92).clamp(176.0, stage_w.max(176.0));
                let card_align = match config.anchor {
                    OverlayAnchor::TopRight | OverlayAnchor::BottomRight => egui::Align::RIGHT,
                    _ => egui::Align::LEFT,
                };
                ui.with_layout(egui::Layout::top_down(card_align), |ui| {
                    egui::Frame::new()
                        .fill(card_bg)
                        .stroke(Stroke::new(1.0, border_c))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width((card_w - 24.0).max(140.0));
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.horizontal(|ui| {
                                let dot_col = match content.status_state {
                                    FpsSourceState::Live => GOOD_RGB,
                                    FpsSourceState::Error => BAD_RGB,
                                    FpsSourceState::Idle => palette.muted,
                                    _ => WARN_RGB,
                                };
                                let (dr, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                                ui.painter().circle_filled(dr.center(), 3.2, rgb(dot_col));
                                ui.label(
                                    RichText::new(&content.header)
                                        .font(mono_font(8.2))
                                        .color(rgb(palette.accent)),
                                );
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&content.game)
                                        .font(semi_font(12.5))
                                        .color(rgb(palette.text)),
                                )
                                .truncate(),
                            );
                            if content.flags.fps {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&content.fps_value)
                                            .font(semi_font(28.0))
                                            .color(rgb(tone_rgb(content.fps_tone, &palette))),
                                    );
                                    ui.label(
                                        RichText::new(&content.fps_unit)
                                            .font(mono_font(9.0))
                                            .color(rgb(palette.muted)),
                                    );
                                    if let Some((ref label, tone)) = content.hero_badge {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                badge(ui, label, tone_rgb(tone, &palette));
                                            },
                                        );
                                    }
                                });
                            }
                            for block in &content.blocks {
                                match block {
                                    HudBlock::Rows(rows) => {
                                        for r in rows {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&r.label)
                                                        .font(body_font(9.8))
                                                        .color(rgb(palette.muted)),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&r.value)
                                                                    .font(semi_font(9.8))
                                                                    .color(rgb(tone_rgb(
                                                                        r.tone, &palette,
                                                                    ))),
                                                            )
                                                            .truncate(),
                                                        );
                                                    },
                                                );
                                            });
                                        }
                                    }
                                    HudBlock::Separator => {
                                        let (sr, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 5.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().hline(
                                            sr.x_range(),
                                            sr.center().y,
                                            Stroke::new(1.0, rgba(palette.muted, 0.25)),
                                        );
                                    }
                                    HudBlock::Graph {
                                        samples,
                                        target_ms,
                                        caption,
                                    } => {
                                        ui.label(
                                            RichText::new(caption)
                                                .font(mono_font(7.6))
                                                .color(rgb(palette.muted)),
                                        );
                                        draw_sparkline(ui, samples, *target_ms, &palette, 28.0);
                                    }
                                    HudBlock::Tips(lines) => {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("TIPS")
                                                    .font(mono_font(7.6))
                                                    .color(rgb(palette.accent)),
                                            );
                                            if let Some((i, tot)) = content.tip_progress {
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!("{i}/{tot}"))
                                                                .font(mono_font(7.4))
                                                                .color(rgb(palette.muted)),
                                                        );
                                                    },
                                                );
                                            }
                                        });
                                        for tip in lines {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(tip)
                                                        .font(body_font(9.2))
                                                        .color(rgb(palette.text)),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    }
                                }
                            }
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(&content.footer)
                                    .font(mono_font(7.8))
                                    .color(rgb(palette.muted)),
                            );
                        });
                });
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(if using_sample {
                    "Showing sample metrics while no live stream is active. Changes update live."
                } else {
                    "Mirroring live PresentMon telemetry."
                })
                .font(body_font(9.2))
                .color(rgb(theme.text_muted)),
            );
        });
}

fn draw_sparkline(
    ui: &mut Ui,
    graph: &[f32],
    target_ms: Option<f32>,
    palette: &HudPalette,
    height: f32,
) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        egui::Sense::hover(),
    );
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        rgba(palette.bg, 0.7),
        Stroke::new(1.0, rgba(palette.muted, 0.25)),
        egui::StrokeKind::Inside,
    );
    if !graph.is_empty() {
        let target = target_ms.unwrap_or(16.7);
        let max_ms = graph
            .iter()
            .cloned()
            .fold(0.0f32, f32::max)
            .max(target * 1.35)
            .max(20.0);
        let inner = rect.shrink(2.0);
        let take = graph.len().min(96);
        let slice = &graph[graph.len() - take..];
        let step = inner.width() / take as f32;
        for (i, &ms) in slice.iter().enumerate() {
            let bh = (ms / max_ms).clamp(0.0, 1.0) * (inner.height() - 1.0);
            let col = if ms <= target * 1.15 {
                GOOD_RGB
            } else if ms <= target * 2.0 {
                WARN_RGB
            } else {
                BAD_RGB
            };
            let bx = inner.left() + i as f32 * step;
            ui.painter().rect_filled(
                Rect::from_min_max(
                    Pos2::new(bx, inner.bottom() - bh.max(1.0)),
                    Pos2::new(bx + (step * 0.78).max(1.0), inner.bottom()),
                ),
                CornerRadius::ZERO,
                rgba(col, 0.86),
            );
        }
        if let Some(t) = target_ms {
            let ty = (inner.bottom() - (t / max_ms).clamp(0.0, 1.0) * inner.height())
                .clamp(inner.top(), inner.bottom());
            let mut x = inner.left();
            while x < inner.right() {
                let x2 = (x + 4.0).min(inner.right());
                ui.painter().line_segment(
                    [Pos2::new(x, ty), Pos2::new(x2, ty)],
                    Stroke::new(1.0, rgba(palette.accent, 0.7)),
                );
                x += 8.0;
            }
        }
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Frame time graph appears when frames arrive",
            body_font(9.8),
            rgb(palette.muted),
        );
    }
}

pub fn render_overlay_view(
    ui: &mut Ui,
    config: &mut OverlayConfig,
    tab: &mut OverlaySubTab,
    game_search: &mut String,
    input: &OverlayViewInput<'_>,
    theme: &ThemeConfig,
) -> OverlayActions {
    let mut act = OverlayActions::default();
    let status = input.status;
    let hw = input.hardware;
    let src_color = match status.source {
        FpsSourceState::Live => GOOD_RGB,
        FpsSourceState::Starting | FpsSourceState::NoFrames => WARN_RGB,
        FpsSourceState::Error => BAD_RGB,
        _ => theme.text_muted,
    };

    // Header
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("In-Game Overlay")
                        .font(semi_font(21.0))
                        .color(rgb(theme.text)),
                );
                ui.add_space(4.0);
                badge(ui, "BETA", theme.accent_secondary);
            });
            ui.label(
                RichText::new(
                    "Click-through HUD with PresentMon FPS, non-admin CPU/GPU telemetry, Strip bar, tips & opt-in crosshair",
                )
                .font(body_font(11.0))
                .color(rgb(theme.text_muted)),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let btn = egui::Button::new(
                RichText::new(if status.visible {
                    "Hide overlay now"
                } else {
                    "Show overlay now"
                })
                .font(semi_font(11.5))
                .color(rgb(theme.bg)),
            )
            .fill(rgb(if status.visible {
                theme.accent_secondary
            } else {
                theme.accent
            }))
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(138.0, 30.0));
            if ui.add(btn).clicked() {
                if !status.visible && !config.enabled {
                    config.enabled = true;
                    act.dirty_config = true;
                }
                act.toggle_overlay = true;
            }
            let _ = input.available;
        });
    });
    ui.add_space(8.0);

    // Status chips
    ui.horizontal_wrapped(|ui| {
        chip_text(
            ui,
            if status.visible {
                "OVERLAY: VISIBLE"
            } else if config.enabled {
                "OVERLAY: ARMED"
            } else {
                "OVERLAY: OFF"
            },
            if status.visible {
                GOOD_RGB
            } else if config.enabled {
                theme.accent
            } else {
                theme.text_muted
            },
            status.visible,
        );
        chip_text(
            ui,
            &format!("FPS: {}", status.source.label().to_uppercase()),
            src_color,
            status.source == FpsSourceState::Live,
        );
        let hotkey_chip = if !config.hotkey_enabled {
            format!("HOTKEY: OFF ({})", config.hotkey)
        } else if status.hotkey_ok {
            format!("HOTKEY: {}", config.hotkey)
        } else {
            format!("HOTKEY CONFLICT: {}", config.hotkey)
        };
        chip_text(
            ui,
            &hotkey_chip,
            if !config.hotkey_enabled {
                theme.text_muted
            } else if status.hotkey_ok {
                theme.accent_secondary
            } else {
                WARN_RGB
            },
            false,
        );
        if config.crosshair.enabled {
            chip_text(ui, "CROSSHAIR: ON", GOOD_RGB, true);
        }
        if !status.presentmon_path.is_empty() {
            chip_text(ui, "PRESENTMON: READY", GOOD_RGB, true);
        } else {
            chip_text(ui, "PRESENTMON: MISSING", WARN_RGB, false);
        }
    });
    ui.add_space(10.0);

    // Sub-tab bar
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for t in OverlaySubTab::ALL {
            let active = *tab == *t;
            let btn = egui::Button::new(
                RichText::new(t.label())
                    .font(semi_font(11.4))
                    .color(rgb(if active { theme.bg } else { theme.text })),
            )
            .fill(if active {
                rgb(theme.accent)
            } else {
                rgba(theme.surface_elevated, 0.55)
            })
            .stroke(Stroke::new(
                1.0,
                if active {
                    rgba(theme.accent, 0.9)
                } else {
                    rgba(theme.border, theme.border_opacity * 0.4)
                },
            ))
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(0.0, 28.0));
            if ui.add(btn).clicked() && *tab != *t {
                *tab = *t;
                act.sound_click = true;
            }
        }
    });
    ui.add_space(10.0);

    let wide = ui.available_width() >= 960.0;

    match *tab {
        OverlaySubTab::QuickSetup => {
            info_banner(
                ui,
                WARN_RGB,
                "Display Mode Note (Borderless vs Exclusive Fullscreen)",
                "Desktop layered overlays render cleanly over Borderless Windowed and DirectX 12 flip-model fullscreen games. Legacy Exclusive Fullscreen (FSE) games bypass DWM and hide layered overlays; switch the game to Borderless Windowed if the HUD does not appear.",
            );
            ui.add_space(10.0);

            // Presets
            card(ui, theme, |ui| {
                section_header(
                    ui,
                    theme,
                    "Presets",
                    Some("Switch instantly without losing Custom settings"),
                );
                let per_row = if wide { 6usize } else { 3usize };
                let spacing = 8.0;
                let avail = ui.available_width();
                let col_w =
                    ((avail - spacing * (per_row as f32 - 1.0)) / per_row as f32).max(120.0);
                let inner_w = (col_w - 20.0).max(96.0);
                for chunk in OverlayPreset::ALL.chunks(per_row) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = spacing;
                        for preset in chunk {
                            let selected = config.preset == *preset;
                            let fill = if selected {
                                rgba(theme.accent, 0.16)
                            } else {
                                rgba(theme.surface_elevated, 0.45)
                            };
                            let stroke = if selected {
                                Stroke::new(1.3, rgba(theme.accent, 0.85))
                            } else {
                                Stroke::new(1.0, rgba(theme.border, theme.border_opacity * 0.4))
                            };
                            let resp = egui::Frame::new()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(9))
                                .inner_margin(egui::Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_min_size(Vec2::new(inner_w, 60.0));
                                    ui.set_max_size(Vec2::new(inner_w, 72.0));
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(preset.label()).font(semi_font(12.2)).color(
                                                rgb(if selected {
                                                    theme.accent
                                                } else {
                                                    theme.text
                                                }),
                                            ),
                                        );
                                        ui.add_space(2.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(preset.blurb())
                                                    .font(body_font(9.5))
                                                    .color(rgb(theme.text_muted)),
                                            )
                                            .wrap(),
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if resp.clicked() && config.preset != *preset {
                                config.preset = *preset;
                                act.dirty_config = true;
                                act.sound_click = true;
                            }
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
            });
            ui.add_space(10.0);

            let render_left = |ui: &mut Ui, config: &mut OverlayConfig, act: &mut OverlayActions| {
                card(ui, theme, |ui| {
                    section_header(ui, theme, "Behavior & Position", None);
                    if switch_row(
                        ui,
                        theme,
                        "Enable overlay",
                        "Master switch for the in-game HUD and crosshair",
                        &mut config.enabled,
                    ) {
                        act.dirty_config = true;
                        act.sound_toggle = true;
                    }
                    ui.add_space(5.0);
                    if switch_row(
                        ui,
                        theme,
                        "Auto-show in games",
                        "Show automatically when a launched game is tracked",
                        &mut config.auto_show_in_games,
                    ) {
                        act.dirty_config = true;
                        act.sound_toggle = true;
                    }
                    ui.add_space(5.0);
                    if switch_row(
                        ui,
                        theme,
                        "Hide when game unfocused",
                        "Pause HUD display when alt-tabbing to other apps",
                        &mut config.hide_when_unfocused,
                    ) {
                        act.dirty_config = true;
                        act.sound_toggle = true;
                    }
                    ui.add_space(5.0);
                    if switch_row(
                        ui,
                        theme,
                        &format!("Hotkey ({})", config.hotkey),
                        "Toggle overlay from inside any game",
                        &mut config.hotkey_enabled,
                    ) {
                        act.dirty_config = true;
                        act.sound_toggle = true;
                    }
                    if config.hotkey_enabled
                        && crate::hotkey::hotkey_capture_button(
                            ui,
                            "overlay",
                            &mut config.hotkey,
                            OVERLAY_HOTKEY_LABEL,
                        )
                    {
                        act.dirty_config = true;
                        act.sound_toggle = true;
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                    if render_anchor_picker(ui, config, theme) {
                        act.dirty_config = true;
                        act.sound_click = true;
                    }
                    ui.add_space(8.0);
                    let offset_range = if config.anchor == OverlayAnchor::Custom {
                        0..=3840
                    } else {
                        -200..=600
                    };
                    egui::Grid::new("overlay_quick_layout_grid")
                        .num_columns(2)
                        .spacing(Vec2::new(14.0, 7.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new("Offset").font(semi_font(11.2)).color(rgb(theme.text)));
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut config.offset_x)
                                            .range(offset_range.clone())
                                            .speed(1)
                                            .prefix("X: ")
                                            .suffix(" px"),
                                    )
                                    .changed()
                                {
                                    act.dirty_config = true;
                                }
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut config.offset_y)
                                            .range(offset_range)
                                            .speed(1)
                                            .prefix("Y: ")
                                            .suffix(" px"),
                                    )
                                    .changed()
                                {
                                    act.dirty_config = true;
                                }
                            });
                            ui.end_row();
                            ui.label(RichText::new("Opacity").font(semi_font(11.2)).color(rgb(theme.text)));
                            if ui
                                .add(egui::Slider::new(&mut config.opacity, 0.4..=1.0).fixed_decimals(2))
                                .changed()
                            {
                                act.dirty_config = true;
                            }
                            ui.end_row();
                            ui.label(RichText::new("Overlay scale").font(semi_font(11.2)).color(rgb(theme.text)));
                            if ui
                                .add(
                                    egui::Slider::new(&mut config.scale, 0.7..=1.8)
                                        .fixed_decimals(2)
                                        .suffix("x"),
                                )
                                .changed()
                            {
                                act.dirty_config = true;
                            }
                            ui.end_row();
                        });
                    ui.add_space(6.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(RichText::new("Reset layout").font(body_font(10.0)))
                            .clicked()
                        {
                            config.anchor = OverlayAnchor::TopLeft;
                            config.offset_x = 24;
                            config.offset_y = 24;
                            config.opacity = 0.9;
                            config.scale = 1.0;
                            act.dirty_config = true;
                            act.sound_click = true;
                        }
                    });
                });
            };

            if wide {
                ui.columns(2, |cols| {
                    render_left(&mut cols[0], config, &mut act);
                    card(&mut cols[1], theme, |ui| {
                        section_header(
                            ui,
                            theme,
                            "Live HUD Preview",
                            Some(if status.source == FpsSourceState::Live {
                                "LIVE"
                            } else {
                                "PREVIEW"
                            }),
                        );
                        render_hud_preview(ui, config, status, hw, input.tips, theme);
                    });
                });
            } else {
                render_left(ui, config, &mut act);
                ui.add_space(10.0);
                card(ui, theme, |ui| {
                    section_header(ui, theme, "Live HUD Preview", None);
                    render_hud_preview(ui, config, status, hw, input.tips, theme);
                });
            }
        }

        OverlaySubTab::HudBuilder => {
            card(ui, theme, |ui| {
                section_header(ui, theme, "Custom HUD Builder", None);
                if config.preset != OverlayPreset::Custom {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Switch to Custom to toggle individual widgets, horizontal strip layout, clock, pinned note, and colors.")
                                .font(body_font(10.4))
                                .color(rgb(theme.text_muted)),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Switch to Custom")
                                        .font(semi_font(11.0))
                                        .color(rgb(theme.bg)),
                                )
                                .fill(rgb(theme.accent)),
                            )
                            .clicked()
                        {
                            config.preset = OverlayPreset::Custom;
                            act.dirty_config = true;
                            act.sound_click = true;
                        }
                    });
                } else {
                    let c = &mut config.custom;
                    let mut changed = false;
                    egui::Grid::new("overlay_builder_grid")
                        .num_columns(3)
                        .spacing(Vec2::new(20.0, 6.0))
                        .show(ui, |ui| {
                            changed |= ui.checkbox(&mut c.show_fps, "FPS counter").changed();
                            changed |= ui.checkbox(&mut c.show_frametime, "Frame time").changed();
                            changed |= ui.checkbox(&mut c.show_lows, "1% / 0.1% lows").changed();
                            ui.end_row();
                            changed |= ui.checkbox(&mut c.show_graph, "Frame graph").changed();
                            changed |= ui.checkbox(&mut c.show_session, "Session stats").changed();
                            changed |= ui.checkbox(&mut c.show_worst_best, "Worst / best ms").changed();
                            ui.end_row();
                            changed |= ui.checkbox(&mut c.show_cpu_gpu, "CPU & GPU load %").changed();
                            changed |= ui.checkbox(&mut c.show_vram_ram, "VRAM / RAM usage").changed();
                            changed |= ui.checkbox(&mut c.show_clock, "Local clock (HH:MM)").changed();
                            ui.end_row();
                            changed |= ui.checkbox(&mut c.show_session_timer, "Session timer").changed();
                            changed |= ui.checkbox(&mut c.show_pinned_note, "Pinned game note").changed();
                            changed |= ui.checkbox(&mut c.horizontal_strip, "Horizontal Strip bar").changed();
                            ui.end_row();
                            changed |= ui.checkbox(&mut c.show_frame_gen, "Frame gen info").changed();
                            changed |= ui.checkbox(&mut c.show_upscaler, "Upscaler info").changed();
                            changed |= ui.checkbox(&mut c.show_present_mode, "Present mode / drops").changed();
                            ui.end_row();
                            changed |= ui.checkbox(&mut c.show_hardware, "Hardware specs").changed();
                            changed |= ui.checkbox(&mut c.show_hardware_full, "Full hardware details").changed();
                            changed |= ui.checkbox(&mut c.show_tips, "Tips in overlay").changed();
                            ui.end_row();
                        });
                    ui.add_space(8.0);
                    egui::Grid::new("overlay_builder_sliders")
                        .num_columns(2)
                        .spacing(Vec2::new(14.0, 6.0))
                        .show(ui, |ui| {
                            ui.label("Width");
                            changed |= ui
                                .add(egui::Slider::new(&mut c.width, 250.0..=640.0).suffix(" px"))
                                .changed();
                            ui.end_row();
                            ui.label("Text scale");
                            changed |= ui
                                .add(egui::Slider::new(&mut c.font_scale, 0.8..=1.4).fixed_decimals(2).suffix("x"))
                                .changed();
                            ui.end_row();
                            ui.label("Tips count");
                            changed |= ui
                                .add(egui::Slider::new(&mut c.tips_count, 1..=3))
                                .changed();
                            ui.end_row();
                            ui.label("Accent color");
                            ui.horizontal(|ui| {
                                changed |= ui.checkbox(&mut c.use_theme_accent, "Use theme accent").changed();
                                if !c.use_theme_accent {
                                    changed |= ui.color_edit_button_srgb(&mut c.accent).changed();
                                }
                            });
                            ui.end_row();
                        });
                    if changed {
                        act.dirty_config = true;
                    }
                    ui.add_space(4.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Reset custom").clicked() {
                            config.custom = OverlayCustomConfig::default();
                            act.dirty_config = true;
                            act.sound_click = true;
                        }
                    });
                }
            });
            ui.add_space(10.0);

            // Opt-in Custom Crosshair card
            card(ui, theme, |ui| {
                section_header(
                    ui,
                    theme,
                    "Custom Crosshair (Opt-in)",
                    Some("Strictly OFF by default"),
                );
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 126.0).max(160.0));
                        changed |= switch_row(
                            ui,
                            theme,
                            "Enable click-through center crosshair",
                            "Renders a lightweight screen-center reticle when the overlay is visible. Disabled by default.",
                            &mut config.crosshair.enabled,
                        );
                        ui.add_space(6.0);
                        ui.add_enabled_ui(config.crosshair.enabled, |ui| {
                            egui::Grid::new("overlay_crosshair_grid")
                                .num_columns(2)
                                .spacing(Vec2::new(14.0, 6.0))
                                .show(ui, |ui| {
                                    ui.label("Style");
                                    ui.horizontal_wrapped(|ui| {
                                        for st in CrosshairStyle::ALL {
                                            if ui
                                                .selectable_label(config.crosshair.style == *st, st.label())
                                                .clicked()
                                            {
                                                config.crosshair.style = *st;
                                                changed = true;
                                            }
                                        }
                                    });
                                    ui.end_row();
                                    ui.label("Size");
                                    changed |= ui
                                        .add(egui::Slider::new(&mut config.crosshair.size, 2.0..=26.0).suffix(" px"))
                                        .changed();
                                    ui.end_row();
                                    ui.label("Thickness");
                                    changed |= ui
                                        .add(egui::Slider::new(&mut config.crosshair.thickness, 1.0..=5.0).suffix(" px"))
                                        .changed();
                                    ui.end_row();
                                    ui.label("Gap");
                                    changed |= ui
                                        .add(egui::Slider::new(&mut config.crosshair.gap, 0.0..=18.0).suffix(" px"))
                                        .changed();
                                    ui.end_row();
                                    ui.label("Opacity");
                                    changed |= ui
                                        .add(egui::Slider::new(&mut config.crosshair.opacity, 0.2..=1.0).fixed_decimals(2))
                                        .changed();
                                    ui.end_row();
                                    ui.label("Color / Outline");
                                    ui.horizontal(|ui| {
                                        changed |= ui.color_edit_button_srgb(&mut config.crosshair.color).changed();
                                        changed |= ui.checkbox(&mut config.crosshair.outline, "Dark outline").changed();
                                    });
                                    ui.end_row();
                                });
                        });
                    });
                    ui.add_space(10.0);
                    draw_crosshair_preview(ui, &config.crosshair, 110.0);
                });
                if changed {
                    act.dirty_config = true;
                }
            });
            ui.add_space(10.0);
            card(ui, theme, |ui| {
                section_header(ui, theme, "Live Preview", None);
                render_hud_preview(ui, config, status, hw, input.tips, theme);
            });
        }

        OverlaySubTab::Telemetry => {
            if status.etw_access_denied {
                info_banner(
                    ui,
                    WARN_RGB,
                    "PresentMon ETW Permission Required",
                    "Windows denied access to the ETW trace session. You do NOT need to run OLauncher as Administrator every time: add your Windows account to the local 'Performance Log Users' group (run `net localgroup \"Performance Log Users\" %USERNAME% /add` in an elevated terminal and sign out/in), then click 'Show overlay now' to retry.",
                );
                ui.add_space(10.0);
            }

            let render_pm = |ui: &mut Ui, config: &mut OverlayConfig, act: &mut OverlayActions| {
                card(ui, theme, |ui| {
                    section_header(ui, theme, "FPS Helper (PresentMon)", None);
                    ui.label(
                        RichText::new("Free, open-source frame capture from Intel (MIT). Downloaded from the official GitHub release and verified with SHA-256.")
                            .font(body_font(10.0))
                            .color(rgb(theme.text_muted)),
                    );
                    ui.add_space(6.0);
                    kv_row(
                        ui,
                        theme,
                        "Status",
                        &if status.presentmon_path.is_empty() {
                            "Not installed".to_string()
                        } else if input.presentmon_version_hint.is_empty() {
                            "Ready".to_string()
                        } else {
                            format!("Ready ({})", input.presentmon_version_hint)
                        },
                        Some(if status.presentmon_path.is_empty() {
                            WARN_RGB
                        } else {
                            GOOD_RGB
                        }),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(if status.presentmon_path.is_empty() {
                                format!("Tools folder: {}", input.tools_dir)
                            } else {
                                status.presentmon_path.clone()
                            })
                            .font(mono_font(8.8))
                            .color(rgb(theme.text_muted)),
                        )
                        .truncate(),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let dl = egui::Button::new(
                            RichText::new(if input.presentmon_downloading {
                                "Downloading..."
                            } else if status.presentmon_path.is_empty() {
                                "Download PresentMon (free)"
                            } else {
                                "Re-download / Update"
                            })
                            .font(semi_font(11.0))
                            .color(rgb(theme.bg)),
                        )
                        .fill(rgb(theme.accent));
                        if ui.add_enabled(!input.presentmon_downloading, dl).clicked() {
                            act.download_presentmon = true;
                        }
                        if ui.button("Locate exe...").clicked() {
                            act.locate_presentmon = true;
                        }
                        if !config.presentmon_path.trim().is_empty()
                            && ui.button("Clear custom path").clicked()
                        {
                            act.clear_presentmon = true;
                        }
                    });
                    ui.add_space(6.0);
                    if ui
                        .add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(&mut config.presentmon_path)
                                .hint_text(r"Optional custom path: C:\Tools\PresentMon.exe")
                                .font(mono_font(9.8)),
                        )
                        .changed()
                    {
                        act.dirty_config = true;
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);
                    if switch_row(
                        ui,
                        theme,
                        "Scan game DLLs once for upscaler/FG",
                        "Checks loaded DLLs a single time per launched game PID. Turn off for maximum anti-cheat caution.",
                        &mut config.scan_game_modules,
                    ) {
                        act.dirty_config = true;
                        act.sound_toggle = true;
                    }
                    if status.source == FpsSourceState::Error && !status.source_detail.is_empty() {
                        ui.add_space(6.0);
                        info_banner(ui, BAD_RGB, "Helper Error", &status.source_detail);
                    }
                });
            };

            let render_metrics = |ui: &mut Ui| {
                card(ui, theme, |ui| {
                    section_header(ui, theme, "Live Telemetry & System", None);
                    let m = &status.metrics;
                    let live = status.source == FpsSourceState::Live;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(if live && m.fps > 0.0 {
                                format!("{:.0}", m.fps.round())
                            } else {
                                "--".to_string()
                            })
                            .font(semi_font(32.0))
                            .color(rgb(if live { theme.accent } else { theme.text_muted })),
                        );
                        ui.vertical(|ui| {
                            ui.label(RichText::new("FPS").font(mono_font(9.0)).color(rgb(theme.text_muted)));
                            ui.label(
                                RichText::new(status.source.label())
                                    .font(body_font(9.6))
                                    .color(rgb(theme.text_muted)),
                            );
                        });
                    });
                    let target_ms = (hw.refresh_hz > 0).then(|| 1000.0 / hw.refresh_hz as f32);
                    let palette = HudPalette {
                        accent: theme.accent,
                        accent2: theme.accent_secondary,
                        bg: theme.bg,
                        text: theme.text,
                        muted: theme.text_muted,
                    };
                    draw_sparkline(ui, &m.graph, target_ms, &palette, 48.0);
                    ui.add_space(8.0);
                    let tile_w = ((ui.available_width() - 6.0) * 0.5).max(100.0);
                    let tiles = [
                        ("CPU Load", hw.cpu_usage_pct.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "--".to_string()), None),
                        ("GPU Load", hw.gpu_usage_pct.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "--".to_string()), Some(theme.accent)),
                        ("VRAM Used", hw.vram_used_gb.map(|v| format!("{v:.1} GB")).unwrap_or_else(|| dash(hw.vram.clone())), None),
                        ("RAM", hw.ram_line(), None),
                        ("1% Low", if m.low_1pct > 0.0 { format!("{:.0} FPS", m.low_1pct.round()) } else { "--".to_string() }, None),
                        ("Frame Gen", if m.frame_gen_active { format!("{:.1}x", m.frame_gen_x.max(1.0)) } else { "Off".to_string() }, None),
                    ];
                    for pair in tiles.chunks(2) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for (lbl, val, col) in pair {
                                metric_tile(ui, theme, tile_w, lbl, val, *col);
                            }
                        });
                        ui.add_space(5.0);
                    }
                    ui.add_space(4.0);
                    kv_row(ui, theme, "GPU", &dash(hw.gpu.clone()), None);
                    kv_row(ui, theme, "CPU", &dash(hw.cpu.clone()), None);
                    kv_row(ui, theme, "Display", &hw.display_line(), None);
                    kv_row(ui, theme, "Module scan", status.tech.state.label(), None);
                });
            };

            if wide {
                ui.columns(2, |cols| {
                    render_pm(&mut cols[0], config, &mut act);
                    render_metrics(&mut cols[1]);
                });
            } else {
                render_pm(ui, config, &mut act);
                ui.add_space(10.0);
                render_metrics(ui);
            }
        }

        OverlaySubTab::TipsLookups => {
            card(ui, theme, |ui| {
                section_header(
                    ui,
                    theme,
                    "Game Tips & Quick Lookups",
                    Some(input.language_label),
                );
                if switch_row(
                    ui,
                    theme,
                    "Show tips in overlay",
                    "Rotate live tuning tips and game tips inside the HUD",
                    &mut config.show_tips,
                ) {
                    act.dirty_config = true;
                    act.sound_toggle = true;
                }
                ui.add_space(4.0);
                if switch_row(
                    ui,
                    theme,
                    "Online tips & lookups",
                    "PCGamingWiki fixes and Steam News for the selected game",
                    &mut config.online_tips,
                ) {
                    act.dirty_config = true;
                    act.sound_toggle = true;
                }
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.add_sized(
                        [220.0, 24.0],
                        egui::TextEdit::singleline(game_search)
                            .hint_text("Search game..."),
                    );
                    let current_title = input
                        .selected_game_id
                        .and_then(|sid| input.games.iter().find(|g| g.id == sid))
                        .map(|g| g.title.as_str())
                        .unwrap_or("Select game");
                    let q = game_search.trim().to_ascii_lowercase();
                    egui::ComboBox::from_id_salt("overlay_tips_game_picker")
                        .selected_text(current_title)
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for &idx in input.game_indices {
                                let Some(g) = input.games.get(idx) else {
                                    continue;
                                };
                                if !q.is_empty() && !g.title.to_ascii_lowercase().contains(&q) {
                                    continue;
                                }
                                let sel = input.selected_game_id == Some(g.id.as_str());
                                if ui.selectable_label(sel, &g.title).clicked() && !sel {
                                    act.select_game = Some(g.id.clone());
                                    act.sound_click = true;
                                }
                            }
                        });
                    if ui
                        .add_enabled(!input.tips_loading, egui::Button::new("Refresh tips"))
                        .clicked()
                    {
                        act.refresh_tips = true;
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Tip rotation:");
                    if ui
                        .add(egui::Slider::new(&mut config.tips_rotate_secs, 3..=60).suffix(" s"))
                        .changed()
                    {
                        act.dirty_config = true;
                    }
                    if let Some(lbl) = input.tracked_label {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("Tracked: {lbl}"))
                                    .font(mono_font(9.0))
                                    .color(rgb(GOOD_RGB)),
                            );
                        });
                    }
                });
                ui.add_space(10.0);

                if input.tips_loading {
                    ui.label(
                        RichText::new("Fetching PCGamingWiki & Steam News tips...")
                            .font(body_font(10.5))
                            .color(rgb(theme.text_muted)),
                    );
                } else if let Some(tips) = input.tips {
                    ui.label(
                        RichText::new(&tips.note)
                            .font(body_font(9.8))
                            .color(rgb(theme.text_muted)),
                    );
                    ui.add_space(6.0);
                    if !tips.items.is_empty() {
                        for item in &tips.items {
                            egui::Frame::new()
                                .fill(rgba(theme.bg, 0.45))
                                .stroke(Stroke::new(
                                    1.0,
                                    rgba(theme.border, theme.border_opacity * 0.28),
                                ))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        RichText::new(&item.source)
                                            .font(mono_font(8.2))
                                            .color(rgb(theme.accent)),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&item.text)
                                                .font(body_font(10.2))
                                                .color(rgb(theme.text)),
                                        )
                                        .wrap(),
                                    );
                                });
                            ui.add_space(4.0);
                        }
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("QUICK LOOKUPS")
                            .font(mono_font(8.8))
                            .color(rgb(theme.accent)),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for link in &tips.links {
                            if ui
                                .button(RichText::new(&link.label).font(semi_font(10.4)))
                                .on_hover_text(&link.hint)
                                .clicked()
                            {
                                act.open_url = Some(link.url.clone());
                            }
                        }
                    });
                } else {
                    ui.label(
                        RichText::new("Select a game above to fetch free tips and quick lookup links.")
                            .font(body_font(10.5))
                            .color(rgb(theme.text_muted)),
                    );
                }
            });
        }
    }

    act
}
