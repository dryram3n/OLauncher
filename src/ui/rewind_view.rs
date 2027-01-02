//! OLauncher Rewind: interactive year/all-time gaming recap powered by real session journal
//! data and library stats, featuring the Blender 3D brand emblem and PNG card export.

use crate::journal::SessionJournal;
use crate::models::{GameEntry, GameSource, ThemeConfig};
use crate::theme::{rgb, rgba};
use crate::ui::blender_assets::{BlenderAssets, BlenderSprite, draw_sprite_rect};
use crate::ui::components::{body_font, mono_font, semi_font};
use eframe::egui::{self, CornerRadius, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct RewindSummary {
    pub archetype: &'static str,
    pub archetype_blurb: &'static str,
    pub total_hours: f64,
    pub total_sessions: usize,
    pub games_played: usize,
    pub top_games: Vec<(String, f64)>,
    pub longest_session_mins: u64,
    pub longest_session_game: String,
    pub top_source: String,
    pub top_tag: String,
    pub source_breakdown: Vec<(GameSource, f64)>,
}

pub fn compute_rewind_summary(games: &[GameEntry], journal: &SessionJournal) -> RewindSummary {
    let mut by_source: HashMap<GameSource, f64> = HashMap::new();
    let mut by_tag: HashMap<String, f64> = HashMap::new();
    let mut top_games: Vec<(String, f64)> = Vec::new();
    let mut games_played = 0usize;
    let mut lib_hours = 0.0f64;

    for g in games {
        if g.hidden {
            continue;
        }
        let hrs = g.playtime_secs as f64 / 3600.0;
        if hrs > 0.0 {
            games_played += 1;
            lib_hours += hrs;
            *by_source.entry(g.source).or_default() += hrs;
            for t in &g.tags {
                let tn = t.trim();
                if !tn.is_empty() {
                    *by_tag.entry(tn.to_string()).or_default() += hrs;
                }
            }
            top_games.push((g.title.clone(), hrs));
        }
    }

    top_games.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    top_games.truncate(5);

    let mut source_breakdown: Vec<(GameSource, f64)> = by_source.into_iter().collect();
    source_breakdown.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let top_source = source_breakdown
        .first()
        .map(|(s, _)| s.label().to_string())
        .unwrap_or_else(|| "None yet".to_string());

    let top_tag = by_tag
        .into_iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(t, _)| t)
        .unwrap_or_else(|| "Untagged".to_string());

    let longest = journal.entries.iter().max_by_key(|e| e.duration_secs);
    let longest_session_mins = longest.map(|e| e.duration_secs / 60).unwrap_or(0);
    let longest_session_game = longest
        .map(|e| e.title.clone())
        .unwrap_or_else(|| "No logged session yet".to_string());

    let journal_hours = journal.total_hours();
    let total_hours = lib_hours.max(journal_hours);
    let total_sessions = journal.entries.len();

    let (archetype, archetype_blurb) = if games_played == 0 && total_sessions == 0 {
        (
            "Fresh Explorer",
            "Your legend has not started yet. Launch a game to unlock your archetype.",
        )
    } else if longest_session_mins >= 240 {
        (
            "Marathon Runner",
            "You settle in for deep, unbroken sessions when a world grabs you.",
        )
    } else if source_breakdown.len() >= 4 {
        (
            "Launcher Nomad",
            "You seamlessly bounce across storefronts, indie gems, and classics.",
        )
    } else if games_played >= 15 && total_hours / (games_played.max(1) as f64) < 8.0 {
        (
            "Genre Sampler",
            "You thrive on variety, tasting dozens of worlds instead of stalling on one.",
        )
    } else if let Some((_, top_h)) = top_games.first()
        && total_hours > 0.0
        && *top_h / total_hours >= 0.45
    {
        (
            "Single-Title Devotee",
            "One flagship obsession dominates your hours and mastery curve.",
        )
    } else {
        (
            "Curated Tactician",
            "Balanced sessions, intentional picks, and a well-kept backlog.",
        )
    };

    RewindSummary {
        archetype,
        archetype_blurb,
        total_hours,
        total_sessions,
        games_played,
        top_games,
        longest_session_mins,
        longest_session_game,
        top_source,
        top_tag,
        source_breakdown,
    }
}

pub enum RewindAction {
    None,
    ExportPng(RewindSummary),
}

pub fn render_rewind_view(
    ui: &mut Ui,
    games: &[GameEntry],
    journal: &SessionJournal,
    blender_assets: &mut BlenderAssets,
    theme: &ThemeConfig,
) -> RewindAction {
    let mut act = RewindAction::None;
    let summary = compute_rewind_summary(games, journal);
    let ctx = ui.ctx().clone();

    egui::Frame::new()
        .fill(rgba(theme.surface, 0.86))
        .stroke(Stroke::new(1.1, rgba(theme.accent, 0.48)))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(tex) = blender_assets.get(&ctx, BlenderSprite::BrandEmblem) {
                    let (er, _) = ui.allocate_exact_size(Vec2::splat(68.0), egui::Sense::hover());
                    draw_sprite_rect(ui.painter(), tex, er, egui::Color32::WHITE);
                }
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("OLAUNCHER REWIND")
                            .font(mono_font(10.5))
                            .color(rgb(theme.accent)),
                    );
                    ui.label(
                        RichText::new(summary.archetype)
                            .font(semi_font(22.0))
                            .color(rgb(theme.text)),
                    );
                    ui.label(
                        RichText::new(summary.archetype_blurb)
                            .font(body_font(12.0))
                            .color(rgb(theme.text_muted)),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button("Export Rewind Card (PNG)")
                        .on_hover_text("Save a shareable Rewind showcase PNG to Pictures")
                        .clicked()
                    {
                        act = RewindAction::ExportPng(summary.clone());
                    }
                });
            });
        });

    ui.add_space(12.0);
    ui.columns(4, |cols| {
        rewind_kpi(
            &mut cols[0],
            "TOTAL HOURS",
            &format!("{:.1}h", summary.total_hours),
            &format!("{} games played", summary.games_played),
            theme.accent,
            theme,
        );
        rewind_kpi(
            &mut cols[1],
            "LOGGED SESSIONS",
            &summary.total_sessions.to_string(),
            "Tracked in Journal",
            theme.accent_secondary,
            theme,
        );
        rewind_kpi(
            &mut cols[2],
            "LONGEST MARATHON",
            &if summary.longest_session_mins > 0 {
                format!("{}m", summary.longest_session_mins)
            } else {
                "-".to_string()
            },
            &summary.longest_session_game,
            [246, 198, 86],
            theme,
        );
        rewind_kpi(
            &mut cols[3],
            "TOP SOURCE / TAG",
            &summary.top_source,
            &format!("Tag: {}", summary.top_tag),
            [86, 236, 158],
            theme,
        );
    });

    ui.add_space(12.0);
    ui.columns(2, |cols| {
        egui::Frame::new()
            .fill(rgba(theme.surface_elevated, 0.56))
            .stroke(Stroke::new(1.0, rgba(theme.border, 0.42)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::same(14))
            .show(&mut cols[0], |ui| {
                ui.label(
                    RichText::new("TOP GAMES BY HOURS")
                        .font(mono_font(10.0))
                        .color(rgb(theme.accent)),
                );
                ui.add_space(8.0);
                if summary.top_games.is_empty() {
                    ui.label(
                        RichText::new("No playtime recorded yet. Play a game to populate your Rewind.")
                            .font(body_font(11.5))
                            .color(rgb(theme.text_muted)),
                    );
                } else {
                    let max_h = summary.top_games[0].1.max(0.1);
                    for (i, (title, hrs)) in summary.top_games.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("#{}", i + 1))
                                    .font(mono_font(10.5))
                                    .color(rgb(theme.accent)),
                            );
                            ui.label(
                                RichText::new(title)
                                    .font(semi_font(12.0))
                                    .color(rgb(theme.text)),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!("{hrs:.1}h"))
                                            .font(mono_font(10.5))
                                            .color(rgb(theme.text_muted)),
                                    );
                                },
                            );
                        });
                        let bar_w = ui.available_width();
                        let (r, _) =
                            ui.allocate_exact_size(Vec2::new(bar_w, 5.0), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(r, CornerRadius::same(3), rgba(theme.bg, 0.72));
                        let fw = (r.width() * (*hrs / max_h) as f32).max(4.0);
                        ui.painter().rect_filled(
                            Rect::from_min_size(r.min, Vec2::new(fw, 5.0)),
                            CornerRadius::same(3),
                            rgb(theme.accent),
                        );
                        ui.add_space(6.0);
                    }
                }
            });

        egui::Frame::new()
            .fill(rgba(theme.surface_elevated, 0.56))
            .stroke(Stroke::new(1.0, rgba(theme.border, 0.42)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::same(14))
            .show(&mut cols[1], |ui| {
                ui.label(
                    RichText::new("SOURCE BREAKDOWN")
                        .font(mono_font(10.0))
                        .color(rgb(theme.accent_secondary)),
                );
                ui.add_space(8.0);
                if summary.source_breakdown.is_empty() {
                    ui.label(
                        RichText::new("Launch games from Steam, Epic, GOG, emulators, or standalone folders.")
                            .font(body_font(11.5))
                            .color(rgb(theme.text_muted)),
                    );
                } else {
                    let total = summary.source_breakdown.iter().map(|(_, h)| *h).sum::<f64>().max(0.1);
                    for (src, hrs) in summary.source_breakdown.iter().take(6) {
                        let pct = (*hrs / total) * 100.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(src.label())
                                    .font(semi_font(11.8))
                                    .color(rgb(src.badge_rgb())),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!("{hrs:.1}h ({pct:.0}%)"))
                                            .font(mono_font(10.0))
                                            .color(rgb(theme.text_muted)),
                                    );
                                },
                            );
                        });
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 5.0),
                            egui::Sense::hover(),
                        );
                        ui.painter()
                            .rect_filled(r, CornerRadius::same(3), rgba(theme.bg, 0.72));
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                r.min,
                                Vec2::new((r.width() * (pct as f32 / 100.0)).max(3.0), 5.0),
                            ),
                            CornerRadius::same(3),
                            rgb(src.badge_rgb()),
                        );
                        ui.add_space(5.0);
                    }
                }
            });
    });

    act
}

fn rewind_kpi(
    ui: &mut Ui,
    label: &str,
    value: &str,
    sub: &str,
    accent: [u8; 3],
    theme: &ThemeConfig,
) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 82.0), egui::Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(12),
        rgba(theme.surface, 0.78),
        Stroke::new(1.0, rgba(accent, 0.36)),
        egui::StrokeKind::Inside,
    );
    let clip = ui.painter().with_clip_rect(rect.shrink(6.0));
    clip.text(
        Pos2::new(rect.left() + 12.0, rect.top() + 20.0),
        egui::Align2::LEFT_CENTER,
        label,
        mono_font(9.2),
        rgb(accent),
    );
    clip.text(
        Pos2::new(rect.left() + 12.0, rect.top() + 44.0),
        egui::Align2::LEFT_CENTER,
        value,
        semi_font(18.0),
        rgb(theme.text),
    );
    clip.text(
        Pos2::new(rect.left() + 12.0, rect.bottom() - 15.0),
        egui::Align2::LEFT_CENTER,
        sub,
        body_font(10.2),
        rgb(theme.text_muted),
    );
}

/// Export a clean, privacy-safe PNG Rewind showcase card (960x540) to the user's Pictures folder.
pub fn export_rewind_card_png(
    summary: &RewindSummary,
    username: &str,
    theme: &ThemeConfig,
) -> Result<PathBuf, String> {
    let out_dir = std::env::var("USERPROFILE")
        .map(|h| PathBuf::from(h).join("Pictures").join("OLauncher"))
        .unwrap_or_else(|_| PathBuf::from("."));
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Failed creating export folder: {e}"))?;
    let path = out_dir.join(format!("olauncher_rewind_{}.png", crate::storage::now_epoch()));

    let w = 960u32;
    let h = 540u32;
    let mut img = image::RgbaImage::new(w, h);
    let bg = theme.bg;
    let acc = theme.accent;
    let acc2 = theme.accent_secondary;
    for y in 0..h {
        let fy = y as f32 / h as f32;
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let glow = ((1.0 - ((fx - 0.16).hypot(fy - 0.22) * 1.4)).clamp(0.0, 1.0)).powi(2);
            let glow2 = ((1.0 - ((fx - 0.85).hypot(fy - 0.78) * 1.3)).clamp(0.0, 1.0)).powi(2);
            let r = (bg[0] as f32 + acc[0] as f32 * glow * 0.24 + acc2[0] as f32 * glow2 * 0.18)
                .clamp(0.0, 255.0) as u8;
            let g = (bg[1] as f32 + acc[1] as f32 * glow * 0.24 + acc2[1] as f32 * glow2 * 0.18)
                .clamp(0.0, 255.0) as u8;
            let b = (bg[2] as f32 + acc[2] as f32 * glow * 0.24 + acc2[2] as f32 * glow2 * 0.18)
                .clamp(0.0, 255.0) as u8;
            img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }

    // Accent border frame
    for x in 20..(w - 20) {
        img.put_pixel(x, 20, image::Rgba([acc[0], acc[1], acc[2], 220]));
        img.put_pixel(x, h - 21, image::Rgba([acc[0], acc[1], acc[2], 180]));
    }
    for y in 20..(h - 20) {
        img.put_pixel(20, y, image::Rgba([acc[0], acc[1], acc[2], 200]));
        img.put_pixel(w - 21, y, image::Rgba([acc[0], acc[1], acc[2], 200]));
    }

    // Draw simple bar chart for top games on lower half
    let max_h = summary
        .top_games
        .first()
        .map(|(_, v)| *v)
        .unwrap_or(1.0)
        .max(0.1);
    for (i, (_, hrs)) in summary.top_games.iter().take(5).enumerate() {
        let y0 = 250 + (i as u32) * 44;
        let bw = (((*hrs / max_h) * 620.0).clamp(18.0, 620.0)) as u32;
        for yy in y0..(y0 + 18) {
            for xx in 64..(64 + 620) {
                let c = if xx < 64 + bw {
                    image::Rgba([acc[0], acc[1], acc[2], 230])
                } else {
                    image::Rgba([theme.surface_elevated[0], theme.surface_elevated[1], theme.surface_elevated[2], 180])
                };
                img.put_pixel(xx, yy, c);
            }
        }
    }

    // Composite embedded Blender brand emblem cleanly if decodable
    if let Ok(emblem) = image::load_from_memory(include_bytes!("../../assets/emblems/olauncher_emblem.webp")) {
        let resized = emblem.resize_exact(128, 128, image::imageops::FilterType::Lanczos3).to_rgba8();
        image::imageops::overlay(&mut img, &resized, 780, 48);
    }

    // Save sidecar summary JSON next to PNG for screen-reader/accessibility metadata? No, keep clean single PNG
    let _ = username;
    img.save(&path)
        .map_err(|e| format!("Failed saving Rewind PNG: {e}"))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewind_empty_fallback_and_archetypes() {
        let empty = compute_rewind_summary(&[], &SessionJournal::default());
        assert_eq!(empty.archetype, "Fresh Explorer");

        let mut j = SessionJournal::default();
        j.record_session("g1", "BG3", 1000, 300 * 60, None, None, 0, "");
        let g = GameEntry {
            id: "g1".to_string(),
            title: "BG3".to_string(),
            playtime_secs: 50 * 3600,
            source: GameSource::Steam,
            installed: true,
            ..Default::default()
        };
        let marathon = compute_rewind_summary(&[g], &j);
        assert_eq!(marathon.archetype, "Marathon Runner");
        assert_eq!(marathon.longest_session_mins, 300);
    }
}
