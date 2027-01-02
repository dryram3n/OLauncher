//! Physics-driven spinning Roulette wheel rendered with layered Blender 3D metallic assets.

use crate::artwork::ArtManager;
use crate::audio::UiSound;
use crate::game_info::GameInfoCache;
use crate::models::{GameEntry, GameSource, ThemeConfig};
use crate::theme::{mix_rgb, rgb, rgba};
use crate::ui::blender_assets::{
    BlenderAssets, BlenderSprite, draw_rotated_sprite, draw_sprite_rect,
};
use crate::ui::components::{body_font, mono_font, semi_font};
use crate::ui::overlays::RouletteMood;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Key, Mesh, Pos2, Rect, RichText, Shape, Stroke, Vec2,
};
use std::collections::HashSet;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const MAX_WHEEL_SLICES: usize = 12;

#[derive(Debug, Clone)]
pub struct Spark {
    pub pos: Vec2,
    pub vel: Vec2,
    pub life: f32,
    pub color: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct WheelRouletteState {
    pub open: bool,
    pub mood: RouletteMood,
    pub source_filter: Option<GameSource>,
    pub pool_ids: Vec<String>,
    pub vetoed_ids: HashSet<String>,
    pub angle: f32,
    pub angular_vel: f32,
    pub spinning: bool,
    pub peg_angle: f32,
    pub peg_vel: f32,
    pub last_peg_idx: i32,
    pub winner_id: Option<String>,
    pub spin_seed: u64,
    pub drag_prev_angle: Option<f32>,
    pub sparks: Vec<Spark>,
}

impl Default for WheelRouletteState {
    fn default() -> Self {
        Self {
            open: false,
            mood: RouletteMood::Any,
            source_filter: None,
            pool_ids: Vec::new(),
            vetoed_ids: HashSet::new(),
            angle: 0.0,
            angular_vel: 0.0,
            spinning: false,
            peg_angle: 0.0,
            peg_vel: 0.0,
            last_peg_idx: -1,
            winner_id: None,
            spin_seed: 0x9E37_79B9_7F4A_7C15,
            drag_prev_angle: None,
            sparks: Vec::new(),
        }
    }
}

impl WheelRouletteState {
    fn next_rand(&mut self) -> f32 {
        let mut x = self.spin_seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;
        self.spin_seed = x;
        ((x >> 40) as f32) / ((1u64 << 24) as f32)
    }

    pub fn refresh_pool(
        &mut self,
        games: &[GameEntry],
        info_cache: &GameInfoCache,
        play_next_queue: &[String],
    ) {
        let mut candidates: Vec<&GameEntry> = filter_wheel_pool(
            games,
            self.mood,
            self.source_filter,
            info_cache,
            play_next_queue,
        )
        .into_iter()
        .filter(|g| !self.vetoed_ids.contains(&g.id))
        .collect();

        if candidates.is_empty() && !self.vetoed_ids.is_empty() {
            self.vetoed_ids.clear();
            candidates = filter_wheel_pool(
                games,
                self.mood,
                self.source_filter,
                info_cache,
                play_next_queue,
            );
        }

        // Deterministic shuffle slice capped at MAX_WHEEL_SLICES so every wedge is readable.
        if candidates.len() > MAX_WHEEL_SLICES {
            for i in (1..candidates.len()).rev() {
                let j = (self.next_rand() * (i + 1) as f32) as usize;
                let j = j.min(i);
                candidates.swap(i, j);
            }
            candidates.truncate(MAX_WHEEL_SLICES);
        }

        self.pool_ids = candidates.into_iter().map(|g| g.id.clone()).collect();
        self.winner_id = None;
        self.last_peg_idx = -1;
    }

    pub fn start_spin(&mut self, initial_vel: Option<f32>) {
        if self.pool_ids.len() < 2 {
            if let Some(only) = self.pool_ids.first() {
                self.winner_id = Some(only.clone());
            }
            return;
        }
        let rand_kick = 11.5 + self.next_rand() * 8.5;
        self.angular_vel = initial_vel.unwrap_or(rand_kick).clamp(7.0, 26.0);
        self.spinning = true;
        self.winner_id = None;
        self.sparks.clear();
    }

    /// Exact mathematical wedge index currently resting under the 12 o'clock pointer (`-PI/2`).
    pub fn slice_under_pointer(&self) -> Option<usize> {
        let n = self.pool_ids.len();
        if n == 0 {
            return None;
        }
        let step = TAU / n as f32;
        // Slice `i` occupies `[angle - FRAC_PI_2 + i*step, angle - FRAC_PI_2 + (i+1)*step)`.
        // At pointer angle `-FRAC_PI_2`, local angle into rotor is `(-self.angle) rem_euclid TAU`.
        let rel = (-self.angle).rem_euclid(TAU);
        Some(((rel / step).floor() as usize).min(n - 1))
    }

    pub fn tick(&mut self, dt: f32) -> (bool, bool) {
        let dt = dt.clamp(0.0, 0.05);
        let mut played_tick = false;
        let mut just_settled = false;

        if self.spinning {
            let n = self.pool_ids.len().max(1);
            let step = TAU / n as f32;
            self.angle = (self.angle + self.angular_vel * dt).rem_euclid(TAU);
            // Smooth exponential + coulomb drag so final ticks feel crisp & dramatic.
            self.angular_vel *= (-1.05 * dt).exp();
            self.angular_vel = (self.angular_vel - 0.65 * dt).max(0.0);

            let peg_idx = (self.angle / step).floor() as i32;
            if self.last_peg_idx != -1 && peg_idx != self.last_peg_idx {
                let kick = (self.angular_vel * 0.85).clamp(2.5, 11.0);
                self.peg_vel -= kick;
                played_tick = true;
            }
            self.last_peg_idx = peg_idx;

            if self.angular_vel <= 0.14 {
                self.angular_vel = 0.0;
                self.spinning = false;
                if let Some(wi) = self.slice_under_pointer() {
                    self.winner_id = self.pool_ids.get(wi).cloned();
                }
                just_settled = self.winner_id.is_some();
                if just_settled {
                    for i in 0..24 {
                        let a = (i as f32 / 24.0) * TAU + self.next_rand() * 0.25;
                        let spd = 65.0 + self.next_rand() * 140.0;
                        let life = 0.75 + self.next_rand() * 0.45;
                        self.sparks.push(Spark {
                            pos: Vec2::ZERO,
                            vel: Vec2::new(a.cos() * spd, a.sin() * spd),
                            life,
                            color: if i % 2 == 0 {
                                [250, 212, 108]
                            } else {
                                [108, 224, 255]
                            },
                        });
                    }
                }
            }
        }

        // Spring-damper physics for the mechanical top pointer clapper
        let spring_k = 140.0;
        let damp = 14.0;
        let acc = -spring_k * self.peg_angle - damp * self.peg_vel;
        self.peg_vel += acc * dt;
        self.peg_angle = (self.peg_angle + self.peg_vel * dt).clamp(-0.62, 0.22);
        if !self.spinning && self.peg_angle.abs() < 0.002 && self.peg_vel.abs() < 0.01 {
            self.peg_angle = 0.0;
            self.peg_vel = 0.0;
        }

        // Update celebratory sparks
        for s in &mut self.sparks {
            s.pos += s.vel * dt;
            s.vel *= (-2.6 * dt).exp();
            s.life -= dt;
        }
        self.sparks.retain(|s| s.life > 0.0);

        (played_tick, just_settled)
    }
}

pub fn filter_wheel_pool<'a>(
    games: &'a [GameEntry],
    mood: RouletteMood,
    source_filter: Option<GameSource>,
    info_cache: &GameInfoCache,
    play_next_queue: &[String],
) -> Vec<&'a GameEntry> {
    let now = crate::storage::now_epoch();
    games
        .iter()
        .filter(|g| g.installed && !g.hidden)
        .filter(|g| source_filter.is_none_or(|s| g.source == s))
        .filter(|g| match mood {
            RouletteMood::Any => true,
            RouletteMood::Favorites => g.favorite,
            RouletteMood::UnplayedBacklog => g.playtime_secs == 0 && g.last_played_epoch == 0,
            RouletteMood::QuickSession => {
                let hltb_ok = info_cache
                    .get(&g.id)
                    .and_then(|c| c.time_to_beat.as_ref())
                    .is_some_and(|t| t.main_hours > 0 && t.main_hours <= 10);
                let tag_ok = g.tags.iter().any(|t| {
                    let l = t.to_ascii_lowercase();
                    l.contains("indie")
                        || l.contains("roguelike")
                        || l.contains("roguelite")
                        || l.contains("arcade")
                        || l.contains("puzzle")
                        || l.contains("short")
                });
                let size_ok = g.size_bytes > 0 && g.size_bytes <= 8 * 1024 * 1024 * 1024;
                hltb_ok || tag_ok || size_ok
            }
            RouletteMood::StoryDeep => {
                let hltb_ok = info_cache
                    .get(&g.id)
                    .and_then(|c| c.time_to_beat.as_ref())
                    .is_some_and(|t| t.main_hours >= 15);
                let tag_ok = g.tags.iter().any(|t| {
                    let l = t.to_ascii_lowercase();
                    l.contains("rpg") || l.contains("story") || l.contains("open world")
                });
                hltb_ok || tag_ok || g.size_bytes >= 25 * 1024 * 1024 * 1024
            }
            RouletteMood::BigDownloads => {
                let old = g.last_played_epoch == 0
                    || now.saturating_sub(g.last_played_epoch) > 45 * 86400;
                old && g.size_bytes >= 20 * 1024 * 1024 * 1024
            }
            RouletteMood::PlayNext => play_next_queue.iter().any(|id| id == &g.id),
        })
        .collect()
}

pub enum WheelRouletteAction {
    None,
    Launch(String),
    Inspect(String),
    Sound(UiSound),
}

fn draw_wedge(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    a0: f32,
    a1: f32,
    color: Color32,
) {
    let steps = 14usize;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = a0 + (a1 - a0) * t;
        mesh.colored_vertex(
            Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius),
            color,
        );
    }
    for i in 1..=steps {
        mesh.add_triangle(0, i as u32, (i + 1) as u32);
    }
    painter.add(Shape::mesh(mesh));
}

#[allow(clippy::too_many_arguments)]
pub fn render_wheel_roulette_modal(
    ctx: &egui::Context,
    state: &mut WheelRouletteState,
    games: &[GameEntry],
    info_cache: &GameInfoCache,
    play_next_queue: &[String],
    theme: &ThemeConfig,
    art: &mut ArtManager,
    blender: &mut BlenderAssets,
    dt: f32,
) -> WheelRouletteAction {
    let mut action = WheelRouletteAction::None;
    if !state.open {
        return action;
    }

    if state.pool_ids.is_empty() {
        state.refresh_pool(games, info_cache, play_next_queue);
    }

    let (tick_snd, win_snd) = state.tick(dt);
    if win_snd {
        action = WheelRouletteAction::Sound(UiSound::WheelWin);
    } else if tick_snd {
        action = WheelRouletteAction::Sound(UiSound::WheelTick);
    }
    if state.spinning || !state.sparks.is_empty() || state.peg_angle.abs() > 0.002 {
        ctx.request_repaint();
    }

    // Spacebar spins when modal is open
    if !state.spinning
        && ctx.input(|i| i.key_pressed(Key::Space))
        && !ctx.egui_wants_keyboard_input()
    {
        state.start_spin(None);
        action = WheelRouletteAction::Sound(UiSound::Filter);
    }

    let mut close_now = false;
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("roulette_wheel_backdrop"))
        .fixed_pos(screen.min)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let resp = ui.allocate_rect(screen, egui::Sense::click());
            ui.painter()
                .rect_filled(screen, CornerRadius::ZERO, rgba([4, 6, 10], 0.72));
            if resp.clicked() && !state.spinning {
                close_now = true;
            }
        });

    let modal_w = (screen.width() - 60.0).clamp(560.0, 860.0);
    egui::Window::new("roulette_wheel_modal")
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(modal_w, 510.0))
        .frame(
            egui::Frame::new()
                .fill(rgba(theme.surface, 0.96))
                .stroke(Stroke::new(
                    1.2,
                    rgba(theme.accent, 0.55),
                ))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::same(20)),
        )
        .show(ctx, |ui| {
            // Header
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("GAME ROULETTE")
                            .font(mono_font(9.5))
                            .color(rgb(theme.accent)),
                    );
                    ui.label(
                        RichText::new("Spin the Wheel")
                            .font(semi_font(20.0))
                            .color(rgb(theme.text)),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close (Esc)").clicked() {
                        close_now = true;
                    }
                    if ui
                        .small_button("Reshuffle Pool")
                        .on_hover_text("Pick a fresh set of up to 12 games")
                        .clicked()
                        && !state.spinning
                    {
                        state.refresh_pool(games, info_cache, play_next_queue);
                    }
                });
            });
            ui.add_space(6.0);

            // Mood & source filters
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                for m in RouletteMood::ALL {
                    let active = state.mood == *m;
                    if ui
                        .add_enabled(
                            !state.spinning,
                            egui::Button::new(
                                RichText::new(m.label())
                                    .font(semi_font(10.6))
                                    .color(rgb(if active { theme.bg } else { theme.text })),
                            )
                            .fill(if active {
                                rgb(theme.accent)
                            } else {
                                rgba(theme.surface_elevated, 0.55)
                            })
                            .corner_radius(CornerRadius::same(7)),
                        )
                        .clicked()
                        && state.mood != *m
                    {
                        state.mood = *m;
                        state.vetoed_ids.clear();
                        state.refresh_pool(games, info_cache, play_next_queue);
                        action = WheelRouletteAction::Sound(UiSound::Filter);
                    }
                }
                let src_lbl = state
                    .source_filter
                    .map(|s| s.label())
                    .unwrap_or("All Sources");
                egui::ComboBox::from_id_salt("wheel_source_filter")
                    .selected_text(src_lbl)
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(state.source_filter.is_none(), "All Sources")
                            .clicked()
                            && !state.spinning
                        {
                            state.source_filter = None;
                            state.refresh_pool(games, info_cache, play_next_queue);
                        }
                        for &src in GameSource::ALL {
                            if ui
                                .selectable_label(state.source_filter == Some(src), src.label())
                                .clicked()
                                && !state.spinning
                            {
                                state.source_filter = Some(src);
                                state.refresh_pool(games, info_cache, play_next_queue);
                            }
                        }
                    });
            });
            ui.add_space(10.0);

            // Split layout: Wheel left, Winner showcase right
            ui.horizontal(|ui| {
                let wheel_diam = 368.0;
                let (wrect, wresp) =
                    ui.allocate_exact_size(Vec2::splat(wheel_diam), egui::Sense::click_and_drag());
                let center = wrect.center();
                let wedge_r = wheel_diam * 0.405;
                let p = ui.painter();

                // Drag-to-flick spin
                if wresp.dragged() && !state.spinning {
                    if let Some(pos) = wresp.interact_pointer_pos() {
                        let a = (pos.y - center.y).atan2(pos.x - center.x);
                        if let Some(prev) = state.drag_prev_angle {
                            let mut delta = a - prev;
                            while delta > PI {
                                delta -= TAU;
                            }
                            while delta < -PI {
                                delta += TAU;
                            }
                            state.angle = (state.angle + delta).rem_euclid(TAU);
                        }
                        state.drag_prev_angle = Some(a);
                    }
                } else if wresp.drag_stopped() {
                    if let Some(pos) = wresp.interact_pointer_pos() {
                        let v = wresp.drag_motion();
                        let rad = pos - center;
                        let cross = rad.x * v.y - rad.y * v.x;
                        let angular_kick = (cross / (rad.length_sq().max(2500.0)) * 38.0).abs();
                        if angular_kick > 3.5 {
                            state.start_spin(Some(angular_kick));
                            action = WheelRouletteAction::Sound(UiSound::Filter);
                        }
                    }
                    state.drag_prev_angle = None;
                } else if wresp.clicked() && !state.spinning {
                    state.start_spin(None);
                    action = WheelRouletteAction::Sound(UiSound::Filter);
                }
                if wresp.hovered() && !state.spinning {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                // 1. Dark recessed wheel well behind wedges
                p.circle_filled(center, wedge_r + 6.0, rgb(mix_rgb(theme.bg, [0, 0, 0], 0.4)));

                // 2. Colored alternating game wedges rotated by `state.angle`
                let n = state.pool_ids.len();
                let palette = [
                    mix_rgb(theme.surface_elevated, theme.accent, 0.34),
                    mix_rgb(theme.surface, theme.accent_secondary, 0.30),
                    mix_rgb(theme.bg, theme.accent, 0.22),
                    mix_rgb(theme.surface_elevated, [238, 176, 86], 0.24),
                ];
                if n > 0 {
                    let step = TAU / n as f32;
                    let winner_idx = state.winner_id.as_ref().and_then(|wid| {
                        state.pool_ids.iter().position(|id| id == wid)
                    });
                    for (i, gid) in state.pool_ids.iter().enumerate() {
                        let a0 = state.angle - FRAC_PI_2 + i as f32 * step;
                        let a1 = a0 + step;
                        let base_col = palette[i % palette.len()];
                        let col = if winner_idx == Some(i) && !state.spinning {
                            rgb(mix_rgb(base_col, theme.accent, 0.65))
                        } else {
                            rgb(base_col)
                        };
                        draw_wedge(p, center, wedge_r, a0, a1, col);
                        // Crisp divider spoke
                        p.line_segment(
                            [
                                center,
                                Pos2::new(
                                    center.x + a0.cos() * wedge_r,
                                    center.y + a0.sin() * wedge_r,
                                ),
                            ],
                            Stroke::new(1.2, rgba(theme.bg, 0.65)),
                        );
                        // Radial clipped game title along wedge centerline
                        if let Some(g) = games.iter().find(|g| &g.id == gid) {
                            let mid = (a0 + a1) * 0.5;
                            let text_r = wedge_r * 0.63;
                            let tpos = Pos2::new(
                                center.x + mid.cos() * text_r,
                                center.y + mid.sin() * text_r,
                            );
                            let short: String = if g.title.chars().count() > 14 {
                                format!(
                                    "{}..",
                                    g.title.chars().take(12).collect::<String>().trim_end()
                                )
                            } else {
                                g.title.clone()
                            };
                            p.text(
                                tpos,
                                Align2::CENTER_CENTER,
                                short,
                                semi_font(if n <= 8 { 10.0 } else { 8.6 }),
                                rgba(theme.text, 0.96),
                            );
                        }
                    }
                } else {
                    p.text(
                        center,
                        Align2::CENTER_CENTER,
                        "No matching games\nin this filter",
                        semi_font(13.0),
                        rgb(theme.text_muted),
                    );
                }

                // 3. Blender 3D layered metallic bezel, rotating pegs ring, glass sheen, hub & spring pointer
                if let Some(rotor) = blender.get(ctx, BlenderSprite::WheelRotorRing) {
                    draw_rotated_sprite(
                        p,
                        rotor,
                        center,
                        Vec2::splat(wheel_diam),
                        state.angle,
                        [0.5, 0.5],
                        Color32::WHITE,
                    );
                }
                if let Some(bezel) = blender.get(ctx, BlenderSprite::WheelBezel) {
                    draw_sprite_rect(p, bezel, wrect, Color32::WHITE);
                }
                if let Some(sheen) = blender.get(ctx, BlenderSprite::WheelSheen) {
                    draw_sprite_rect(
                        p,
                        sheen,
                        wrect,
                        Color32::from_rgba_unmultiplied(255, 255, 255, 130),
                    );
                }
                if let Some(hub) = blender.get(ctx, BlenderSprite::WheelHub) {
                    let hub_sz = wheel_diam * 0.24;
                    draw_sprite_rect(
                        p,
                        hub,
                        Rect::from_center_size(center, Vec2::splat(hub_sz)),
                        Color32::WHITE,
                    );
                }
                if let Some(pointer) = blender.get(ctx, BlenderSprite::WheelPointer) {
                    let pin_pos = Pos2::new(center.x, wrect.top() + wheel_diam * 0.045);
                    let ptr_size = Vec2::new(wheel_diam * 0.14, wheel_diam * 0.21);
                    draw_rotated_sprite(
                        p,
                        pointer,
                        pin_pos,
                        ptr_size,
                        state.peg_angle,
                        [0.5, 0.22],
                        Color32::WHITE,
                    );
                } else {
                    // Minimal fallback triangle pointer if sprite decode fails
                    let tip = Pos2::new(center.x, wrect.top() + 34.0);
                    p.add(Shape::convex_polygon(
                        vec![
                            tip,
                            Pos2::new(center.x - 10.0, wrect.top() + 6.0),
                            Pos2::new(center.x + 10.0, wrect.top() + 6.0),
                        ],
                        rgb(theme.accent),
                        Stroke::new(1.0, rgb(theme.bg)),
                    ));
                }

                // Celebratory sparks on settle
                for s in &state.sparks {
                    let a = (s.life / 1.1).clamp(0.0, 1.0);
                    p.circle_filled(center + s.pos, 3.0 * a + 1.0, rgba(s.color, a));
                }

                ui.add_space(18.0);

                // Right column: Controls + Winner card
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width()).max(210.0));
                    let spin_btn = egui::Button::new(
                        RichText::new(if state.spinning {
                            "Spinning..."
                        } else {
                            "SPIN WHEEL (Space)"
                        })
                        .font(semi_font(13.5))
                        .color(rgb(theme.bg)),
                    )
                    .fill(rgb(theme.accent))
                    .corner_radius(CornerRadius::same(10))
                    .min_size(Vec2::new(ui.available_width(), 40.0));
                    if ui
                        .add_enabled(!state.spinning && !state.pool_ids.is_empty(), spin_btn)
                        .clicked()
                    {
                        state.start_spin(None);
                        action = WheelRouletteAction::Sound(UiSound::Filter);
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "Showing {} games in wheel{}",
                            state.pool_ids.len(),
                            if state.vetoed_ids.is_empty() {
                                String::new()
                            } else {
                                format!(" ({} vetoed)", state.vetoed_ids.len())
                            }
                        ))
                        .font(mono_font(8.8))
                        .color(rgb(theme.text_muted)),
                    );
                    ui.add_space(12.0);

                    // Winner card
                    let winner = state
                        .winner_id
                        .as_ref()
                        .and_then(|id| games.iter().find(|g| &g.id == id));
                    egui::Frame::new()
                        .fill(rgba(theme.bg, 0.55))
                        .stroke(Stroke::new(
                            1.0,
                            if winner.is_some() {
                                rgba(theme.accent, 0.65)
                            } else {
                                rgba(theme.border, theme.border_opacity * 0.4)
                            },
                        ))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if let Some(g) = winner {
                                ui.label(
                                    RichText::new("TONIGHT'S PICK")
                                        .font(mono_font(8.8))
                                        .color(rgb(theme.accent)),
                                );
                                ui.add_space(6.0);
                                let cover_w = 104.0;
                                let cover_h = 148.0;
                                ui.horizontal(|ui| {
                                    if let Some((tex, _)) = art.get_cover(g) {
                                        ui.add(
                                            egui::Image::from_texture(tex)
                                                .fit_to_exact_size(Vec2::new(cover_w, cover_h))
                                                .corner_radius(CornerRadius::same(8)),
                                        );
                                    } else {
                                        let (r, _) = ui.allocate_exact_size(
                                            Vec2::new(cover_w, cover_h),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            r,
                                            CornerRadius::same(8),
                                            rgb(theme.surface_elevated),
                                        );
                                    }
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&g.title)
                                                    .font(semi_font(15.5))
                                                    .color(rgb(theme.text)),
                                            )
                                            .wrap(),
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "{} · {}",
                                                g.source.label(),
                                                g.format_size()
                                            ))
                                            .font(mono_font(8.8))
                                            .color(rgb(theme.text_muted)),
                                        );
                                        ui.label(
                                            RichText::new(g.format_playtime())
                                                .font(body_font(10.5))
                                                .color(rgb(theme.text_muted)),
                                        );
                                    });
                                });
                                ui.add_space(12.0);
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Launch Now")
                                                    .font(semi_font(11.8))
                                                    .color(rgb(theme.bg)),
                                            )
                                            .fill(rgb(theme.accent))
                                            .corner_radius(CornerRadius::same(8)),
                                        )
                                        .clicked()
                                    {
                                        action = WheelRouletteAction::Launch(g.id.clone());
                                        close_now = true;
                                    }
                                    if ui.button("Details").clicked() {
                                        action = WheelRouletteAction::Inspect(g.id.clone());
                                        close_now = true;
                                    }
                                    if ui.button("Veto & Re-Spin").clicked() {
                                        state.vetoed_ids.insert(g.id.clone());
                                        state.refresh_pool(games, info_cache, play_next_queue);
                                        state.start_spin(None);
                                        action = WheelRouletteAction::Sound(UiSound::Filter);
                                    }
                                });
                            } else {
                                ui.label(
                                    RichText::new(if state.spinning {
                                        "Decelerating..."
                                    } else {
                                        "Click the wheel, drag-flick, or press Space to roll a game from this pool."
                                    })
                                    .font(body_font(11.5))
                                    .color(rgb(theme.text_muted)),
                                );
                            }
                        });
                });
            });
        });

    if close_now {
        state.open = false;
        state.spinning = false;
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_under_pointer_matches_settled_angle() {
        let mut st = WheelRouletteState {
            pool_ids: (0..8).map(|i| format!("g{i}")).collect(),
            angle: 0.0,
            ..Default::default()
        };
        assert_eq!(st.slice_under_pointer(), Some(0));
        // Rotating clockwise by 0.1 slice puts slice 7 under the top pointer; 1.1 puts slice 6.
        let step = TAU / 8.0;
        st.angle = step * 0.1;
        assert_eq!(st.slice_under_pointer(), Some(7));
        st.angle = step * 1.1;
        assert_eq!(st.slice_under_pointer(), Some(6));
    }
}
