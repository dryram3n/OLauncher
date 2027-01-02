use crate::artwork::ArtManager;
use crate::models::{AppConfig, GameEntry, LibraryViewTab, SortMode};
use crate::theme::{all_builtin_presets, apply_preset_bundle, mix_rgb, rgb, rgba};
use crate::ui::components::{
    IconKind, body_font, draw_cover_art, mono_font, paint_icon, pill_button, semi_font,
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

#[derive(Default)]
pub struct ImmersiveActions {
    pub exit_immersive: bool,
    pub launch_game: Option<String>,
    pub toggle_fav: Option<String>,
    pub open_detail: Option<String>,
    pub open_info: Option<String>,
    pub open_profile: bool,
    pub toggle_overlay: bool,
    pub open_settings: bool,
    pub start_scan: bool,
    pub quit_app: bool,
    pub dirty_config: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_immersive_view(
    ui: &mut egui::Ui,
    config: &mut AppConfig,
    games: &[GameEntry],
    filtered_indices: &[usize],
    focus_idx: &mut usize,
    scroll_pos: &mut f32,
    active_tab: &mut LibraryViewTab,
    quick_menu_open: &mut bool,
    running_ids: &std::collections::HashSet<String>,
    gamepad_name: Option<&str>,
    dt: f32,
    art: &mut ArtManager,
) -> (ImmersiveActions, Option<[u8; 3]>) {
    let ctx = ui.ctx().clone();
    let mut act = ImmersiveActions::default();
    let theme = config.theme.clone();
    let screen = ctx.content_rect();
    let mut hero_tint: Option<[u8; 3]> = None;

    if !filtered_indices.is_empty() {
        *focus_idx = (*focus_idx).min(filtered_indices.len() - 1);
    } else {
        *focus_idx = 0;
    }

    // Smooth spring scroll interpolation
    let target = *focus_idx as f32;
    let lerp = if config.effects.smooth_animations {
        1.0 - (-dt * 11.0).exp()
    } else {
        1.0
    };
    *scroll_pos += (target - *scroll_pos) * lerp;
    if (*scroll_pos - target).abs() < 0.002 {
        *scroll_pos = target;
    }

    // Mouse wheel glides carousel left/right
    let wheel = ctx.input(|i| i.smooth_scroll_delta.y);
    if !*quick_menu_open && wheel.abs() > 8.0 && !filtered_indices.is_empty() {
        if wheel < 0.0 {
            *focus_idx = (*focus_idx + 1).min(filtered_indices.len() - 1);
        } else {
            *focus_idx = focus_idx.saturating_sub(1);
        }
    }

    // Pre-fetch focused game hero texture handle id & dominant tint before painting panel
    let hero_info = filtered_indices.get(*focus_idx).and_then(|&game_idx| {
        let fg = &games[game_idx];
        art.get_hero(fg).map(|(tex, dom)| {
            hero_tint = Some(dom);
            (tex.id(), tex.resolution_vec2())
        })
    });

    // Main central area
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            let full = ui.max_rect();

            // Paint full-bleed hero image FIRST inside the panel so all HUD/cards render sharply ABOVE it
            if let Some((tex_id, tex_sz)) = hero_info {
                let sa = screen.width() / screen.height().max(1.0);
                let ta = tex_sz.x / tex_sz.y.max(1.0);
                let uv = if ta > sa {
                    let vis = sa / ta;
                    let pad = (1.0 - vis) * 0.5;
                    Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
                } else {
                    let vis = ta / sa;
                    let pad = (1.0 - vis) * 0.5;
                    Rect::from_min_max(Pos2::new(0.0, pad), Pos2::new(1.0, 1.0 - pad))
                };
                ui.painter().image(
                    tex_id,
                    full,
                    uv,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 118),
                );
                // Smooth top/bottom vertical dark vignette using vertex-colored mesh
                let bg = theme.bg;
                let mut mesh = egui::Mesh::default();
                let y_stops = [
                    (full.top(), 210u8),
                    (full.top() + full.height() * 0.24, 112u8),
                    (full.top() + full.height() * 0.62, 130u8),
                    (full.bottom(), 238u8),
                ];
                for &(y, a) in &y_stops {
                    let c = Color32::from_rgba_unmultiplied(bg[0], bg[1], bg[2], a);
                    mesh.colored_vertex(Pos2::new(full.left(), y), c);
                    mesh.colored_vertex(Pos2::new(full.right(), y), c);
                }
                for row in 0..3u32 {
                    let i = row * 2;
                    mesh.add_triangle(i, i + 1, i + 2);
                    mesh.add_triangle(i + 1, i + 3, i + 2);
                }
                ui.painter().add(egui::Shape::mesh(mesh));
            }

            // Top HUD bar (responsive so filter pills never overlap clock/buttons at 860px width!)
            let compact_hud = full.width() < 1040.0;
            let top_h = if compact_hud { 90.0 } else { 60.0 };
            let top_rect = Rect::from_min_size(full.min, Vec2::new(full.width(), 54.0));
            ui.painter().text(
                Pos2::new(top_rect.left() + 28.0, top_rect.center().y),
                Align2::LEFT_CENTER,
                "OLAUNCHER",
                semi_font(15.0),
                rgb(theme.accent),
            );
            if !compact_hud {
                ui.painter().text(
                    Pos2::new(top_rect.left() + 140.0, top_rect.center().y),
                    Align2::LEFT_CENTER,
                    "IMMERSIVE",
                    mono_font(10.5),
                    rgb(theme.text_muted),
                );
            }

            // Quick filter pills (centered in top bar when wide, tucked neatly below on narrow windows)
            let tabs = [
                ("All", LibraryViewTab::All),
                ("Favorites", LibraryViewTab::Favorites),
                ("Recent", LibraryViewTab::Recent),
                ("Pinned", LibraryViewTab::Pinned),
            ];
            let pills_center = if compact_hud {
                Pos2::new(full.center().x, full.top() + 70.0)
            } else {
                top_rect.center()
            };
            let pills_area = Rect::from_center_size(pills_center, Vec2::new(340.0, 32.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(pills_area), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (label, tab) in tabs {
                        let active = *active_tab == tab;
                        if pill_button(ui, label, active, &theme, None).clicked() {
                            *active_tab = tab;
                            *focus_idx = 0;
                        }
                    }
                });
            });

            // Right HUD (gamepad dot + clock + quick menu + exit)
            let right_area = Rect::from_min_max(
                Pos2::new(top_rect.right() - 280.0, top_rect.top()),
                top_rect.right_bottom(),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(right_area), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(24.0);
                    if pill_button(ui, "Exit", false, &theme, None).clicked() {
                        act.exit_immersive = true;
                    }
                    if pill_button(ui, "Menu", *quick_menu_open, &theme, Some(theme.accent)).clicked() {
                        *quick_menu_open = !*quick_menu_open;
                    }
                    if config.show_clock_in_immersive {
                        ui.label(
                            RichText::new(local_clock_text())
                                .font(mono_font(12.5))
                                .color(rgb(theme.text)),
                        );
                    }
                    if let Some(gp) = gamepad_name {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                        paint_icon(ui.painter(), r.center(), 15.0, IconKind::Gamepad, rgb(theme.accent));
                        resp.on_hover_text(format!("Controller: {gp}"));
                    }
                });
            });

            // Empty library message
            if filtered_indices.is_empty() {
                ui.painter().text(
                    full.center(),
                    Align2::CENTER_CENTER,
                    "No games in this view. Press Menu to switch filter or scan drives.",
                    semi_font(20.0),
                    rgb(theme.text_muted),
                );
                return;
            }

            // Focused game carousel sized from BOTH width & height (crisp at 860x560 AND 4K!)
            let focused_game = &games[filtered_indices[*focus_idx]];
            let is_running = running_ids.contains(&focused_game.id);
            let avail_h = (full.height() - top_h - 190.0).max(160.0);
            let base_w_from_h = (avail_h / 1.48) * 0.78;
            let base_w_from_w = full.width() * 0.145;
            let base_w = base_w_from_h.min(base_w_from_w).clamp(112.0, 360.0);
            let base_h = base_w * 1.48;
            let center_y = full.top() + top_h + avail_h * 0.50;
            let gap = (base_w * 0.14).clamp(16.0, 40.0);
            let step_x = base_w + gap;

            // Draw back-to-front so center card sits cleanly on top
            let mut order: Vec<usize> = (0..filtered_indices.len())
                .filter(|&i| (i as f32 - *scroll_pos).abs() < 6.5)
                .collect();
            order.sort_by(|&a, &b| {
                let da = (a as f32 - *scroll_pos).abs();
                let db = (b as f32 - *scroll_pos).abs();
                db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
            });

            for i in order {
                let dist = i as f32 - *scroll_pos;
                let abs_d = dist.abs();
                let focus_t = (1.0 - abs_d).clamp(0.0, 1.0);
                let scale = 0.84 + focus_t * 0.30;
                let w = base_w * scale;
                let h = base_h * scale;
                let x = full.center().x + dist * step_x;
                let y = center_y - focus_t * 14.0;
                let rect = Rect::from_center_size(Pos2::new(x, y), Vec2::new(w, h));
                let g = &games[filtered_indices[i]];
                let resp = ui.interact(rect, egui::Id::unique("imm_card").with(&g.id), Sense::click());

                if focus_t > 0.08 && theme.glow_intensity > 0.01 {
                    let r_base = theme.card_radius;
                    ui.painter().rect(
                        rect.expand(6.5),
                        CornerRadius::same((r_base + 7.0).round() as u8),
                        Color32::TRANSPARENT,
                        Stroke::new(6.0, rgba(theme.glow, focus_t * 0.14 * theme.glow_intensity)),
                        egui::StrokeKind::Outside,
                    );
                    ui.painter().rect(
                        rect.expand(2.5),
                        CornerRadius::same((r_base + 3.0).round() as u8),
                        Color32::TRANSPARENT,
                        Stroke::new(3.0, rgba(theme.accent, focus_t * 0.36 * theme.glow_intensity)),
                        egui::StrokeKind::Outside,
                    );
                }

                draw_cover_art(ui.painter(), rect, g, art, theme.card_radius, &theme);

                // Dim unfocused cards subtly
                if focus_t < 0.99 {
                    let dim_a = ((1.0 - focus_t) * 145.0).round() as u8;
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(theme.card_radius.round() as u8),
                        Color32::from_rgba_unmultiplied(6, 7, 10, dim_a),
                    );
                }

                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(theme.card_radius.round() as u8),
                    Stroke::new(
                        if focus_t > 0.5 { 2.2 } else { 1.0 },
                        if focus_t > 0.5 {
                            rgb(theme.accent)
                        } else {
                            rgba(theme.border, 0.45)
                        },
                    ),
                    egui::StrokeKind::Inside,
                );

                if resp.clicked() {
                    if i == *focus_idx {
                        act.launch_game = Some(g.id.clone());
                    } else {
                        *focus_idx = i;
                    }
                }
            }

            // Focused Game Info Strip anchored cleanly above bottom glyph bar (never overlaps!)
            let bar_y = full.bottom() - 24.0;
            let action_y = (center_y + base_h * 0.62 + 78.0).min(bar_y - 44.0);
            let info_y = action_y - 68.0;
            let title_clip = ui.painter().with_clip_rect(Rect::from_center_size(
                Pos2::new(full.center().x, info_y),
                Vec2::new((full.width() - 80.0).max(200.0), 54.0),
            ));
            let drew_logo = if let Some(logo_tex) = art.get_logo(focused_game) {
                let sz = logo_tex.resolution_vec2();
                if sz.x > 1.0 && sz.y > 1.0 {
                    let max_h = 46.0;
                    let max_w = (full.width() * 0.34).clamp(180.0, 380.0);
                    let scale = (max_h / sz.y).min(max_w / sz.x);
                    let logo_rect = Rect::from_center_size(
                        Pos2::new(full.center().x, info_y - 4.0),
                        Vec2::new(sz.x * scale, sz.y * scale),
                    );
                    title_clip.rect_filled(
                        logo_rect.expand2(Vec2::new(18.0, 6.0)),
                        CornerRadius::same(12),
                        rgba(theme.bg, 0.42),
                    );
                    title_clip.image(
                        logo_tex.id(),
                        logo_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if !drew_logo {
                title_clip.text(
                    Pos2::new(full.center().x, info_y),
                    Align2::CENTER_CENTER,
                    &focused_game.title,
                    semi_font((base_w * 0.14).clamp(20.0, 34.0)),
                    rgb(theme.text),
                );
            }
            let meta = format!(
                "{}  ·  {}  ·  {}  ·  {}",
                focused_game.source.label(),
                if focused_game.drive.is_empty() { "Virtual" } else { &focused_game.drive },
                focused_game.format_size(),
                focused_game.format_playtime(),
            );
            ui.painter().text(
                Pos2::new(full.center().x, info_y + 28.0),
                Align2::CENTER_CENTER,
                meta,
                body_font(13.0),
                rgb(theme.text_muted),
            );

            // Launch + Favorite + Details actions (dynamically measured Play icon + label)
            let action_area = Rect::from_center_size(
                Pos2::new(full.center().x, action_y),
                Vec2::new(420.0, 44.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(action_area), |ui| {
                ui.horizontal_centered(|ui| {
                    let play_label = if is_running { "RELAUNCH" } else { "PLAY" };
                    let pg = ui
                        .painter()
                        .layout_no_wrap(play_label.to_string(), semi_font(14.5), rgb(theme.bg));
                    let pw = (pg.size().x + 64.0).max(152.0);
                    let total_row_w = pw + 8.0 + 78.0 + 8.0 + 74.0 + 8.0 + 36.0;
                    ui.add_space(((420.0 - total_row_w) * 0.5).max(0.0));
                    let (pr, pr_resp) = ui.allocate_exact_size(Vec2::new(pw, 40.0), Sense::click());
                    let play_col = if is_running {
                        rgb([66, 224, 146])
                    } else if pr_resp.hovered() {
                        rgb(mix_rgb(theme.accent, [255, 255, 255], 0.16))
                    } else {
                        rgb(theme.accent)
                    };
                    ui.painter().rect_filled(pr, CornerRadius::same(20), play_col);
                    let gw = 14.0 + 9.0 + pg.size().x;
                    let gx = pr.center().x - gw * 0.5;
                    paint_icon(
                        ui.painter(),
                        Pos2::new(gx + 7.0, pr.center().y),
                        14.0,
                        IconKind::Play,
                        rgb(theme.bg),
                    );
                    ui.painter().galley(
                        Pos2::new(gx + 23.0, pr.center().y - pg.size().y * 0.5),
                        pg,
                        rgb(theme.bg),
                    );
                    pr_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, play_label)
                    });
                    if pr_resp.clicked() {
                        act.launch_game = Some(focused_game.id.clone());
                    }

                    ui.add_space(8.0);
                    let fav_label = if focused_game.favorite { "Unfav" } else { "Favorite" };
                    if pill_button(
                        ui,
                        fav_label,
                        focused_game.favorite,
                        &theme,
                        Some([250, 206, 86]),
                    )
                    .clicked()
                    {
                        act.toggle_fav = Some(focused_game.id.clone());
                    }
                    if pill_button(ui, "Details", false, &theme, None).clicked() {
                        act.open_detail = Some(focused_game.id.clone());
                        act.exit_immersive = true;
                    }
                    if pill_button(ui, "?", false, &theme, Some(theme.accent)).on_hover_text("Game Info & PC Specs").clicked() {
                        act.open_info = Some(focused_game.id.clone());
                    }
                });
            });

            // Bottom controller/keyboard glyph bar
            let glyphs = format!(
                "{} / {}     [A / Enter] Launch     [X / F] Favorite     [LB / RB] Filter     [Start / Tab] Menu     [Esc / F11] Desktop",
                if filtered_indices.is_empty() { 0 } else { *focus_idx + 1 },
                filtered_indices.len(),
            );
            ui.painter().text(
                Pos2::new(full.center().x, bar_y),
                Align2::CENTER_CENTER,
                glyphs,
                mono_font(10.5),
                rgba(theme.text_muted, 0.85),
            );
        });

    // Slide-in Quick Menu overlay
    if *quick_menu_open {
        egui::Window::new("immersive_quick_menu")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(Align2::RIGHT_CENTER, Vec2::new(-28.0, 0.0))
            .fixed_size(Vec2::new(300.0, 480.0))
            .frame(
                egui::Frame::new()
                    .fill(rgba(theme.surface, 0.94))
                    .stroke(Stroke::new(1.2, rgba(theme.accent, 0.55)))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(&ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("imm_quick_menu_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                ui.label(
                    RichText::new("QUICK MENU")
                        .font(mono_font(11.0))
                        .color(rgb(theme.accent)),
                );
                ui.add_space(10.0);

                ui.label(
                    RichText::new("Library Filter")
                        .font(body_font(11.5))
                        .color(rgb(theme.text_muted)),
                );
                ui.horizontal_wrapped(|ui| {
                    for (label, tab) in [
                        ("All", LibraryViewTab::All),
                        ("Favorites", LibraryViewTab::Favorites),
                        ("Pinned", LibraryViewTab::Pinned),
                        ("Recent", LibraryViewTab::Recent),
                    ] {
                        if pill_button(ui, label, *active_tab == tab, &theme, None).clicked() {
                            *active_tab = tab;
                            *focus_idx = 0;
                            *scroll_pos = 0.0;
                        }
                    }
                });
                ui.add_space(10.0);

                ui.label(
                    RichText::new("Sort By")
                        .font(body_font(11.5))
                        .color(rgb(theme.text_muted)),
                );
                egui::ComboBox::from_id_salt("imm_sort_combo")
                    .selected_text(config.sort_mode.label())
                    .width(248.0)
                    .show_ui(ui, |ui| {
                        for &m in SortMode::ALL {
                            if ui
                                .selectable_value(&mut config.sort_mode, m, m.label())
                                .clicked()
                            {
                                act.dirty_config = true;
                                ui.close();
                            }
                        }
                    });

                ui.add_space(12.0);
                ui.label(
                    RichText::new("Atmosphere Preset")
                        .font(body_font(11.5))
                        .color(rgb(theme.text_muted)),
                );
                ui.horizontal_wrapped(|ui| {
                    for (preset, sh, pt, snd) in all_builtin_presets() {
                        let is_cur = config.theme.preset_name == preset.preset_name;
                        if pill_button(ui, &preset.preset_name, is_cur, &theme, Some(preset.accent))
                            .clicked()
                        {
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
                        }
                    }
                });

                ui.add_space(12.0);
                if ui
                    .checkbox(&mut config.audio.enabled, "UI Sound Effects")
                    .changed()
                {
                    act.dirty_config = true;
                }
                if ui
                    .add(
                        egui::Slider::new(&mut config.effects.shader_intensity, 0.0..=1.4)
                            .text("Glow"),
                    )
                    .changed()
                {
                    act.dirty_config = true;
                }
                if ui
                    .add(
                        egui::Slider::new(&mut config.effects.hero_tint_strength, 0.0..=1.0)
                            .text("Hero Tint"),
                    )
                    .changed()
                {
                    act.dirty_config = true;
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(8.0);
                if ui.button("Rescan All Drives").clicked() {
                    act.start_scan = true;
                    *quick_menu_open = false;
                }
                if ui.button("Toggle Overlay HUD").clicked() {
                    act.toggle_overlay = true;
                    *quick_menu_open = false;
                }
                if ui.button("Open Profile & Achievements").clicked() {
                    act.open_profile = true;
                    act.exit_immersive = true;
                    *quick_menu_open = false;
                }
                if ui.button("Open Full Customization Studio").clicked() {
                    act.open_settings = true;
                    act.exit_immersive = true;
                    *quick_menu_open = false;
                }
                if ui.button("Exit Immersive Mode").clicked() {
                    act.exit_immersive = true;
                    *quick_menu_open = false;
                }
                ui.add_space(6.0);
                if ui
                    .button(RichText::new("Quit OLauncher").color(rgb([246, 108, 108])))
                    .clicked()
                {
                    act.quit_app = true;
                }
                });
            });
    }

    (act, hero_tint)
}

fn local_clock_text() -> String {
    #[cfg(windows)]
    {
        // Use simple local time from PowerShell? No, zero-spawn! Compute via Win32 GetLocalTime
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
        unsafe {
            GetLocalTime(&mut st);
        }
        let ampm = if st.hour >= 12 { "PM" } else { "AM" };
        let h12 = match st.hour % 12 {
            0 => 12,
            h => h,
        };
        format!("{h12}:{:02} {ampm}", st.minute)
    }
    #[cfg(not(windows))]
    {
        String::new()
    }
}
