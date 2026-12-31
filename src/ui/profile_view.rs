use crate::models::{AppConfig, CursorShape, ParticleStyle, ShaderStyle, ThemeConfig};
use crate::progression::{
    AchCategory, BadgeTier, EVOLVING_BADGES, EvalSnapshot, PROFILE_TITLES, ProfileState,
    achievement_catalog, cursor_requirement, font_requirement, level_from_xp, particle_requirement,
    shader_requirement, theme_requirement,
};
use crate::theme::{FONT_CATALOG, all_unlockable_presets, mix_rgb, rgb, rgba};
use crate::ui::components::{body_font, mono_font, pill_button, semi_font};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileTab {
    Overview,
    Badges,
    Achievements,
    Combined,
    Unlocks,
}

impl ProfileTab {
    pub const ALL: &'static [ProfileTab] = &[
        ProfileTab::Overview,
        ProfileTab::Badges,
        ProfileTab::Achievements,
        ProfileTab::Combined,
        ProfileTab::Unlocks,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ProfileTab::Overview => "Overview",
            ProfileTab::Badges => "Evolving Badges",
            ProfileTab::Achievements => "Built-in",
            ProfileTab::Combined => "Combined Launchers",
            ProfileTab::Unlocks => "Unlockables",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AchFilterStatus {
    All,
    Unlocked,
    Locked,
}

#[derive(Default)]
pub struct ProfileActions {
    pub back_to_library: bool,
    pub dirty_profile: bool,
    pub sync_achievements: bool,
    pub export_card: bool,
    pub open_settings_tab: bool,
    pub sound_toggle: bool,
    pub sound_filter: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_profile_view(
    ui: &mut Ui,
    tab: &mut ProfileTab,
    profile: &mut ProfileState,
    snap: &EvalSnapshot,
    config: &AppConfig,
    is_syncing: bool,
    ach_search: &mut String,
    ach_status: &mut AchFilterStatus,
    ach_cat: &mut Option<AchCategory>,
) -> ProfileActions {
    let mut act = ProfileActions::default();
    let theme = &config.theme;
    let lvl = level_from_xp(profile.xp);
    let (comb_un, comb_tot) = snap.combined_counts();
    let total_hours = snap.total_playtime_secs as f64 / 3600.0;

    ui.horizontal(|ui| {
        if pill_button(ui, "Back to Library", false, theme, None).clicked() {
            act.back_to_library = true;
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new("Profile & Progression")
                .font(semi_font(20.0))
                .color(rgb(theme.text)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sync_label = if is_syncing {
                "Syncing..."
            } else {
                "Sync Launcher Achievements"
            };
            if ui
                .add_enabled(!is_syncing, egui::Button::new(sync_label))
                .clicked()
            {
                act.sync_achievements = true;
            }
            if ui
                .button("Export Profile Card (PNG)")
                .on_hover_text("Save a shareable Obsidian profile card image")
                .clicked()
            {
                act.export_card = true;
            }
        });
    });

    ui.add_space(10.0);

    // Sub-tabs
    let builtin_total = achievement_catalog().len();
    ui.horizontal_wrapped(|ui| {
        for &t in ProfileTab::ALL {
            let lbl = if t == ProfileTab::Achievements {
                format!("Built-in ({builtin_total})")
            } else {
                t.label().to_string()
            };
            if pill_button(ui, &lbl, *tab == t, theme, None).clicked() {
                *tab = t;
                act.sound_filter = true;
            }
        }
    });

    ui.add_space(10.0);

    egui::ScrollArea::vertical()
        .id_salt("profile_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let panel_w = ui.available_width().max(420.0);
            let card_frame = egui::Frame::new()
                .fill(rgba(theme.surface, 0.80))
                .stroke(Stroke::new(1.0, rgba(theme.border, theme.border_opacity)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(18));

            // Hero banner (always visible at top of Profile Studio)
            render_profile_hero(ui, profile, &lvl, total_hours, comb_un, comb_tot, snap, theme, &mut act);
            ui.add_space(12.0);

            match *tab {
                ProfileTab::Overview => {
                    // KPI strip (edge-to-edge 4 equal columns aligned cleanly with hero banner)
                    let streak_str = if profile.daily_streak == 1 {
                        "1 day".to_string()
                    } else {
                        format!("{} days", profile.daily_streak)
                    };
                    let playtime_sub = if profile.steam_owned_games_count > 0 {
                        format!(
                            "{} Steam owned · {} sessions",
                            profile.steam_owned_games_count, profile.total_sessions_tracked
                        )
                    } else {
                        format!("{} tracked sessions", profile.total_sessions_tracked)
                    };
                    ui.columns(4, |cols| {
                        let kw = cols[0].available_width();
                        draw_kpi_card(&mut cols[0], kw, "TOTAL PLAYTIME", &format!("{total_hours:.1} hrs"), &playtime_sub, theme.accent, theme);
                        draw_kpi_card(&mut cols[1], kw, "COMBINED TROPHIES", &format!("{comb_un} / {comb_tot}"), &format!("{} built-in · {} external", snap.builtin_unlocked, snap.external_unlocked), theme.accent_secondary, theme);
                        draw_kpi_card(&mut cols[2], kw, "DAILY STREAK", &streak_str, &format!("Best: {}d · {} play days", profile.best_streak, profile.daily_game_opens), [246, 198, 86], theme);
                        draw_kpi_card(&mut cols[3], kw, "UNLOCKS EARNED", &format!("{}", snap.rewards_unlocked), &format!("Level {} · {} XP total", lvl.level, profile.xp), [86, 236, 158], theme);
                    });

                    ui.add_space(12.0);
                    // Pinned Evolving Badges showcase
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 38.0);
                        ui.label(RichText::new("SHOWCASED EVOLVING BADGES").font(mono_font(10.5)).color(rgb(theme.accent)));
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                            for def in EVOLVING_BADGES.iter().filter(|b| profile.pinned_badges.iter().any(|p| p == b.id)) {
                                draw_evolving_badge_card(ui, def, snap, true, 186.0, theme);
                            }
                        });
                    });

                    ui.add_space(12.0);
                    // 365-Day Activity Heatmap (52 weeks x 7 days)
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 38.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("365-DAY GAMING ACTIVITY HEATMAP")
                                    .font(mono_font(10.5))
                                    .color(rgb(theme.accent)),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let active_days = profile.daily_play_mins.values().filter(|&&m| m > 0).count();
                                ui.label(
                                    RichText::new(format!("{active_days} active days logged"))
                                        .font(mono_font(9.5))
                                        .color(rgb(theme.text_muted)),
                                );
                            });
                        });
                        ui.add_space(8.0);
                        let cells = crate::progression::recent_days_heatmap(profile, 364);
                        let cell_sz = ((ui.available_width() - 52.0 * 3.0) / 52.0).clamp(6.0, 12.0);
                        let gap = 3.0;
                        let grid_w = 52.0 * (cell_sz + gap);
                        let grid_h = 7.0 * (cell_sz + gap);
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(grid_w, grid_h), Sense::hover());
                        let painter = ui.painter();
                        for (idx, (_ymd, mins)) in cells.iter().enumerate() {
                            let week = idx / 7;
                            let dow = idx % 7;
                            let x = rect.left() + (week as f32) * (cell_sz + gap);
                            let y = rect.top() + (dow as f32) * (cell_sz + gap);
                            let c_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(cell_sz));
                            let fill = if *mins == 0 {
                                rgba(theme.surface_elevated, 0.52)
                            } else if *mins < 30 {
                                rgba(theme.accent, 0.30)
                            } else if *mins < 90 {
                                rgba(theme.accent, 0.58)
                            } else if *mins < 180 {
                                rgba(theme.accent, 0.82)
                            } else {
                                rgb(theme.accent)
                            };
                            painter.rect_filled(c_rect, CornerRadius::same(2), fill);
                        }
                    });

                    // Recent Play Sessions Timeline
                    if !profile.recent_sessions.is_empty() {
                        ui.add_space(12.0);
                        card_frame.show(ui, |ui| {
                            ui.set_min_width(panel_w - 38.0);
                            ui.label(
                                RichText::new("RECENT PLAY SESSIONS")
                                    .font(mono_font(10.5))
                                    .color(rgb(theme.accent_secondary)),
                            );
                            ui.add_space(6.0);
                            for sess in profile.recent_sessions.iter().take(6) {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&sess.day_ymd)
                                            .font(mono_font(9.5))
                                            .color(rgb(theme.text_muted)),
                                    );
                                    ui.label(
                                        RichText::new(&sess.game_title)
                                            .font(semi_font(11.5))
                                            .color(rgb(theme.text)),
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let mins = (sess.duration_secs / 60).max(1);
                                        ui.label(
                                            RichText::new(format!("{mins}m · +{} XP", sess.xp_earned))
                                                .font(mono_font(10.0))
                                                .color(rgb([86, 236, 158])),
                                        );
                                    });
                                });
                            }
                        });
                    }

                    ui.add_space(12.0);
                    // Edit Identity + Recent XP feed side-by-side
                    ui.columns(2, |cols| {
                        card_frame.show(&mut cols[0], |ui| {
                            ui.label(RichText::new("IDENTITY").font(mono_font(10.5)).color(rgb(theme.accent)));
                            ui.add_space(6.0);
                            ui.label(RichText::new("Display Name").font(body_font(11.0)).color(rgb(theme.text_muted)));
                            if ui.text_edit_singleline(&mut profile.username).changed() {
                                act.dirty_profile = true;
                            }
                            ui.add_space(6.0);
                            ui.label(RichText::new("Equipped Title").font(body_font(11.0)).color(rgb(theme.text_muted)));
                            egui::ComboBox::from_id_salt("profile_title_combo")
                                .selected_text(&profile.equipped_title)
                                .width(220.0)
                                .show_ui(ui, |ui| {
                                    for t in PROFILE_TITLES {
                                        let ok = t.req.is_met(lvl.level, profile.best_streak, snap.builtin_unlocked as usize);
                                        let label = if ok {
                                            t.title.to_string()
                                        } else {
                                            format!("{} [{}]", t.title, t.req.label())
                                        };
                                        if ui
                                            .add_enabled(ok, egui::Button::selectable(profile.equipped_title == t.title, label))
                                            .clicked()
                                        {
                                            profile.equipped_title = t.title.to_string();
                                            act.dirty_profile = true;
                                            act.sound_toggle = true;
                                        }
                                    }
                                });
                            ui.add_space(6.0);
                            ui.label(RichText::new("Bio").font(body_font(11.0)).color(rgb(theme.text_muted)));
                            if ui.add(egui::TextEdit::multiline(&mut profile.bio).desired_rows(2).desired_width(f32::INFINITY)).changed() {
                                act.dirty_profile = true;
                            }
                        });

                        card_frame.show(&mut cols[1], |ui| {
                            ui.label(RichText::new("RECENT XP ACTIVITY").font(mono_font(10.5)).color(rgb(theme.accent)));
                            ui.add_space(6.0);
                            if profile.xp_feed.is_empty() {
                                ui.label(RichText::new("Launch games, scan drives, and unlock achievements to earn XP.").font(body_font(11.5)).color(rgb(theme.text_muted)));
                            } else {
                                for ev in profile.xp_feed.iter().take(8) {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&ev.reason).font(body_font(11.5)).color(rgb(theme.text)));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(format!("+{} XP", ev.amount)).font(mono_font(11.0)).color(rgb(theme.accent)));
                                        });
                                    });
                                }
                            }
                        });
                    });
                }

                ProfileTab::Badges => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 38.0);
                        ui.label(RichText::new("EVOLVING BADGES (BRONZE -> SILVER -> GOLD -> PLATINUM -> OBSIDIAN)").font(mono_font(10.5)).color(rgb(theme.accent)));
                        ui.label(RichText::new("Click any badge to pin or unpin it on your profile showcase (up to 4).").font(body_font(11.5)).color(rgb(theme.text_muted)));
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                            for def in EVOLVING_BADGES {
                                let pinned = profile.pinned_badges.iter().any(|p| p == def.id);
                                let resp = draw_evolving_badge_card(ui, def, snap, pinned, 210.0, theme);
                                if resp.clicked() {
                                    if pinned {
                                        profile.pinned_badges.retain(|p| p != def.id);
                                    } else {
                                        if profile.pinned_badges.len() >= 4 {
                                            profile.pinned_badges.remove(0);
                                        }
                                        profile.pinned_badges.push(def.id.to_string());
                                    }
                                    act.dirty_profile = true;
                                    act.sound_toggle = true;
                                }
                            }
                        });
                    });
                }

                ProfileTab::Achievements => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 38.0);
                        let cat_list = achievement_catalog();
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::TextEdit::singleline(ach_search).hint_text("Search achievements...").desired_width(210.0));
                            for (st, lbl) in [
                                (AchFilterStatus::All, "All"),
                                (AchFilterStatus::Unlocked, "Unlocked"),
                                (AchFilterStatus::Locked, "Locked"),
                            ] {
                                if pill_button(ui, lbl, *ach_status == st, theme, None).clicked() {
                                    *ach_status = st;
                                    act.sound_filter = true;
                                }
                            }
                            egui::ComboBox::from_id_salt("ach_cat_combo")
                                .selected_text(ach_cat.map_or("All Categories", |c| c.label()))
                                .width(140.0)
                                .show_ui(ui, |ui| {
                                    if ui.selectable_value(ach_cat, None, "All Categories").changed() {
                                        act.sound_filter = true;
                                    }
                                    for &c in AchCategory::ALL {
                                        if ui.selectable_value(ach_cat, Some(c), c.label()).changed() {
                                            act.sound_filter = true;
                                        }
                                    }
                                });
                            ui.label(
                                RichText::new(format!("{} / {} UNLOCKED", snap.builtin_unlocked, cat_list.len()))
                                    .font(mono_font(10.5))
                                    .color(rgb(theme.accent)),
                            );
                        });
                        ui.add_space(10.0);

                        let q = ach_search.trim().to_lowercase();
                        let filtered: Vec<_> = cat_list
                            .iter()
                            .filter(|def| {
                                let is_un = profile.unlocked_achievements.contains_key(&def.id);
                                if *ach_status == AchFilterStatus::Unlocked && !is_un {
                                    return false;
                                }
                                if *ach_status == AchFilterStatus::Locked && is_un {
                                    return false;
                                }
                                if let Some(c) = *ach_cat
                                    && def.category != c
                                {
                                    return false;
                                }
                                q.is_empty()
                                    || def.title.to_lowercase().contains(&q)
                                    || def.description.to_lowercase().contains(&q)
                            })
                            .collect();

                        for def in filtered.iter().take(120) {
                            let is_un = profile.unlocked_achievements.contains_key(&def.id);
                            let val = snap.metric(def.metric);
                            let prog = (val as f32 / def.target.max(1) as f32).clamp(0.0, 1.0);
                            let rc = def.rarity.color_rgb();
                            egui::Frame::new()
                                .fill(if is_un { rgba(rc, 0.10) } else { rgba(theme.surface_elevated, 0.44) })
                                .stroke(Stroke::new(1.0, if is_un { rgba(rc, 0.55) } else { rgba(theme.border, 0.35) }))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let badge = if is_un { "UNLOCKED" } else { def.rarity.label() };
                                        ui.label(RichText::new(badge).font(mono_font(9.5)).color(rgb(rc)));
                                        ui.label(RichText::new(&def.title).font(semi_font(12.5)).color(if is_un { rgb(theme.text) } else { rgb(mix_rgb(theme.text, theme.text_muted, 0.45)) }));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(format!("+{} XP", def.xp_reward)).font(mono_font(10.5)).color(rgb(theme.accent)));
                                            ui.label(RichText::new(format!("{}/{}", val.min(def.target), def.target)).font(mono_font(10.5)).color(rgb(theme.text_muted)));
                                        });
                                    });
                                    ui.label(RichText::new(&def.description).font(body_font(11.0)).color(rgb(theme.text_muted)));
                                    if !is_un && prog > 0.0 {
                                        ui.add_space(3.0);
                                        ui.add(egui::ProgressBar::new(prog).desired_height(3.5).fill(rgb(rc)));
                                    }
                                });
                            ui.add_space(4.0);
                        }
                        if filtered.len() > 120 {
                            ui.label(RichText::new(format!("Showing first 120 of {} matches. Narrow with search or category.", filtered.len())).font(body_font(11.0)).color(rgb(theme.text_muted)));
                        }
                    });
                }

                ProfileTab::Combined => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 38.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("CROSS-LAUNCHER ACHIEVEMENT STATUS").font(mono_font(10.5)).color(rgb(theme.accent)));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Configure Steam API Key").clicked() {
                                    act.open_settings_tab = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        if profile.external_sync_status.is_empty() {
                            ui.label(RichText::new("Click 'Sync Launcher Achievements' above to combine Steam (Web API or local schemas), GOG, Epic, Xbox, and RetroArch status.").font(body_font(12.0)).color(rgb(theme.text_muted)));
                        } else {
                            for st in &profile.external_sync_status {
                                egui::Frame::new()
                                    .fill(rgba(theme.surface_elevated, 0.55))
                                    .stroke(Stroke::new(1.0, rgba(theme.border, 0.45)))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(egui::Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&st.source).font(semi_font(12.5)).color(rgb(theme.text)));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(RichText::new(format!("{}/{} synced", st.unlocked_found, st.total_found)).font(mono_font(10.5)).color(rgb(theme.accent)));
                                            });
                                        });
                                        ui.label(RichText::new(&st.status).font(body_font(11.0)).color(rgb(theme.text_muted)));
                                    });
                                ui.add_space(4.0);
                            }
                        }

                        if !profile.external_achievements.is_empty() {
                            ui.add_space(12.0);
                            ui.label(RichText::new("PER-GAME EXTERNAL ACHIEVEMENTS").font(mono_font(10.5)).color(rgb(theme.accent)));
                            ui.add_space(6.0);
                            for g in &profile.external_achievements {
                                egui::CollapsingHeader::new(format!(
                                    "{} ({})  ·  {} / {}{}",
                                    g.game_title,
                                    g.source,
                                    g.unlocked_count,
                                    g.total_count,
                                    if g.has_real_unlock_state { "" } else { " (schema only)" }
                                ))
                                .id_salt(&g.game_id)
                                .show(ui, |ui| {
                                    for item in g.items.iter().take(40) {
                                        let col = if item.achieved { [86, 236, 158] } else { theme.text_muted };
                                        let tag = if item.achieved { "[DONE]" } else { "[--]" };
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(tag).font(mono_font(10.0)).color(rgb(col)));
                                            ui.label(RichText::new(&item.display_name).font(semi_font(11.5)).color(rgb(theme.text)));
                                            if !item.description.is_empty() {
                                                ui.label(RichText::new(&item.description).font(body_font(10.5)).color(rgb(theme.text_muted)));
                                            }
                                        });
                                    }
                                });
                            }
                        }
                    });
                }

                ProfileTab::Unlocks => {
                    card_frame.show(ui, |ui| {
                        ui.set_min_width(panel_w - 38.0);
                        ui.label(RichText::new("UNLOCKABLE THEMES (12)").font(mono_font(10.5)).color(rgb(theme.accent)));
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for (t, _, _, _) in all_unlockable_presets() {
                                let req = theme_requirement(&t.preset_name);
                                let ok = req.is_met(lvl.level, profile.best_streak, snap.builtin_unlocked as usize);
                                unlock_chip(ui, &t.preset_name, &req.label(), ok, t.accent, theme);
                            }
                        });
                        ui.add_space(12.0);
                        ui.label(RichText::new("UNLOCKABLE FONTS").font(mono_font(10.5)).color(rgb(theme.accent)));
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for f in FONT_CATALOG.iter().filter(|f| f.unlock_level > 1) {
                                let req = font_requirement(f.id);
                                let ok = req.is_met(lvl.level, profile.best_streak, snap.builtin_unlocked as usize);
                                unlock_chip(ui, f.label, &req.label(), ok, theme.accent_secondary, theme);
                            }
                        });
                        ui.add_space(12.0);
                        ui.label(RichText::new("UNLOCKABLE SHADERS, PARTICLES & CURSORS").font(mono_font(10.5)).color(rgb(theme.accent)));
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for s in [ShaderStyle::VoidPulse, ShaderStyle::PrismWave, ShaderStyle::SignalLines] {
                                let req = shader_requirement(s);
                                let ok = req.is_met(lvl.level, profile.best_streak, snap.builtin_unlocked as usize);
                                unlock_chip(ui, s.label(), &req.label(), ok, theme.accent, theme);
                            }
                            for p in [ParticleStyle::Snow, ParticleStyle::Sparks, ParticleStyle::Orbs] {
                                let req = particle_requirement(p);
                                let ok = req.is_met(lvl.level, profile.best_streak, snap.builtin_unlocked as usize);
                                unlock_chip(ui, p.label(), &req.label(), ok, theme.accent_secondary, theme);
                            }
                            for c in [CursorShape::CrosshairNova, CursorShape::Hexagon, CursorShape::Orb] {
                                let req = cursor_requirement(c);
                                let ok = req.is_met(lvl.level, profile.best_streak, snap.builtin_unlocked as usize);
                                unlock_chip(ui, c.label(), &req.label(), ok, [246, 198, 86], theme);
                            }
                        });
                        ui.add_space(10.0);
                        ui.label(RichText::new("Apply unlocked rewards anytime inside Customize (Theme, Effects, Cursor, and General tabs).").font(body_font(11.0)).color(rgb(theme.text_muted)));
                    });
                }
            }
            ui.add_space(24.0);
        });

    act
}

#[allow(clippy::too_many_arguments)]
fn render_profile_hero(
    ui: &mut Ui,
    profile: &ProfileState,
    lvl: &crate::progression::LevelInfo,
    total_hours: f64,
    comb_un: u64,
    comb_tot: u64,
    _snap: &EvalSnapshot,
    theme: &ThemeConfig,
    _act: &mut ProfileActions,
) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 112.0), Sense::hover());
    let cr = CornerRadius::same(14);
    ui.painter()
        .rect_filled(rect, cr, rgba(theme.surface_elevated, 0.78));
    ui.painter().with_clip_rect(rect).circle_filled(
        Pos2::new(rect.left() + 70.0, rect.center().y),
        96.0,
        rgba(theme.accent, 0.14),
    );
    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, rgba(theme.accent, 0.42)),
        egui::StrokeKind::Inside,
    );

    // Avatar monogram ring
    let av_center = Pos2::new(rect.left() + 56.0, rect.center().y);
    ui.painter()
        .circle_filled(av_center, 32.0, rgba(theme.bg, 0.92));
    ui.painter()
        .circle_stroke(av_center, 32.0, Stroke::new(2.2, rgb(theme.accent)));
    let init: String = profile
        .username
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    ui.painter().text(
        av_center,
        Align2::CENTER_CENTER,
        if init.is_empty() { "P" } else { &init },
        semi_font(22.0),
        rgb(theme.accent),
    );

    let tx = rect.left() + 106.0;
    ui.painter().text(
        Pos2::new(tx, rect.top() + 28.0),
        Align2::LEFT_CENTER,
        &profile.username,
        semi_font(22.0),
        rgb(theme.text),
    );
    ui.painter().text(
        Pos2::new(tx, rect.top() + 51.0),
        Align2::LEFT_CENTER,
        format!(
            "{}  ·  Level {}  ·  {total_hours:.1} hrs  ·  {comb_un}/{comb_tot} Achievements",
            profile.equipped_title.to_uppercase(),
            lvl.level,
        ),
        mono_font(10.5),
        rgb(theme.text_muted),
    );

    // XP Bar
    let bar_w = (rect.width() - 140.0).clamp(160.0, 520.0);
    let bar_rect = Rect::from_min_size(Pos2::new(tx, rect.bottom() - 36.0), Vec2::new(bar_w, 9.0));
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(5), rgba(theme.bg, 0.85));
    let fw = (bar_w * lvl.progress).max(4.0);
    ui.painter().rect_filled(
        Rect::from_min_size(bar_rect.min, Vec2::new(fw, 9.0)),
        CornerRadius::same(5),
        rgb(theme.accent),
    );
    ui.painter().text(
        Pos2::new(tx, rect.bottom() - 16.0),
        Align2::LEFT_CENTER,
        format!(
            "{} / {} XP to Level {}",
            lvl.xp_in_level,
            lvl.xp_needed_for_next,
            lvl.level + 1
        ),
        mono_font(10.0),
        rgb(theme.accent),
    );
}

fn draw_kpi_card(
    ui: &mut Ui,
    w: f32,
    label: &str,
    value: &str,
    sub: &str,
    accent: [u8; 3],
    theme: &ThemeConfig,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 82.0), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(12),
        rgba(theme.surface, 0.78),
        Stroke::new(1.0, rgba(accent, 0.36)),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.top() + 20.0),
        Align2::LEFT_CENTER,
        label,
        mono_font(9.5),
        rgb(accent),
    );
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.top() + 44.0),
        Align2::LEFT_CENTER,
        value,
        semi_font(20.0),
        rgb(theme.text),
    );
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.bottom() - 16.0),
        Align2::LEFT_CENTER,
        sub,
        body_font(10.5),
        rgb(theme.text_muted),
    );
}

fn draw_evolving_badge_card(
    ui: &mut Ui,
    def: &crate::progression::EvolvingBadgeDef,
    snap: &EvalSnapshot,
    pinned: bool,
    w: f32,
    theme: &ThemeConfig,
) -> egui::Response {
    let (tier, val, next_goal, prog) = snap.badge_status(def);
    let col = tier.color_rgb();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 96.0), Sense::click());
    ui.painter().rect(
        rect,
        CornerRadius::same(12),
        if tier == BadgeTier::Locked {
            rgba(theme.surface_elevated, 0.4)
        } else {
            rgba(col, 0.11)
        },
        Stroke::new(
            if pinned { 1.6 } else { 1.0 },
            if resp.hovered() {
                rgb(theme.accent)
            } else {
                rgba(
                    col,
                    if tier == BadgeTier::Locked {
                        0.35
                    } else {
                        0.72
                    },
                )
            },
        ),
        egui::StrokeKind::Inside,
    );

    // Tier emblem circle
    let c = Pos2::new(rect.left() + 30.0, rect.top() + 38.0);
    ui.painter().circle_filled(c, 19.0, rgba(theme.bg, 0.85));
    ui.painter()
        .circle_stroke(c, 19.0, Stroke::new(2.2, rgb(col)));
    ui.painter().text(
        c,
        Align2::CENTER_CENTER,
        def.short_glyph,
        mono_font(9.5),
        rgb(col),
    );

    let tx = rect.left() + 58.0;
    ui.painter().text(
        Pos2::new(tx, rect.top() + 22.0),
        Align2::LEFT_CENTER,
        def.name,
        semi_font(13.0),
        rgb(theme.text),
    );
    ui.painter().text(
        Pos2::new(tx, rect.top() + 40.0),
        Align2::LEFT_CENTER,
        format!(
            "{} · {}",
            tier.label().to_uppercase(),
            if pinned { "PINNED" } else { "TAP TO PIN" }
        ),
        mono_font(9.0),
        rgb(col),
    );
    ui.painter().text(
        Pos2::new(tx, rect.top() + 56.0),
        Align2::LEFT_CENTER,
        format!("{val} / {next_goal}"),
        mono_font(10.0),
        rgb(theme.text_muted),
    );

    let bar = Rect::from_min_size(
        Pos2::new(rect.left() + 14.0, rect.bottom() - 16.0),
        Vec2::new(rect.width() - 28.0, 5.0),
    );
    ui.painter()
        .rect_filled(bar, CornerRadius::same(3), rgba(theme.bg, 0.75));
    ui.painter().rect_filled(
        Rect::from_min_size(bar.min, Vec2::new((bar.width() * prog).max(2.0), 5.0)),
        CornerRadius::same(3),
        rgb(col),
    );
    resp.on_hover_text(def.description)
}

fn unlock_chip(
    ui: &mut Ui,
    name: &str,
    req: &str,
    unlocked: bool,
    color: [u8; 3],
    theme: &ThemeConfig,
) {
    let fg = if unlocked { color } else { theme.text_muted };
    let status = if unlocked { "OPEN" } else { "LOCKED" };
    let req_text = format!("({req})");
    let status_font = mono_font(9.0);
    let name_font = semi_font(11.5);
    let req_font = mono_font(9.5);

    // Measure the chip content so the parent horizontal_wrapped layout can wrap
    // chips to the next row instead of clipping them at the right edge.
    let status_galley =
        ui.painter()
            .layout_no_wrap(status.to_owned(), status_font.clone(), Color32::WHITE);
    let name_galley =
        ui.painter()
            .layout_no_wrap(name.to_owned(), name_font.clone(), Color32::WHITE);
    let req_galley =
        ui.painter()
            .layout_no_wrap(req_text.clone(), req_font.clone(), Color32::WHITE);
    let status_w = status_galley.size().x;
    let name_w = name_galley.size().x;
    let req_w = req_galley.size().x;
    let row_h = status_galley
        .size()
        .y
        .max(name_galley.size().y)
        .max(req_galley.size().y);
    let chip_w = status_w + name_w + req_w + ui.spacing().item_spacing.x * 2.0 + 22.0;
    let chip_h = row_h + 14.0;

    ui.allocate_ui_with_layout(
        Vec2::new(chip_w, chip_h),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            egui::Frame::new()
                .fill(if unlocked {
                    rgba(color, 0.14)
                } else {
                    rgba(theme.surface_elevated, 0.42)
                })
                .stroke(Stroke::new(
                    1.0,
                    if unlocked {
                        rgba(color, 0.65)
                    } else {
                        rgba(theme.border, 0.35)
                    },
                ))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(status).font(status_font).color(rgb(fg)));
                        ui.label(RichText::new(name).font(name_font).color(if unlocked {
                            rgb(theme.text)
                        } else {
                            rgb(theme.text_muted)
                        }));
                        ui.label(
                            RichText::new(req_text)
                                .font(req_font)
                                .color(rgb(theme.text_muted)),
                        );
                    });
                });
        },
    );
}
