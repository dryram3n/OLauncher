use crate::models::{
    GameEntry, OverlayAnchor, OverlayConfig, OverlayCustomConfig, OverlayPreset, ThemeConfig,
};
use crate::overlay::{
    FpsSourceState, HudBlock, HudContent, HudPalette, HudTone, OVERLAY_HOTKEY_LABEL,
    OverlayHardware, OverlayMetrics, OverlayStatus, OverlayTips, TechInfo, TechScanState,
    build_tip_pool, compose_hud,
};
use crate::theme::{mix_rgb, rgb, rgba};
use crate::ui::components::{body_font, mono_font, semi_font};
use eframe::egui::{self, Align2, CornerRadius, Pos2, Rect, RichText, Stroke, Ui, Vec2};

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
        .fill(rgba(theme.surface, 0.64))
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

/// Clean obsidian pill switch matching OLauncher's visual polish.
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
        // Subtle inner crosshairs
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

fn render_hud_preview(
    ui: &mut Ui,
    config: &OverlayConfig,
    status: &OverlayStatus,
    hw: &OverlayHardware,
    tips: Option<&OverlayTips>,
    theme: &ThemeConfig,
) {
    let using_sample = status.source != FpsSourceState::Live;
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
            metrics: OverlayMetrics {
                fps: sample_fps,
                fps_avg: (sample_fps - 2.0).max(1.0),
                frametime_ms: 1000.0 / sample_fps.max(1.0),
                low_1pct: (sample_fps * 0.80).round(),
                low_01pct: (sample_fps * 0.64).round(),
                worst_ms: target_ms * 1.65,
                best_ms: target_ms * 0.88,
                sample_count: 4280,
                session_secs: 42.0,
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
    let pool = build_tip_pool(&preview_status.live_tips, &fetched);
    let content: HudContent = compose_hud(config, accent, &palette, hw, &preview_status, &pool, 0);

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
            let card_w = (content.flags.width_logical * 0.92).clamp(176.0, stage_w.max(176.0));
            let card_align = match config.anchor {
                OverlayAnchor::TopRight | OverlayAnchor::BottomRight => egui::Align::RIGHT,
                _ => egui::Align::LEFT,
            };
            ui.with_layout(egui::Layout::top_down(card_align), |ui| {
                let op = content.opacity.clamp(0.4, 1.0);
                let card_bg = rgba(mix_rgb(palette.bg, [255, 255, 255], 0.03), op);
                let border_c = rgba(mix_rgb(palette.accent, palette.bg, 0.4), op * 0.85);
                egui::Frame::new()
                    .fill(card_bg)
                    .stroke(Stroke::new(1.0, border_c))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(card_w - 24.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        // Header row with glowing status dot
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
            ui.add_space(4.0);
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

    // ---------------- Header ----------------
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
                RichText::new("Click-through HUD with live FPS, frame gen, upscalers, hardware specs, tips & lookups")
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
                act.toggle_overlay = true;
                if !status.visible && !config.enabled {
                    config.enabled = true;
                    act.dirty_config = true;
                }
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
            &format!("FPS SOURCE: {}", status.source.label().to_uppercase()),
            src_color,
            status.source == FpsSourceState::Live,
        );
        let hotkey_chip = if !config.hotkey_enabled {
            format!("HOTKEY: OFF ({OVERLAY_HOTKEY_LABEL})")
        } else if status.hotkey_ok {
            format!("HOTKEY: {OVERLAY_HOTKEY_LABEL}")
        } else {
            "HOTKEY: NOT REGISTERED".to_string()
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
        if !status.presentmon_path.is_empty() {
            chip_text(ui, "PRESENTMON: READY", GOOD_RGB, true);
        } else {
            chip_text(ui, "PRESENTMON: NOT INSTALLED", WARN_RGB, false);
        }
    });
    ui.add_space(12.0);

    let wide = ui.available_width() >= 960.0;

    // ---------------- Presets ----------------
    card(ui, theme, |ui| {
        section_header(
            ui,
            theme,
            "Presets",
            Some("Switch instantly without losing Custom settings"),
        );
        let per_row = if wide { 5usize } else { 3usize };
        let spacing = 8.0;
        let avail = ui.available_width();
        let col_w = ((avail - spacing * (per_row as f32 - 1.0)) / per_row as f32).max(140.0);
        let card_inner_w = (col_w - 20.0).max(116.0);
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
                            ui.set_min_size(Vec2::new(card_inner_w, 64.0));
                            ui.set_max_size(Vec2::new(card_inner_w, 72.0));
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(preset.label()).font(semi_font(12.5)).color(
                                            rgb(if selected { theme.accent } else { theme.text }),
                                        ),
                                    );
                                    if selected {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let (dr, _) = ui.allocate_exact_size(
                                                    Vec2::splat(7.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().circle_filled(
                                                    dr.center(),
                                                    3.0,
                                                    rgb(theme.accent),
                                                );
                                            },
                                        );
                                    }
                                });
                                ui.add_space(2.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(preset.blurb())
                                            .font(body_font(9.8))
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

    // ---------------- Balanced two-column main area ----------------
    let render_left_column = |ui: &mut Ui, config: &mut OverlayConfig, act: &mut OverlayActions| {
        // Layout & Behavior
        card(ui, theme, |ui| {
            section_header(ui, theme, "Layout & Behavior", None);
            if switch_row(
                ui,
                theme,
                "Enable overlay",
                "Master switch for the in-game HUD",
                &mut config.enabled,
            ) {
                act.dirty_config = true;
                act.sound_toggle = true;
            }
            ui.add_space(6.0);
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
            ui.add_space(6.0);
            if switch_row(
                ui,
                theme,
                &format!("Hotkey ({OVERLAY_HOTKEY_LABEL})"),
                "Toggle the overlay from inside any game",
                &mut config.hotkey_enabled,
            ) {
                act.dirty_config = true;
                act.sound_toggle = true;
            }
            ui.add_space(6.0);
            if switch_row(
                ui,
                theme,
                "Show tips",
                "Live tuning tips and game tips inside the HUD",
                &mut config.show_tips,
            ) {
                act.dirty_config = true;
                act.sound_toggle = true;
            }
            ui.add_space(6.0);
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

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            ui.label(
                RichText::new("SCREEN ANCHOR")
                    .font(mono_font(8.5))
                    .color(rgb(theme.text_muted)),
            );
            ui.add_space(4.0);
            if render_anchor_picker(ui, config, theme) {
                act.dirty_config = true;
                act.sound_click = true;
            }
            ui.add_space(8.0);

            egui::Grid::new("overlay_layout_grid")
                .num_columns(2)
                .spacing(Vec2::new(14.0, 7.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Offset")
                            .font(semi_font(11.2))
                            .color(rgb(theme.text)),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::DragValue::new(&mut config.offset_x)
                                    .range(-2000..=2000)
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
                                    .range(-2000..=2000)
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

                    ui.label(
                        RichText::new("Opacity")
                            .font(semi_font(11.2))
                            .color(rgb(theme.text)),
                    );
                    if ui
                        .add(egui::Slider::new(&mut config.opacity, 0.4..=1.0).fixed_decimals(2))
                        .changed()
                    {
                        act.dirty_config = true;
                    }
                    ui.end_row();

                    ui.label(
                        RichText::new("Overlay scale")
                            .font(semi_font(11.2))
                            .color(rgb(theme.text)),
                    );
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

                    ui.label(
                        RichText::new("Tip rotation")
                            .font(semi_font(11.2))
                            .color(rgb(theme.text)),
                    );
                    if ui
                        .add(egui::Slider::new(&mut config.tips_rotate_secs, 3..=60).suffix(" s"))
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
                    config.tips_rotate_secs = 8;
                    act.dirty_config = true;
                    act.sound_click = true;
                }
            });
        });

        ui.add_space(10.0);

        // Custom Builder
        card(ui, theme, |ui| {
            section_header(ui, theme, "Custom Builder", None);
            if config.preset != OverlayPreset::Custom {
                ui.label(
                    RichText::new("Switch to the Custom preset to pick individual HUD items, width, text scale, and accent color.")
                        .font(body_font(10.5))
                        .color(rgb(theme.text_muted)),
                );
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Switch to Custom")
                                .font(semi_font(11.0))
                                .color(rgb(theme.text)),
                        )
                        .fill(rgba(theme.accent, 0.14))
                        .stroke(Stroke::new(1.0, rgba(theme.accent, 0.45))),
                    )
                    .clicked()
                {
                    config.preset = OverlayPreset::Custom;
                    act.dirty_config = true;
                    act.sound_click = true;
                }
                return;
            }
            let c = &mut config.custom;
            egui::Grid::new("overlay_custom_flags")
                .num_columns(2)
                .spacing(Vec2::new(18.0, 5.0))
                .show(ui, |ui| {
                    let mut changed = false;
                    changed |= ui.checkbox(&mut c.show_fps, "FPS counter").changed();
                    changed |= ui.checkbox(&mut c.show_frametime, "Frame time").changed();
                    ui.end_row();
                    changed |= ui.checkbox(&mut c.show_lows, "1% / 0.1% lows").changed();
                    changed |= ui.checkbox(&mut c.show_graph, "Frame time graph").changed();
                    ui.end_row();
                    changed |= ui.checkbox(&mut c.show_session, "Session stats").changed();
                    changed |= ui
                        .checkbox(&mut c.show_frame_gen, "Frame gen info")
                        .changed();
                    ui.end_row();
                    changed |= ui.checkbox(&mut c.show_upscaler, "Upscaler info").changed();
                    changed |= ui
                        .checkbox(&mut c.show_present_mode, "Present mode / drops")
                        .changed();
                    ui.end_row();
                    changed |= ui
                        .checkbox(&mut c.show_hardware, "Hardware specs")
                        .changed();
                    changed |= ui
                        .checkbox(&mut c.show_hardware_full, "Full hardware details")
                        .changed();
                    ui.end_row();
                    changed |= ui.checkbox(&mut c.show_tips, "Tips in overlay").changed();
                    ui.label("");
                    ui.end_row();
                    if changed {
                        act.dirty_config = true;
                    }
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            egui::Grid::new("overlay_custom_layout")
                .num_columns(2)
                .spacing(Vec2::new(14.0, 7.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Width")
                            .font(semi_font(11.2))
                            .color(rgb(theme.text)),
                    );
                    if ui
                        .add(egui::Slider::new(&mut c.width, 250.0..=480.0).suffix(" px"))
                        .changed()
                    {
                        act.dirty_config = true;
                    }
                    ui.end_row();

                    ui.label(
                        RichText::new("Text scale")
                            .font(semi_font(11.2))
                            .color(rgb(theme.text)),
                    );
                    if ui
                        .add(
                            egui::Slider::new(&mut c.font_scale, 0.8..=1.4)
                                .fixed_decimals(2)
                                .suffix("x"),
                        )
                        .changed()
                    {
                        act.dirty_config = true;
                    }
                    ui.end_row();

                    ui.label(
                        RichText::new("Accent color")
                            .font(semi_font(11.2))
                            .color(rgb(theme.text)),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .checkbox(&mut c.use_theme_accent, "Use theme accent")
                            .changed()
                        {
                            act.dirty_config = true;
                        }
                        if !c.use_theme_accent && ui.color_edit_button_srgb(&mut c.accent).changed()
                        {
                            act.dirty_config = true;
                        }
                    });
                    ui.end_row();
                });

            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(RichText::new("Reset custom").font(body_font(10.0)))
                    .clicked()
                {
                    config.custom = OverlayCustomConfig::default();
                    act.dirty_config = true;
                    act.sound_click = true;
                }
            });
        });

        ui.add_space(10.0);

        // PresentMon helper
        card(ui, theme, |ui| {
            section_header(ui, theme, "FPS Helper (PresentMon)", None);
            ui.label(
                RichText::new("PresentMon is a free, open-source frame capture tool from Intel (MIT license). OLauncher downloads it from the official GitHub release and verifies its SHA-256 checksum.")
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
                } else {
                    format!(
                        "Ready{}",
                        if input.presentmon_version_hint.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", input.presentmon_version_hint)
                        }
                    )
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
                    .font(semi_font(11.2))
                    .color(rgb(theme.bg)),
                )
                .fill(rgb(theme.accent))
                .corner_radius(CornerRadius::same(7));
                if ui.add_enabled(!input.presentmon_downloading, dl).clicked() {
                    act.download_presentmon = true;
                }
                if ui
                    .add(egui::Button::new(
                        RichText::new("Locate exe...").font(semi_font(11.0)),
                    ))
                    .clicked()
                {
                    act.locate_presentmon = true;
                }
                if !config.presentmon_path.trim().is_empty()
                    && ui
                        .add(egui::Button::new(
                            RichText::new("Clear custom path").font(semi_font(11.0)),
                        ))
                        .clicked()
                {
                    act.clear_presentmon = true;
                }
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new("Custom exe path (optional, overrides auto-detect):")
                    .font(body_font(9.8))
                    .color(rgb(theme.text_muted)),
            );
            let custom_trimmed = config.presentmon_path.trim().trim_matches('"');
            let custom_missing =
                !custom_trimmed.is_empty() && !std::path::Path::new(custom_trimmed).is_file();
            if ui
                .add_sized(
                    [ui.available_width(), 24.0],
                    egui::TextEdit::singleline(&mut config.presentmon_path)
                        .hint_text(r"C:\Tools\PresentMon.exe")
                        .font(mono_font(10.0)),
                )
                .changed()
            {
                act.dirty_config = true;
            }
            if custom_missing {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(
                        "Custom path not found on disk. Auto-detect is being used instead.",
                    )
                    .font(body_font(9.6))
                    .color(rgb(WARN_RGB)),
                );
            }
            if status.source == FpsSourceState::Error && !status.source_detail.is_empty() {
                ui.add_space(5.0);
                egui::Frame::new()
                    .fill(rgba(BAD_RGB, 0.12))
                    .stroke(Stroke::new(1.0, rgba(BAD_RGB, 0.4)))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(&status.source_detail)
                                    .font(body_font(9.8))
                                    .color(rgb(BAD_RGB)),
                            )
                            .wrap(),
                        );
                    });
            }
        });
    };

    let render_right_column = |ui: &mut Ui, config: &OverlayConfig| {
        // Live HUD Preview
        card(ui, theme, |ui| {
            section_header(
                ui,
                theme,
                "HUD Preview",
                Some(if status.source == FpsSourceState::Live {
                    "LIVE"
                } else {
                    "PREVIEW DATA"
                }),
            );
            render_hud_preview(ui, config, status, hw, input.tips, theme);
        });

        ui.add_space(10.0);

        // Live Telemetry Snapshot
        card(ui, theme, |ui| {
            section_header(ui, theme, "Live Telemetry", None);
            let m = &status.metrics;
            let live = status.source == FpsSourceState::Live;
            ui.horizontal(|ui| {
                let fps_text = if live && m.fps > 0.0 {
                    format!("{:.0}", m.fps.round())
                } else {
                    "--".to_string()
                };
                ui.label(
                    RichText::new(fps_text)
                        .font(semi_font(34.0))
                        .color(rgb(if live { theme.accent } else { theme.text_muted })),
                );
                ui.vertical(|ui| {
                    ui.add_space(5.0);
                    ui.label(
                        RichText::new("FPS")
                            .font(mono_font(9.5))
                            .color(rgb(theme.text_muted)),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{} · {}",
                                status.source.label(),
                                status.source_detail
                            ))
                            .font(body_font(9.6))
                            .color(rgb(theme.text_muted)),
                        )
                        .truncate(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("TRACKING")
                                .font(mono_font(8.2))
                                .color(rgb(theme.text_muted)),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(if status.target_label.trim().is_empty() {
                                    "No active game"
                                } else {
                                    status.target_label.as_str()
                                })
                                .font(semi_font(11.5))
                                .color(rgb(theme.text)),
                            )
                            .truncate(),
                        );
                    });
                });
            });

            let target_ms = if hw.refresh_hz > 0 {
                Some(1000.0 / hw.refresh_hz as f32)
            } else {
                None
            };
            let palette = HudPalette {
                accent: theme.accent,
                accent2: theme.accent_secondary,
                bg: theme.bg,
                text: theme.text,
                muted: theme.text_muted,
            };
            draw_sparkline(ui, &m.graph, target_ms, &palette, 48.0);
            ui.add_space(8.0);

            let tile_gap = 6.0;
            let cols = 2usize;
            let tile_w =
                ((ui.available_width() - tile_gap * (cols as f32 - 1.0)) / cols as f32).max(100.0);
            let fg_value = dash(if m.frame_gen_active {
                format!(
                    "{} · {:.0}% · {:.1}x",
                    if m.frame_gen_kind.is_empty() {
                        "Generated"
                    } else {
                        &m.frame_gen_kind
                    },
                    m.generated_pct,
                    m.frame_gen_x.max(1.0)
                )
            } else {
                String::new()
            });
            let tiles: [(&str, String, Option<[u8; 3]>); 8] = [
                (
                    "Avg FPS",
                    dash(if m.fps_avg > 0.0 {
                        format!("{:.0}", m.fps_avg.round())
                    } else {
                        String::new()
                    }),
                    None,
                ),
                (
                    "Frame time",
                    dash(if m.frametime_ms > 0.0 {
                        format!("{:.2} ms", m.frametime_ms)
                    } else {
                        String::new()
                    }),
                    None,
                ),
                (
                    "1% low",
                    dash(if m.low_1pct > 0.0 {
                        format!("{:.0} FPS", m.low_1pct.round())
                    } else {
                        String::new()
                    }),
                    None,
                ),
                (
                    "0.1% low",
                    dash(if m.low_01pct > 0.0 {
                        format!("{:.0} FPS", m.low_01pct.round())
                    } else {
                        String::new()
                    }),
                    None,
                ),
                (
                    "Frames / session",
                    dash(if m.sample_count > 0 {
                        format!("{} · {:.0}s", m.sample_count, m.session_secs)
                    } else {
                        String::new()
                    }),
                    None,
                ),
                (
                    "Frame gen (live)",
                    fg_value,
                    Some(if m.frame_gen_active {
                        theme.accent_secondary
                    } else {
                        theme.text_muted
                    }),
                ),
                ("Present mode", dash(m.present_mode.clone()), None),
                (
                    "Dropped (5s)",
                    m.dropped_recent.to_string(),
                    if m.dropped_recent > 0 {
                        Some(WARN_RGB)
                    } else {
                        None
                    },
                ),
            ];
            for pair in tiles.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tile_gap;
                    for (label, value, color) in pair {
                        metric_tile(ui, theme, tile_w, label, value, *color);
                    }
                });
                ui.add_space(5.0);
            }
        });

        ui.add_space(10.0);

        // Hardware Specs
        card(ui, theme, |ui| {
            section_header(ui, theme, "Hardware Specs", None);
            kv_row(ui, theme, "GPU", &dash(hw.gpu.clone()), None);
            kv_row(ui, theme, "VRAM", &dash(hw.vram.clone()), None);
            kv_row(ui, theme, "GPU driver", &dash(hw.gpu_driver.clone()), None);
            kv_row(
                ui,
                theme,
                "CPU",
                &dash(if hw.cpu_threads > 0 {
                    format!("{} · {} threads", hw.cpu, hw.cpu_threads)
                } else {
                    hw.cpu.clone()
                }),
                None,
            );
            kv_row(ui, theme, "RAM", &hw.ram_line(), None);
            kv_row(ui, theme, "Display", &hw.display_line(), None);
            kv_row(ui, theme, "OS", &dash(hw.os.clone()), None);
        });

        ui.add_space(10.0);

        // Upscaler & Frame Gen Detection
        card(ui, theme, |ui| {
            section_header(ui, theme, "Upscaler & Frame Gen Detection", None);
            kv_row(
                ui,
                theme,
                "Module scan",
                &format!(
                    "{} ({} modules)",
                    status.tech.state.label(),
                    status.tech.modules_scanned
                ),
                Some(match status.tech.state {
                    TechScanState::Ok => theme.accent,
                    TechScanState::Denied | TechScanState::Unavailable => WARN_RGB,
                    TechScanState::NotScanned => theme.text_muted,
                }),
            );
            kv_row(
                ui,
                theme,
                "Upscaler loaded",
                &dash(if status.tech.upscalers.is_empty() {
                    String::new()
                } else {
                    status.tech.upscalers.join(" + ")
                }),
                Some(theme.accent),
            );
            kv_row(
                ui,
                theme,
                "Frame gen loaded",
                &dash(if status.tech.frame_gen.is_empty() {
                    String::new()
                } else {
                    status.tech.frame_gen.join(" + ")
                }),
                Some(theme.accent_secondary),
            );
            ui.add_space(3.0);
            ui.add(
                egui::Label::new(
                    RichText::new(if status.tech.note.is_empty() {
                        "Loaded means the DLL is present in the game process. Active means PresentMon observes generated frames."
                    } else {
                        status.tech.note.as_str()
                    })
                    .font(body_font(9.6))
                    .color(rgb(theme.text_muted)),
                )
                .wrap(),
            );
            if !status.live_tips.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("LIVE TUNING TIPS")
                        .font(mono_font(8.2))
                        .color(rgb(theme.text_muted)),
                );
                for tip in &status.live_tips {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(">")
                                .color(rgb(theme.accent))
                                .font(mono_font(9.5)),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(tip)
                                    .font(body_font(10.0))
                                    .color(rgb(theme.text)),
                            )
                            .wrap(),
                        );
                    });
                }
            }
        });
    };

    if wide {
        let gap = 12.0;
        let total = ui.available_width();
        let left_w = ((total - gap) * 0.48).round();
        let right_w = (total - gap - left_w).max(260.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_width(left_w);
                    render_left_column(ui, config, &mut act);
                },
            );
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_width(right_w);
                    render_right_column(ui, config);
                },
            );
        });
    } else {
        render_right_column(ui, config);
        ui.add_space(10.0);
        render_left_column(ui, config, &mut act);
    }

    ui.add_space(10.0);

    // ---------------- Game Tips & Quick Lookups ----------------
    card(ui, theme, |ui| {
        let lang_tag = format!("LANGUAGE: {} (BETA)", input.language_label.to_uppercase());
        section_header(ui, theme, "Game Tips & Quick Lookups", Some(&lang_tag));
        let running_label = input.tracked_label.unwrap_or("");
        ui.horizontal_wrapped(|ui| {
            let selected_title = input
                .selected_game_id
                .and_then(|id| input.games.iter().find(|g| g.id == id))
                .map(|g| g.title.clone())
                .unwrap_or_else(|| {
                    if running_label.is_empty() {
                        "Select a game".to_string()
                    } else {
                        running_label.to_string()
                    }
                });
            let mut picked: Option<String> = None;
            egui::ComboBox::from_id_salt("overlay_tips_game_combo")
                .selected_text(selected_title)
                .width(240.0)
                .show_ui(ui, |ui| {
                    for g in input.games {
                        let sel = input.selected_game_id == Some(g.id.as_str());
                        if ui.selectable_label(sel, &g.title).clicked() {
                            picked = Some(g.id.clone());
                        }
                    }
                });
            if let Some(id) = picked {
                act.select_game = Some(id);
            }
            if input.tips_loading {
                ui.spinner();
                ui.label(
                    RichText::new("Fetching free tips...")
                        .font(body_font(10.2))
                        .color(rgb(theme.text_muted)),
                );
            } else {
                let btn_label = if config.online_tips {
                    "Refresh tips"
                } else {
                    "Refresh links"
                };
                if ui
                    .add(egui::Button::new(
                        RichText::new(btn_label).font(semi_font(11.0)),
                    ))
                    .clicked()
                {
                    act.refresh_tips = true;
                }
            }
        });
        ui.add_space(6.0);
        match input.tips {
            Some(tips) => {
                ui.label(
                    RichText::new(&tips.note)
                        .font(mono_font(9.0))
                        .color(rgb(theme.text_muted)),
                );
                ui.add_space(5.0);
                if tips.items.is_empty() {
                    ui.label(
                        RichText::new("No external tips for this game right now. Use the quick lookups below.")
                            .font(body_font(10.2))
                            .color(rgb(theme.text_muted)),
                    );
                }
                for tip in &tips.items {
                    egui::Frame::new()
                        .fill(rgba(theme.surface_elevated, 0.45))
                        .stroke(Stroke::new(
                            1.0,
                            rgba(theme.border, theme.border_opacity * 0.3),
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                chip_text(ui, &tip.source.to_uppercase(), theme.accent, false);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&tip.text)
                                            .font(body_font(10.2))
                                            .color(rgb(theme.text)),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                    ui.add_space(4.0);
                }
                ui.add_space(5.0);
                ui.label(
                    RichText::new("QUICK LOOKUPS (opens in your browser)")
                        .font(mono_font(8.2))
                        .color(rgb(theme.text_muted)),
                );
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    for link in &tips.links {
                        let resp = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(&link.label)
                                        .font(semi_font(10.5))
                                        .color(rgb(theme.text)),
                                )
                                .fill(rgba(theme.accent, 0.11))
                                .stroke(Stroke::new(1.0, rgba(theme.accent, 0.38)))
                                .corner_radius(CornerRadius::same(7)),
                            )
                            .on_hover_text(format!("{}\n{}", link.url, link.hint));
                        if resp.clicked() {
                            act.open_url = Some(link.url.clone());
                        }
                    }
                });
            }
            None => {
                ui.label(
                    RichText::new(if input.tips_loading {
                        "Looking for PCGamingWiki fixes and Steam news..."
                    } else if config.online_tips {
                        "Select a game and press Refresh tips to load free tips and lookup links."
                    } else {
                        "Online tips are turned off. Turn them on above, or press Refresh links for offline lookup links."
                    })
                    .font(body_font(10.2))
                    .color(rgb(theme.text_muted)),
                );
            }
        }
    });

    act
}
