use crate::game_info::{CachedGameInfo, HardwareProfile, compute_adjusted_fit};
use crate::models::{DriveInfo, GameEntry, ThemeConfig};
use crate::progression::ExternalGameAchievements;
use crate::theme::{rgb, rgba};
use crate::ui::components::{body_font, mono_font, semi_font};
use eframe::egui::{self, CornerRadius, RichText, Stroke, Ui, Vec2};

pub struct GameInfoModalAction {
    pub close: bool,
    pub refresh: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_game_info_modal(
    ctx: &egui::Context,
    game: &GameEntry,
    info: Option<&CachedGameInfo>,
    loading: bool,
    hw: &HardwareProfile,
    drives: &[DriveInfo],
    ext_ach: Option<&ExternalGameAchievements>,
    theme: &ThemeConfig,
) -> GameInfoModalAction {
    let mut act = GameInfoModalAction {
        close: false,
        refresh: false,
    };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        act.close = true;
        return act;
    }

    let mut keep_open = true;
    egui::Window::new(format!("{} - Game Intel", game.title))
        .id(egui::Id::unique("game_info_modal"))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .default_size(Vec2::new(660.0, 560.0))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            egui::Frame::new()
                .fill(rgba(theme.surface, 0.96))
                .stroke(Stroke::new(1.2, rgba(theme.accent, 0.6)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(18)),
        )
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .max_height(500.0)
                .show(ui, |ui| {
                    // Header row: source + players + refresh
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(game.source.label().to_uppercase())
                                .font(mono_font(10.5))
                                .color(rgb(game.source.badge_rgb())),
                        );
                        if let Some(inf) = info {
                            if !inf.price_label.is_empty() {
                                ui.label(
                                    RichText::new(format!("· {}", inf.price_label))
                                        .font(mono_font(10.5))
                                        .color(rgb([86, 236, 158])),
                                );
                            }
                            if let Some(mc) = inf.metacritic {
                                ui.label(
                                    RichText::new(format!("· Metacritic {mc}"))
                                        .font(mono_font(10.5))
                                        .color(rgb([246, 198, 86])),
                                );
                            }
                            if !inf.release_date.is_empty() {
                                ui.label(
                                    RichText::new(format!("· {}", inf.release_date))
                                        .font(mono_font(10.5))
                                        .color(rgb(theme.text_muted)),
                                );
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !loading,
                                    egui::Button::new(if loading {
                                        "Refreshing..."
                                    } else {
                                        "Refresh Live Data"
                                    }),
                                )
                                .clicked()
                            {
                                act.refresh = true;
                            }
                        });
                    });

                    ui.add_space(8.0);

                    // Top KPI pills: Live Players, Achievements, Local Playtime, Install Size
                    ui.horizontal_wrapped(|ui| {
                        let players_txt = info
                            .and_then(|i| i.current_players)
                            .map(format_count_commas)
                            .unwrap_or_else(|| {
                                if loading {
                                    "Loading...".to_string()
                                } else {
                                    "N/A".to_string()
                                }
                            });
                        mini_kpi(ui, "LIVE PLAYERS", &players_txt, [86, 236, 158], theme);

                        let ach_txt = if let Some(ext) = ext_ach {
                            if ext.has_real_unlock_state {
                                format!("{} / {}", ext.unlocked_count, ext.total_count)
                            } else {
                                format!("{} total", ext.total_count)
                            }
                        } else if let Some(t) = info.and_then(|i| i.total_achievements) {
                            format!("{t} total")
                        } else {
                            "N/A".to_string()
                        };
                        mini_kpi(ui, "ACHIEVEMENTS", &ach_txt, theme.accent, theme);
                        mini_kpi(
                            ui,
                            "PLAYTIME",
                            &game.format_playtime(),
                            theme.accent_secondary,
                            theme,
                        );
                        mini_kpi(ui, "DISK SIZE", &game.format_size(), [246, 198, 86], theme);
                    });

                    if let Some(inf) = info {
                        if !inf.description.is_empty() {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(&inf.description)
                                    .font(body_font(12.0))
                                    .color(rgb(theme.text)),
                            );
                        }
                        let mut meta_bits = Vec::new();
                        if !inf.developers.is_empty() {
                            meta_bits.push(format!("Dev: {}", inf.developers.join(", ")));
                        }
                        if !inf.publishers.is_empty() {
                            meta_bits.push(format!("Pub: {}", inf.publishers.join(", ")));
                        }
                        if !inf.genres.is_empty() {
                            meta_bits.push(format!("Genres: {}", inf.genres.join(", ")));
                        }
                        if !meta_bits.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(meta_bits.join("  ·  "))
                                    .font(body_font(11.0))
                                    .color(rgb(theme.text_muted)),
                            );
                        }
                        if !inf.categories.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(inf.categories.join("  ·  "))
                                    .font(mono_font(9.5))
                                    .color(rgba(theme.accent, 0.85)),
                            );
                        }
                        if let Some(ref ttb) = inf.time_to_beat {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("TIME TO BEAT: {}", ttb.label))
                                    .font(mono_font(10.0))
                                    .color(rgb([246, 198, 86])),
                            );
                        }
                    }

                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(10.0);

                    // Adjusted specs for this PC
                    ui.label(
                        RichText::new("ADJUSTED FOR YOUR PC")
                            .font(mono_font(10.5))
                            .color(rgb(theme.accent)),
                    );
                    ui.add_space(4.0);
                    let empty_info = CachedGameInfo::default();
                    let fit = compute_adjusted_fit(hw, info.unwrap_or(&empty_info), game, drives);
                    egui::Frame::new()
                        .fill(rgba(fit.verdict_rgb, 0.11))
                        .stroke(Stroke::new(1.0, rgba(fit.verdict_rgb, 0.55)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(fit.verdict.to_uppercase())
                                        .font(mono_font(11.0))
                                        .color(rgb(fit.verdict_rgb)),
                                );
                                ui.label(
                                    RichText::new(format!("· {}", fit.suggested_preset))
                                        .font(semi_font(12.0))
                                        .color(rgb(theme.text)),
                                );
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "Your Rig: {}  ·  {} ({} threads)  ·  {} GB RAM  ·  {}",
                                    hw.gpu_name, hw.cpu_name, hw.cpu_cores, hw.ram_gb, hw.os_name
                                ))
                                .font(mono_font(10.0))
                                .color(rgb(theme.text_muted)),
                            );
                            for n in &fit.notes {
                                ui.label(
                                    RichText::new(format!("- {n}"))
                                        .font(body_font(11.0))
                                        .color(rgb(theme.text)),
                                );
                            }
                        });

                    ui.add_space(12.0);
                    // Side-by-side Minimum vs Recommended specs
                    ui.columns(2, |cols| {
                        egui::Frame::new()
                            .fill(rgba(theme.surface_elevated, 0.5))
                            .stroke(Stroke::new(1.0, rgba(theme.border, 0.4)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::same(10))
                            .show(&mut cols[0], |ui| {
                                ui.label(
                                    RichText::new("MINIMUM SPECS")
                                        .font(mono_font(10.0))
                                        .color(rgb(theme.text_muted)),
                                );
                                ui.add_space(4.0);
                                if let Some(inf) = info
                                    && !inf.min_specs.is_empty()
                                {
                                    for line in &inf.min_specs {
                                        ui.label(
                                            RichText::new(line)
                                                .font(body_font(11.0))
                                                .color(rgb(theme.text)),
                                        );
                                    }
                                } else {
                                    ui.label(
                                        RichText::new(if loading {
                                            "Fetching..."
                                        } else {
                                            "Not provided."
                                        })
                                        .font(body_font(11.0))
                                        .color(rgb(theme.text_muted)),
                                    );
                                }
                            });

                        egui::Frame::new()
                            .fill(rgba(theme.surface_elevated, 0.5))
                            .stroke(Stroke::new(1.0, rgba(theme.border, 0.4)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::same(10))
                            .show(&mut cols[1], |ui| {
                                ui.label(
                                    RichText::new("RECOMMENDED SPECS")
                                        .font(mono_font(10.0))
                                        .color(rgb(theme.accent)),
                                );
                                ui.add_space(4.0);
                                if let Some(inf) = info
                                    && !inf.rec_specs.is_empty()
                                {
                                    for line in &inf.rec_specs {
                                        ui.label(
                                            RichText::new(line)
                                                .font(body_font(11.0))
                                                .color(rgb(theme.text)),
                                        );
                                    }
                                } else {
                                    ui.label(
                                        RichText::new(if loading {
                                            "Fetching..."
                                        } else {
                                            "Not provided."
                                        })
                                        .font(body_font(11.0))
                                        .color(rgb(theme.text_muted)),
                                    );
                                }
                            });
                    });

                    if let Some(ext) = ext_ach
                        && !ext.items.is_empty()
                    {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("ACHIEVEMENTS PREVIEW")
                                .font(mono_font(10.5))
                                .color(rgb(theme.accent)),
                        );
                        for item in ext.items.iter().take(10) {
                            let tag = if !ext.has_real_unlock_state {
                                "SCHEMA"
                            } else if item.achieved {
                                "DONE"
                            } else {
                                "LOCKED"
                            };
                            let col = if item.achieved {
                                [86, 236, 158]
                            } else {
                                theme.text_muted
                            };
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(tag).font(mono_font(9.5)).color(rgb(col)));
                                ui.label(
                                    RichText::new(&item.display_name)
                                        .font(semi_font(11.5))
                                        .color(rgb(theme.text)),
                                );
                            });
                        }
                    }

                    if let Some(inf) = info
                        && !inf.news_items.is_empty()
                    {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("LATEST PATCH NOTES & NEWS")
                                .font(mono_font(10.5))
                                .color(rgb(theme.accent)),
                        );
                        ui.add_space(4.0);
                        for item in inf.news_items.iter().take(4) {
                            egui::Frame::new()
                                .fill(rgba(theme.surface_elevated, 0.45))
                                .stroke(Stroke::new(1.0, rgba(theme.border, 0.35)))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&item.title)
                                                .font(semi_font(11.5))
                                                .color(rgb(theme.text)),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if !item.url.is_empty()
                                                    && (item.url.starts_with("https://")
                                                        || item.url.starts_with("http://"))
                                                    && ui.small_button("Open").clicked()
                                                {
                                                    let _ = open::that(&item.url);
                                                }
                                                if !item.date_label.is_empty() {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} · {}",
                                                            item.source, item.date_label
                                                        ))
                                                        .font(mono_font(9.0))
                                                        .color(rgb(theme.text_muted)),
                                                    );
                                                }
                                            },
                                        );
                                    });
                                    if !item.summary.is_empty() {
                                        let short: String =
                                            item.summary.chars().take(190).collect();
                                        ui.label(
                                            RichText::new(short)
                                                .font(body_font(10.5))
                                                .color(rgb(theme.text_muted)),
                                        );
                                    }
                                });
                            ui.add_space(4.0);
                        }
                    }

                    if let Some(inf) = info
                        && !inf.source_note.is_empty()
                    {
                        ui.add_space(10.0);
                        let col = if inf.fetch_ok {
                            rgba(theme.text_muted, 0.78)
                        } else {
                            rgb([246, 148, 148])
                        };
                        ui.label(
                            RichText::new(&inf.source_note)
                                .font(mono_font(9.5))
                                .color(col),
                        );
                    }
                });
        });

    if !keep_open {
        act.close = true;
    }
    act
}

fn mini_kpi(ui: &mut Ui, label: &str, value: &str, accent: [u8; 3], theme: &ThemeConfig) {
    egui::Frame::new()
        .fill(rgba(theme.surface_elevated, 0.58))
        .stroke(Stroke::new(1.0, rgba(accent, 0.42)))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(label).font(mono_font(9.0)).color(rgb(accent)));
                ui.label(
                    RichText::new(value)
                        .font(semi_font(14.0))
                        .color(rgb(theme.text)),
                );
            });
        });
}

fn format_count_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
