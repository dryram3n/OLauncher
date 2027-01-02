use crate::models::{DriveInfo, GameEntry, ThemeConfig};
use crate::relocate::{DriveRadarSnapshot, RelocateProgress, format_bytes};
use crate::theme::{rgb, rgba};
use crate::ui::components::{body_font, mono_font, semi_font};
use eframe::egui::{self, CornerRadius, RichText, Stroke, Ui, Vec2};

pub enum DriveRadarAction {
    None,
    RelocateGame {
        game_id: String,
        target_drive: String,
    },
    OpenCleanup(String),
    InspectGame(String),
}

#[allow(clippy::too_many_arguments)]
pub fn render_drive_radar_view(
    ui: &mut Ui,
    radar: &DriveRadarSnapshot,
    drives: &[DriveInfo],
    games: &[GameEntry],
    selected_targets: &mut std::collections::HashMap<String, String>,
    active_relocate: Option<&RelocateProgress>,
    vault_total_bytes: u64,
    theme: &ThemeConfig,
) -> DriveRadarAction {
    let mut action = DriveRadarAction::None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("DRIVE RADAR & GAME RELOCATION")
                        .font(mono_font(11.0))
                        .color(rgb(theme.accent)),
                );
                ui.label(
                    RichText::new(format!(
                        "{} tracked across {} drives  ·  {} Dust Collectors ({} reclaimable)  ·  Save Vault: {} deduplicated",
                        format_bytes(radar.total_tracked_bytes),
                        radar.drives.len(),
                        radar.dust_collectors.len(),
                        format_bytes(radar.dust_reclaimable_bytes),
                        format_bytes(vault_total_bytes),
                    ))
                    .font(body_font(12.0))
                    .color(rgb(theme.text_muted)),
                );
            });
        });

        // Active relocation progress banner
        if let Some(prog) = active_relocate {
            ui.add_space(10.0);
            let frac = if prog.total_bytes > 0 {
                (prog.copied_bytes as f32 / prog.total_bytes as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            egui::Frame::new()
                .fill(rgba(theme.accent, 0.12))
                .stroke(Stroke::new(1.1, rgba(theme.accent, 0.6)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("RELOCATING").font(mono_font(10.0)).color(rgb(theme.accent)));
                        ui.label(RichText::new(&prog.stage).font(semi_font(12.0)).color(rgb(theme.text)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} / {} ({:.0}%)",
                                    format_bytes(prog.copied_bytes),
                                    format_bytes(prog.total_bytes),
                                    frac * 100.0
                                ))
                                .font(mono_font(10.5))
                                .color(rgb(theme.text)),
                            );
                        });
                    });
                    ui.add_space(6.0);
                    ui.add(egui::ProgressBar::new(frac).desired_height(8.0));
                });
        }

        ui.add_space(14.0);
        ui.label(RichText::new("DRIVE STORAGE BREAKDOWN").font(mono_font(10.5)).color(rgb(theme.accent)));
        ui.add_space(6.0);

        for db in &radar.drives {
            let total = db.drive.total_bytes.max(1);
            let used = total.saturating_sub(db.drive.free_bytes);
            let used_frac = (used as f32 / total as f32).clamp(0.0, 1.0);
            let game_frac = (db.tracked_game_bytes as f32 / total as f32).clamp(0.0, used_frac);

            egui::Frame::new()
                .fill(rgba(theme.surface_elevated, 0.56))
                .stroke(Stroke::new(1.0, rgba(theme.border, 0.45)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} {}", db.drive.letter, db.drive.label))
                                .font(semi_font(14.0))
                                .color(rgb(theme.text)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} games ({})",
                                db.game_count,
                                format_bytes(db.tracked_game_bytes)
                            ))
                            .font(mono_font(10.5))
                            .color(rgb(theme.accent)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} free of {}",
                                    format_bytes(db.drive.free_bytes),
                                    format_bytes(db.drive.total_bytes)
                                ))
                                .font(mono_font(10.5))
                                .color(rgb(if used_frac > 0.88 {
                                    [246, 118, 118]
                                } else {
                                    theme.text_muted
                                })),
                            );
                        });
                    });

                    ui.add_space(6.0);
                    // Stacked storage bar: total used (muted) + OLauncher games (accent)
                    let bar_h = 10.0;
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), bar_h), egui::Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(rect, CornerRadius::same(5), rgba(theme.bg, 0.85));
                    let used_rect = egui::Rect::from_min_size(
                        rect.min,
                        Vec2::new(rect.width() * used_frac, bar_h),
                    );
                    painter.rect_filled(used_rect, CornerRadius::same(5), rgba(theme.text_muted, 0.35));
                    let game_rect = egui::Rect::from_min_size(
                        rect.min,
                        Vec2::new(rect.width() * game_frac, bar_h),
                    );
                    painter.rect_filled(game_rect, CornerRadius::same(5), rgb(theme.accent));

                    if !db.by_source.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for (src, cnt, bytes) in &db.by_source {
                                ui.label(
                                    RichText::new(format!(
                                        "{}: {} ({})",
                                        src.short_code(),
                                        cnt,
                                        format_bytes(*bytes)
                                    ))
                                    .font(mono_font(9.5))
                                    .color(rgb(src.badge_rgb())),
                                );
                                ui.add_space(8.0);
                            }
                        });
                    }
                });
            ui.add_space(6.0);
        }

        // Dust Collectors
        ui.add_space(10.0);
        ui.label(
            RichText::new("DUST COLLECTORS (35+ GB UNTOUCHED 90+ DAYS)")
                .font(mono_font(10.5))
                .color(rgb([246, 194, 88])),
        );
        ui.add_space(6.0);

        if radar.dust_collectors.is_empty() {
            ui.label(
                RichText::new("No large untouched games detected. Your drives are lean!")
                    .font(body_font(12.0))
                    .color(rgb(theme.text_muted)),
            );
        } else {
            for dc in &radar.dust_collectors {
                egui::Frame::new()
                    .fill(rgba([246, 194, 88], 0.08))
                    .stroke(Stroke::new(1.0, rgba([246, 194, 88], 0.35)))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(dc.source.short_code())
                                    .font(mono_font(9.5))
                                    .color(rgb(dc.source.badge_rgb())),
                            );
                            ui.label(RichText::new(&dc.title).font(semi_font(12.5)).color(rgb(theme.text)));
                            let idle_txt = dc
                                .days_since_played
                                .map(|d| format!("{d}d idle"))
                                .unwrap_or_else(|| "never launched".to_string());
                            ui.label(
                                RichText::new(format!("{} · {} · {}", dc.drive, format_bytes(dc.size_bytes), idle_txt))
                                    .font(mono_font(10.0))
                                    .color(rgb(theme.text_muted)),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Cleanup").clicked() {
                                    action = DriveRadarAction::OpenCleanup(dc.game_id.clone());
                                }
                                if ui.small_button("? Intel").clicked() {
                                    action = DriveRadarAction::InspectGame(dc.game_id.clone());
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        }

        // One-Click Game Relocation table
        ui.add_space(14.0);
        ui.label(
            RichText::new("ONE-CLICK GAME RELOCATION (SAFE COPY + NTFS JUNCTION)")
                .font(mono_font(10.5))
                .color(rgb(theme.accent)),
        );
        ui.label(
            RichText::new("Shift large games to another drive without redownloading. Launcher games keep an NTFS junction so Steam/Epic stay happy.")
                .font(body_font(11.0))
                .color(rgb(theme.text_muted)),
        );
        ui.add_space(6.0);

        let mut movable: Vec<&GameEntry> = games
            .iter()
            .filter(|g| g.installed && !g.hidden && g.install_dir.as_deref().is_some_and(|s| !s.is_empty()))
            .collect();
        movable.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));

        let busy = active_relocate.is_some();
        for g in movable.iter().take(25) {
            let other_drives: Vec<&DriveInfo> = drives
                .iter()
                .filter(|d| !d.letter.eq_ignore_ascii_case(&g.drive))
                .collect();
            if other_drives.is_empty() {
                continue;
            }
            let target = selected_targets
                .entry(g.id.clone())
                .or_insert_with(|| other_drives[0].letter.clone());
            if target.eq_ignore_ascii_case(&g.drive)
                || !other_drives
                    .iter()
                    .any(|d| d.letter.eq_ignore_ascii_case(target))
            {
                *target = other_drives[0].letter.clone();
            }

            egui::Frame::new()
                .fill(rgba(theme.surface_elevated, 0.42))
                .stroke(Stroke::new(1.0, rgba(theme.border, 0.3)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(g.source.short_code())
                                .font(mono_font(9.5))
                                .color(rgb(g.source.badge_rgb())),
                        );
                        ui.label(RichText::new(&g.title).font(semi_font(12.0)).color(rgb(theme.text)));
                        ui.label(
                            RichText::new(format!("{} · {}", g.drive, g.format_size()))
                                .font(mono_font(10.0))
                                .color(rgb(theme.text_muted)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_enabled(!busy, egui::Button::new("Move")).clicked() {
                                action = DriveRadarAction::RelocateGame {
                                    game_id: g.id.clone(),
                                    target_drive: target.clone(),
                                };
                            }
                            egui::ComboBox::from_id_salt(format!("reloc_{}", g.id))
                                .width(110.0)
                                .selected_text(format!("-> {}", target))
                                .show_ui(ui, |ui| {
                                    for d in &other_drives {
                                        ui.selectable_value(
                                            target,
                                            d.letter.clone(),
                                            format!("{} ({} free)", d.letter, format_bytes(d.free_bytes)),
                                        );
                                    }
                                });
                        });
                    });
                });
            ui.add_space(4.0);
        }
        ui.add_space(16.0);
    });

    action
}
