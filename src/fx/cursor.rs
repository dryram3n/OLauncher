use crate::models::{CursorConfig, CursorShape, ThemeConfig};
use crate::theme::rgba;
use eframe::egui::{self, CursorIcon, LayerId, Order, Pos2, Stroke, Vec2};
use std::collections::VecDeque;

struct Ripple {
    pos: Pos2,
    age: f32,
}

struct TrailPoint {
    pos: Pos2,
    age: f32,
}

pub struct CustomCursor {
    smoothed: Option<Pos2>,
    trail: VecDeque<TrailPoint>,
    ripples: Vec<Ripple>,
    hover_factor: f32,
    press_factor: f32,
    sample_accum: f32,
}

impl CustomCursor {
    pub fn new() -> Self {
        Self {
            smoothed: None,
            trail: VecDeque::new(),
            ripples: Vec::new(),
            hover_factor: 0.0,
            press_factor: 0.0,
            sample_accum: 0.0,
        }
    }

    pub fn update_and_paint(
        &mut self,
        ctx: &egui::Context,
        dt: f32,
        time: f32,
        cfg: &CursorConfig,
        theme: &ThemeConfig,
    ) {
        if cfg.shape == CursorShape::System {
            self.smoothed = None;
            self.trail.clear();
            self.ripples.clear();
            return;
        }

        let cur_icon = ctx.output(|o| o.cursor_icon);
        // Keep native OS cursor visible over text inputs and resize edges for usability
        if matches!(
            cur_icon,
            CursorIcon::Text
                | CursorIcon::ResizeHorizontal
                | CursorIcon::ResizeVertical
                | CursorIcon::ResizeNeSw
                | CursorIcon::ResizeNwSe
        ) {
            self.smoothed = None;
            self.trail.clear();
            return;
        }
        let hovering_interactive = matches!(
            cur_icon,
            CursorIcon::PointingHand | CursorIcon::Grab | CursorIcon::Grabbing
        );
        let (pointer_pos, primary_down, primary_pressed, focused) = ctx.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.focused,
            )
        });

        if !focused {
            self.smoothed = None;
            self.trail.clear();
            self.ripples.clear();
            return;
        }

        let Some(target) = pointer_pos else {
            self.smoothed = None;
            self.trail.clear();
            return;
        };

        let dt = dt.clamp(0.0, 0.05);

        // Hide the OS cursor inside the app viewport when a custom cursor is active
        ctx.set_cursor_icon(CursorIcon::None);

        let alpha_smooth =
            1.0 - (-dt * (18.0 + (1.0 - cfg.smoothness.clamp(0.0, 0.92)) * 42.0)).exp();
        let pos = match self.smoothed {
            Some(prev) => Pos2::new(
                prev.x + (target.x - prev.x) * alpha_smooth,
                prev.y + (target.y - prev.y) * alpha_smooth,
            ),
            None => target,
        };
        self.smoothed = Some(pos);

        // Time-based trail sampling keeps visual length identical at 30, 60, and 125+ FPS
        let max_age = (cfg.trail_length.clamp(2, 40) as f32 * 0.014).clamp(0.06, 0.55);
        for tp in &mut self.trail {
            tp.age += dt;
        }
        self.trail.retain(|tp| tp.age < max_age);
        if cfg.trail_enabled && cfg.trail_length > 0 {
            self.sample_accum += dt;
            let moved = self
                .trail
                .back()
                .is_none_or(|last| last.pos.distance_sq(pos) > 2.0);
            if self.sample_accum >= 0.008 && moved {
                self.sample_accum = 0.0;
                self.trail.push_back(TrailPoint { pos, age: 0.0 });
                let cap = cfg.trail_length.clamp(2, 40) * 2;
                while self.trail.len() > cap {
                    self.trail.pop_front();
                }
            }
        } else {
            self.trail.clear();
        }

        if cfg.click_ripple && primary_pressed {
            self.ripples.push(Ripple { pos, age: 0.0 });
        }
        self.ripples.retain_mut(|r| {
            r.age += dt;
            r.age < 0.48
        });

        let target_hover = if cfg.hover_morph && hovering_interactive {
            1.0
        } else {
            0.0
        };
        let target_press = if primary_down { 1.0 } else { 0.0 };
        self.hover_factor += (target_hover - self.hover_factor) * (dt * 16.0).min(1.0);
        self.press_factor += (target_press - self.press_factor) * (dt * 24.0).min(1.0);

        let painter = ctx.layer_painter(LayerId::new(
            Order::Foreground,
            egui::Id::unique("olauncher_custom_cursor"),
        ));

        let color_rgb = if cfg.use_theme_accent {
            theme.accent
        } else {
            cfg.custom_color
        };
        let op = cfg.opacity.clamp(0.2, 1.0);
        let scale =
            cfg.size.clamp(0.5, 2.2) * (1.0 + self.hover_factor * 0.28 - self.press_factor * 0.16);

        // Trail ribbon weighted by point freshness
        if self.trail.len() >= 2 {
            for i in 1..self.trail.len() {
                let a = &self.trail[i - 1];
                let b = &self.trail[i];
                let frac = (1.0 - b.age / max_age).clamp(0.0, 1.0);
                let w = (frac * 3.6 * cfg.size).max(0.6);
                painter.line_segment(
                    [a.pos, b.pos],
                    Stroke::new(w, rgba(color_rgb, frac * frac * 0.42 * op)),
                );
            }
        }

        // Click ripples
        for r in &self.ripples {
            let t = (r.age / 0.48).clamp(0.0, 1.0);
            let rad = (6.0 + t * 34.0) * cfg.size;
            painter.circle_stroke(
                r.pos,
                rad,
                Stroke::new(
                    (2.2 * (1.0 - t)).max(0.5),
                    rgba(color_rgb, (1.0 - t) * 0.72 * op),
                ),
            );
        }

        // Soft outer glow
        if cfg.glow_enabled {
            painter.circle_filled(pos, 18.0 * scale, rgba(color_rgb, 0.08 * op));
            painter.circle_filled(pos, 9.5 * scale, rgba(color_rgb, 0.16 * op));
        }

        match cfg.shape {
            CursorShape::Dot => {
                painter.circle_filled(pos, 4.8 * scale, rgba(color_rgb, op));
                painter.circle_filled(pos, 2.0 * scale, rgba(theme.text, op));
                if self.hover_factor > 0.05 {
                    painter.circle_stroke(
                        pos,
                        (10.0 + self.hover_factor * 4.0) * scale,
                        Stroke::new(1.3, rgba(color_rgb, self.hover_factor * 0.72 * op)),
                    );
                }
            }
            CursorShape::Ring => {
                let rad = 9.5 * scale;
                painter.circle_stroke(pos, rad, Stroke::new(1.6, rgba(color_rgb, 0.9 * op)));
                painter.circle_filled(pos, 2.4 * scale, rgba(theme.text, op));
                let ang = time * 2.2 + self.hover_factor * 1.4;
                let orb = pos + Vec2::new(ang.cos(), ang.sin()) * rad;
                painter.circle_filled(orb, 1.8 * scale, rgba(theme.accent_secondary, 0.9 * op));
            }
            CursorShape::Reticle => {
                let inner = (4.5 + self.hover_factor * 2.5) * scale;
                let outer = (12.0 + self.hover_factor * 4.0) * scale;
                let rot = self.hover_factor * 0.785;
                for i in 0..4 {
                    let a = rot + i as f32 * std::f32::consts::FRAC_PI_2;
                    let dir = Vec2::new(a.cos(), a.sin());
                    painter.line_segment(
                        [pos + dir * inner, pos + dir * outer],
                        Stroke::new(1.7, rgba(color_rgb, op)),
                    );
                }
                painter.circle_filled(pos, 1.8 * scale, rgba(theme.text, op));
            }
            CursorShape::Blade => {
                // Split concave chevron into two convex triangles + clean outline stroke
                let tip = pos;
                let left_wing = pos + Vec2::new(1.5, 17.0) * scale;
                let notch = pos + Vec2::new(6.2, 12.2) * scale;
                let right_wing = pos + Vec2::new(13.5, 11.4) * scale;
                let fill = rgba(theme.bg, 0.85 * op);
                let stroke = Stroke::new(1.6, rgba(color_rgb, op));
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, left_wing, notch],
                    fill,
                    Stroke::NONE,
                ));
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, notch, right_wing],
                    fill,
                    Stroke::NONE,
                ));
                painter.add(egui::Shape::closed_line(
                    vec![tip, left_wing, notch, right_wing],
                    stroke,
                ));
                painter.circle_filled(pos, 1.6 * scale, rgba(color_rgb, op));
            }
            CursorShape::Diamond => {
                let r = 8.5 * scale;
                let rot = (time * 0.8 + self.hover_factor * 0.785).sin() * 0.15
                    + self.hover_factor * 0.785;
                let mut pts = Vec::with_capacity(4);
                for i in 0..4 {
                    let a = rot + i as f32 * std::f32::consts::FRAC_PI_2;
                    pts.push(pos + Vec2::new(a.cos(), a.sin()) * r);
                }
                painter.add(egui::Shape::closed_line(
                    pts,
                    Stroke::new(1.6, rgba(color_rgb, op)),
                ));
                painter.circle_filled(pos, 2.2 * scale, rgba(theme.text, op));
            }
            CursorShape::CrosshairNova => {
                let r_in = 4.0 * scale;
                let r_out = (13.0 + self.hover_factor * 4.0) * scale;
                let rot = time * 0.9;
                for i in 0..4 {
                    let a = rot + i as f32 * std::f32::consts::FRAC_PI_2;
                    let d = Vec2::new(a.cos(), a.sin());
                    painter.line_segment(
                        [pos + d * r_in, pos + d * r_out],
                        Stroke::new(1.5, rgba(color_rgb, op)),
                    );
                }
                painter.circle_stroke(
                    pos,
                    8.5 * scale,
                    Stroke::new(1.0, rgba(theme.accent_secondary, 0.55 * op)),
                );
                painter.circle_filled(pos, 2.0 * scale, rgba(theme.text, op));
            }
            CursorShape::Hexagon => {
                let r = (10.0 + self.hover_factor * 3.0) * scale;
                let rot = time * 0.45 + self.hover_factor * 0.52;
                let pts: Vec<Pos2> = (0..6)
                    .map(|i| {
                        let a = rot + i as f32 * std::f32::consts::TAU / 6.0;
                        pos + Vec2::new(a.cos(), a.sin()) * r
                    })
                    .collect();
                painter.add(egui::Shape::closed_line(
                    pts,
                    Stroke::new(1.6, rgba(color_rgb, op)),
                ));
                painter.circle_filled(pos, 2.0 * scale, rgba(theme.accent_secondary, op));
            }
            CursorShape::Orb => {
                let r = (7.5 + self.hover_factor * 3.0) * scale;
                painter.circle_filled(pos, r, rgba(color_rgb, 0.28 * op));
                painter.circle_stroke(pos, r, Stroke::new(1.4, rgba(color_rgb, 0.92 * op)));
                painter.circle_filled(pos, 2.8 * scale, rgba(theme.text, op));
            }
            CursorShape::System => {}
        }
    }
}
