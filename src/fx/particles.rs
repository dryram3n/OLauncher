use crate::models::{EffectsConfig, ParticleStyle, ThemeConfig};
use crate::theme::{mix_rgb, rgba};
use eframe::egui::{self, Pos2, Rect, Stroke};

#[derive(Clone, Copy)]
struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    phase: f32,
    tint_mix: f32,
}

pub struct ParticleSystem {
    particles: Vec<Particle>,
    seed: u64,
    last_style: ParticleStyle,
}

impl ParticleSystem {
    pub fn new() -> Self {
        Self {
            particles: Vec::new(),
            seed: 0x9e37_79b9_7f4a_7c15,
            last_style: ParticleStyle::Off,
        }
    }

    fn next_f32(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        ((x >> 40) as f32) / ((1u64 << 24) as f32)
    }

    fn spawn(&mut self, style: ParticleStyle, scatter_y: bool) -> Particle {
        let x = self.next_f32();
        let y = if scatter_y {
            self.next_f32()
        } else {
            match style {
                ParticleStyle::Embers => 1.04,
                ParticleStyle::Rain => -0.04,
                _ => self.next_f32(),
            }
        };
        let (vx, vy, size) = match style {
            ParticleStyle::Dust => (
                (self.next_f32() - 0.5) * 0.012,
                -0.004 - self.next_f32() * 0.010,
                1.0 + self.next_f32() * 2.0,
            ),
            ParticleStyle::Embers => (
                (self.next_f32() - 0.5) * 0.024,
                -0.030 - self.next_f32() * 0.045,
                1.4 + self.next_f32() * 2.4,
            ),
            ParticleStyle::Stars => (
                -0.002 - self.next_f32() * 0.004,
                (self.next_f32() - 0.5) * 0.002,
                0.8 + self.next_f32() * 1.9,
            ),
            ParticleStyle::Fireflies => (
                (self.next_f32() - 0.5) * 0.018,
                (self.next_f32() - 0.5) * 0.018,
                1.8 + self.next_f32() * 2.6,
            ),
            ParticleStyle::Rain => (
                0.0,
                0.24 + self.next_f32() * 0.34,
                8.0 + self.next_f32() * 16.0,
            ),
            ParticleStyle::Snow => (
                (self.next_f32() - 0.5) * 0.015,
                0.018 + self.next_f32() * 0.028,
                1.2 + self.next_f32() * 2.4,
            ),
            ParticleStyle::Sparks => (
                (self.next_f32() - 0.5) * 0.06,
                -0.055 - self.next_f32() * 0.09,
                1.0 + self.next_f32() * 1.6,
            ),
            ParticleStyle::Orbs => (
                (self.next_f32() - 0.5) * 0.010,
                -0.008 - self.next_f32() * 0.010,
                6.0 + self.next_f32() * 14.0,
            ),
            ParticleStyle::Off => (0.0, 0.0, 0.0),
        };
        Particle {
            x,
            y,
            vx,
            vy,
            size,
            phase: self.next_f32() * std::f32::consts::TAU,
            tint_mix: self.next_f32(),
        }
    }

    pub fn update_and_paint(
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        dt: f32,
        time: f32,
        theme: &ThemeConfig,
        effects: &EffectsConfig,
    ) {
        if effects.particle_style == ParticleStyle::Off || effects.particle_density <= 0.01 {
            self.particles.clear();
            self.last_style = ParticleStyle::Off;
            return;
        }

        let target = ((effects.particle_density.clamp(0.0, 1.0)) * 96.0).round() as usize;
        if self.last_style != effects.particle_style {
            self.particles.clear();
            self.last_style = effects.particle_style;
        }
        while self.particles.len() < target {
            let p = self.spawn(effects.particle_style, true);
            self.particles.push(p);
        }
        if self.particles.len() > target {
            self.particles.truncate(target);
        }

        let speed = effects.particle_speed.clamp(0.05, 3.0);
        let style = effects.particle_style;
        let clamped_dt = dt.clamp(0.0, 0.08);

        for i in 0..self.particles.len() {
            let mut p = self.particles[i];
            p.x += p.vx * clamped_dt * speed;
            p.y += p.vy * clamped_dt * speed;
            if style == ParticleStyle::Fireflies {
                p.x += (time * 0.9 + p.phase).sin() * 0.008 * clamped_dt * speed;
                p.y += (time * 0.7 + p.phase * 1.4).cos() * 0.008 * clamped_dt * speed;
            }
            if p.x < -0.05 || p.x > 1.05 || p.y < -0.06 || p.y > 1.06 {
                p = self.spawn(style, false);
            }
            self.particles[i] = p;

            let sx = rect.left() + p.x * rect.width();
            let sy = rect.top() + p.y * rect.height();
            let pos = Pos2::new(sx, sy);

            let twinkle = 0.55 + 0.45 * (time * 2.1 + p.phase).sin();
            let base_rgb = mix_rgb(theme.accent, theme.accent_secondary, p.tint_mix);

            match style {
                ParticleStyle::Rain => {
                    let tail = Pos2::new(sx, sy - p.size);
                    painter.line_segment(
                        [tail, pos],
                        Stroke::new(1.0, rgba(base_rgb, 0.22 * twinkle)),
                    );
                }
                ParticleStyle::Embers => {
                    let ember_col = mix_rgb(theme.accent, [255, 192, 92], p.tint_mix * 0.7);
                    painter.circle_filled(pos, p.size * 2.1, rgba(ember_col, 0.08 * twinkle));
                    painter.circle_filled(pos, p.size, rgba(ember_col, 0.45 * twinkle));
                }
                ParticleStyle::Fireflies => {
                    painter.circle_filled(pos, p.size * 3.0, rgba(base_rgb, 0.07 * twinkle));
                    painter.circle_filled(pos, p.size, rgba(base_rgb, 0.52 * twinkle));
                }
                ParticleStyle::Stars => {
                    let col = mix_rgb(theme.text, base_rgb, p.tint_mix * 0.5);
                    painter.circle_filled(pos, p.size, rgba(col, 0.35 * twinkle));
                }
                ParticleStyle::Dust => {
                    painter.circle_filled(pos, p.size, rgba(base_rgb, 0.18 * twinkle));
                }
                ParticleStyle::Snow => {
                    let drift = pos + egui::Vec2::new((time * 0.7 + p.phase).sin() * 4.0, 0.0);
                    painter.circle_filled(drift, p.size, rgba(theme.text, 0.30 * twinkle));
                }
                ParticleStyle::Sparks => {
                    let vel_px = egui::Vec2::new(p.vx * rect.width(), p.vy * rect.height()) * speed;
                    let len = vel_px.length().max(0.001);
                    let tail = pos - (vel_px / len) * (len * 0.14).clamp(6.0, 26.0);
                    painter.line_segment(
                        [tail, pos],
                        Stroke::new(1.2, rgba(base_rgb, 0.52 * twinkle)),
                    );
                    painter.circle_filled(pos, p.size, rgba(theme.text, 0.65 * twinkle));
                }
                ParticleStyle::Orbs => {
                    painter.circle_filled(pos, p.size, rgba(base_rgb, 0.055 * twinkle));
                    painter.circle_stroke(
                        pos,
                        p.size,
                        Stroke::new(0.8, rgba(base_rgb, 0.10 * twinkle)),
                    );
                }
                ParticleStyle::Off => {}
            }
        }
    }
}
