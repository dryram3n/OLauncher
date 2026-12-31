use crate::models::{GameEntry, ThemeConfig};
use crate::progression::theme_requirement;
use crate::theme::{all_builtin_presets, all_unlockable_presets, rgb, rgba};
use crate::ui::components::{body_font, mono_font, semi_font};
use eframe::egui::{self, Color32, CornerRadius, Key, RichText, Stroke, Vec2};

// ---------------- GLOBAL COMMAND PALETTE (Ctrl+K) ----------------

#[derive(Debug, Clone)]
pub enum PaletteAction {
    None,
    Close,
    LaunchGame(String),
    InspectGame(String),
    SwitchTab(PaletteTab),
    OpenRoulette,
    TriggerRescan,
    TriggerBackfill,
    TriggerSyncAchievements,
    ApplyTheme(String),
    ExportProfileCard,
}

#[derive(Debug, Clone, Copy)]
pub enum PaletteTab {
    Library,
    Immersive,
    Profile,
    DriveRadar,
    Overlay,
    Settings,
}

struct PaletteRow {
    category: &'static str,
    title: String,
    subtitle: String,
    accent: [u8; 3],
    action: PaletteAction,
}

#[allow(clippy::too_many_arguments)]
pub fn render_command_palette(
    ctx: &egui::Context,
    query: &mut String,
    selected_idx: &mut usize,
    games: &[GameEntry],
    theme: &ThemeConfig,
    level: u32,
    best_streak: u32,
    unlocked_achievements: usize,
) -> PaletteAction {
    let mut result = PaletteAction::None;

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        return PaletteAction::Close;
    }

    let q = query.trim().to_ascii_lowercase();
    let mut rows: Vec<PaletteRow> = Vec::new();

    // Quick actions
    let builtins: &[(&str, &str, &str, [u8; 3], PaletteAction)] = &[
        (
            "ACTION",
            "Spin Game Roulette",
            "Mood & time-budget picker",
            theme.accent,
            PaletteAction::OpenRoulette,
        ),
        (
            "ACTION",
            "Rescan All Drives",
            "Refresh Steam, launchers, ViceLauncher & standalone",
            theme.accent_secondary,
            PaletteAction::TriggerRescan,
        ),
        (
            "VIEW",
            "Open Immersive Mode",
            "Fullscreen Big Picture / controller UI",
            [128, 224, 255],
            PaletteAction::SwitchTab(PaletteTab::Immersive),
        ),
        (
            "VIEW",
            "Open Drive Radar",
            "Storage breakdown, Dust Collectors & Move to Drive",
            [246, 198, 86],
            PaletteAction::SwitchTab(PaletteTab::DriveRadar),
        ),
        (
            "VIEW",
            "Open Profile Studio",
            "XP, Heatmap, Badges & Achievements",
            [188, 138, 255],
            PaletteAction::SwitchTab(PaletteTab::Profile),
        ),
        (
            "VIEW",
            "Open In-Game Overlay (Beta)",
            "FPS counter, frame gen, upscaler, specs, tips & lookups",
            theme.accent_secondary,
            PaletteAction::SwitchTab(PaletteTab::Overlay),
        ),
        (
            "VIEW",
            "Open Settings",
            "Themes, Vulkan/DX12, Tray, Audio & Style Packs",
            theme.text_muted,
            PaletteAction::SwitchTab(PaletteTab::Settings),
        ),
        (
            "VIEW",
            "Back to Library",
            "Unified game grid & filters",
            theme.accent,
            PaletteAction::SwitchTab(PaletteTab::Library),
        ),
        (
            "ACTION",
            "Backfill Missing Artwork",
            "Fetch Steam CDN & Wikipedia covers",
            [86, 236, 158],
            PaletteAction::TriggerBackfill,
        ),
        (
            "ACTION",
            "Sync External Achievements",
            "Pull Steam Web API achievements & playtime",
            [102, 192, 244],
            PaletteAction::TriggerSyncAchievements,
        ),
        (
            "ACTION",
            "Export Shareable Profile Card (PNG)",
            "Save profile card to Pictures",
            [255, 132, 184],
            PaletteAction::ExportProfileCard,
        ),
    ];

    // Games first when query is non-empty, or top 6 recent games when empty
    let mut game_matches: Vec<&GameEntry> = games
        .iter()
        .filter(|g| !g.hidden)
        .filter(|g| {
            q.is_empty()
                || g.title.to_ascii_lowercase().contains(&q)
                || g.source.label().to_ascii_lowercase().contains(&q)
                || g.platform_tag
                    .as_deref()
                    .is_some_and(|t| t.to_ascii_lowercase().contains(&q))
        })
        .collect();
    game_matches.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.last_played_epoch.cmp(&a.last_played_epoch))
            .then_with(|| b.playtime_secs.cmp(&a.playtime_secs))
    });

    for g in game_matches
        .into_iter()
        .take(if q.is_empty() { 6 } else { 10 })
    {
        rows.push(PaletteRow {
            category: "PLAY",
            title: g.title.clone(),
            subtitle: format!(
                "{} · {} · {}",
                g.source.label(),
                g.format_playtime(),
                g.drive
            ),
            accent: g.source.badge_rgb(),
            action: PaletteAction::LaunchGame(g.id.clone()),
        });
        if !q.is_empty() {
            rows.push(PaletteRow {
                category: "INTEL",
                title: format!("Inspect: {}", g.title),
                subtitle: "Specs, live players, patch notes & achievements".to_string(),
                accent: theme.accent,
                action: PaletteAction::InspectGame(g.id.clone()),
            });
        }
    }

    for (cat, title, sub, acc, act) in builtins {
        if q.is_empty()
            || title.to_ascii_lowercase().contains(&q)
            || sub.to_ascii_lowercase().contains(&q)
            || cat.to_ascii_lowercase().contains(&q)
        {
            rows.push(PaletteRow {
                category: cat,
                title: (*title).to_string(),
                subtitle: (*sub).to_string(),
                accent: *acc,
                action: act.clone(),
            });
        }
    }

    // Theme presets: core themes plus unlocked reward themes
    if !q.is_empty() {
        let mut push_theme = |preset: &ThemeConfig| {
            let name = &preset.preset_name;
            if q.contains("theme") || name.to_ascii_lowercase().contains(&q) {
                let is_current = theme.preset_name.eq_ignore_ascii_case(name);
                rows.push(PaletteRow {
                    category: "THEME",
                    title: format!("Theme: {name}"),
                    subtitle: if is_current {
                        "Current color palette".to_string()
                    } else {
                        "Switch color palette instantly".to_string()
                    },
                    accent: preset.accent,
                    action: PaletteAction::ApplyTheme(name.clone()),
                });
            }
        };
        for (preset, _, _, _) in all_builtin_presets() {
            push_theme(preset);
        }
        for (preset, _, _, _) in all_unlockable_presets() {
            if theme_requirement(&preset.preset_name).is_met(
                level,
                best_streak,
                unlocked_achievements,
            ) {
                push_theme(preset);
            }
        }
    }

    if rows.is_empty() {
        *selected_idx = 0;
    } else if *selected_idx >= rows.len() {
        *selected_idx = rows.len() - 1;
    }

    if ctx.input(|i| i.key_pressed(Key::ArrowDown)) && !rows.is_empty() {
        *selected_idx = (*selected_idx + 1) % rows.len();
    }
    if ctx.input(|i| i.key_pressed(Key::ArrowUp)) && !rows.is_empty() {
        *selected_idx = (*selected_idx + rows.len() - 1) % rows.len();
    }
    if ctx.input(|i| i.key_pressed(Key::Enter))
        && let Some(row) = rows.get(*selected_idx)
    {
        return row.action.clone();
    }

    let mut keep_open = true;
    egui::Window::new("Command Palette")
        .id(egui::Id::unique("olauncher_cmd_palette"))
        .title_bar(false)
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(600.0, 440.0))
        .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 86.0))
        .frame(
            egui::Frame::new()
                .fill(rgba(theme.surface, 0.97))
                .stroke(Stroke::new(1.3, rgba(theme.accent, 0.72)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("CMD")
                        .font(mono_font(10.5))
                        .color(rgb(theme.accent)),
                );
                let resp = ui.add_sized(
                    Vec2::new(ui.available_width() - 48.0, 28.0),
                    egui::TextEdit::singleline(query)
                        .hint_text(
                            "Type a game, theme, view, or action... (Enter to run, Esc to close)",
                        )
                        .font(body_font(13.0)),
                );
                resp.request_focus();
                if ui.small_button("Esc").clicked() {
                    result = PaletteAction::Close;
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .max_height(356.0)
                .show(ui, |ui| {
                    if rows.is_empty() {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("No matching commands or games.")
                                    .font(body_font(12.5))
                                    .color(rgb(theme.text_muted)),
                            );
                        });
                        return;
                    }
                    for (idx, row) in rows.iter().enumerate() {
                        let is_sel = idx == *selected_idx;
                        let fill = if is_sel {
                            rgba(row.accent, 0.16)
                        } else {
                            Color32::TRANSPARENT
                        };
                        let stroke = if is_sel {
                            Stroke::new(1.0, rgba(row.accent, 0.55))
                        } else {
                            Stroke::NONE
                        };
                        let frame_resp = egui::Frame::new()
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{:<6}", row.category))
                                            .font(mono_font(9.5))
                                            .color(rgb(row.accent)),
                                    );
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(&row.title)
                                                .font(semi_font(12.5))
                                                .color(rgb(theme.text)),
                                        );
                                        ui.label(
                                            RichText::new(&row.subtitle)
                                                .font(body_font(10.5))
                                                .color(rgb(theme.text_muted)),
                                        );
                                    });
                                });
                            });
                        let interact = frame_resp.response.interact(egui::Sense::click());
                        if interact.hovered() {
                            *selected_idx = idx;
                        }
                        if interact.clicked() {
                            result = row.action.clone();
                        }
                    }
                });
        });

    if !keep_open && matches!(result, PaletteAction::None) {
        result = PaletteAction::Close;
    }
    result
}

// ---------------- "WHAT SHOULD I PLAY?" MOOD & TIME-BUDGET ROULETTE ----------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouletteMood {
    Any,
    QuickSession,
    StoryDeep,
    UnplayedBacklog,
    Favorites,
    BigDownloads,
}

impl RouletteMood {
    pub const ALL: &'static [RouletteMood] = &[
        RouletteMood::Any,
        RouletteMood::QuickSession,
        RouletteMood::StoryDeep,
        RouletteMood::UnplayedBacklog,
        RouletteMood::Favorites,
        RouletteMood::BigDownloads,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RouletteMood::Any => "Anything",
            RouletteMood::QuickSession => "Quick 15m",
            RouletteMood::StoryDeep => "1-2h Session",
            RouletteMood::UnplayedBacklog => "Unplayed",
            RouletteMood::Favorites => "Favorites",
            RouletteMood::BigDownloads => "Heavyweight (30GB+)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RouletteState {
    pub open: bool,
    pub mood: RouletteMood,
    pub spinning: bool,
    pub spin_progress: f32,
    pub spin_seed: u64,
    pub last_tick_slot: usize,
    pub picked_game_id: Option<String>,
}

impl Default for RouletteState {
    fn default() -> Self {
        Self {
            open: false,
            mood: RouletteMood::Any,
            spinning: false,
            spin_progress: 1.0,
            spin_seed: 1,
            last_tick_slot: 0,
            picked_game_id: None,
        }
    }
}

pub enum RouletteAction {
    None,
    Close,
    TickAudio,
    Launch(String),
    Inspect(String),
}

pub fn filter_roulette_pool(games: &[GameEntry], mood: RouletteMood) -> Vec<&GameEntry> {
    let pool: Vec<&GameEntry> = games
        .iter()
        .filter(|g| g.installed && !g.hidden)
        .filter(|g| match mood {
            RouletteMood::Any => true,
            RouletteMood::QuickSession => {
                g.size_bytes < 15 * 1024 * 1024 * 1024 || g.playtime_secs > 0
            }
            RouletteMood::StoryDeep => {
                g.size_bytes >= 12 * 1024 * 1024 * 1024 || g.playtime_secs >= 3600
            }
            RouletteMood::UnplayedBacklog => g.playtime_secs < 1800 && g.launch_count == 0,
            RouletteMood::Favorites => g.favorite || g.pinned,
            RouletteMood::BigDownloads => g.size_bytes >= 30 * 1024 * 1024 * 1024,
        })
        .collect();
    pool
}

pub fn render_roulette_modal(
    ctx: &egui::Context,
    state: &mut RouletteState,
    games: &[GameEntry],
    theme: &ThemeConfig,
) -> RouletteAction {
    let mut act = RouletteAction::None;
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.open = false;
        return RouletteAction::Close;
    }

    let pool = filter_roulette_pool(games, state.mood);

    // Advance spin animation with cubic ease-out
    if state.spinning && !pool.is_empty() {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
        state.spin_progress = (state.spin_progress + dt * 0.72).min(1.0);
        let eased = 1.0 - (1.0 - state.spin_progress).powi(3);
        let total_steps = 22usize + (state.spin_seed as usize % 13);
        let slot = ((eased * total_steps as f32) as usize + state.spin_seed as usize) % pool.len();
        if slot != state.last_tick_slot {
            state.last_tick_slot = slot;
            act = RouletteAction::TickAudio;
        }
        state.picked_game_id = Some(pool[slot].id.clone());
        if state.spin_progress >= 1.0 {
            state.spinning = false;
        } else {
            ctx.request_repaint();
        }
    }

    let mut keep_open = true;
    egui::Window::new("What Should I Play? - Game Roulette")
        .id(egui::Id::unique("olauncher_roulette_modal"))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(540.0, 340.0))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            egui::Frame::new()
                .fill(rgba(theme.surface, 0.96))
                .stroke(Stroke::new(1.3, rgba(theme.accent, 0.65)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(18)),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new("MOOD & TIME BUDGET")
                    .font(mono_font(10.0))
                    .color(rgb(theme.accent)),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for mood in RouletteMood::ALL {
                    let selected = state.mood == *mood;
                    if ui.selectable_label(selected, mood.label()).clicked() && state.mood != *mood
                    {
                        state.mood = *mood;
                        state.spinning = false;
                        state.spin_progress = 1.0;
                        state.picked_game_id = None;
                    }
                }
            });

            ui.add_space(14.0);

            let picked = state
                .picked_game_id
                .as_deref()
                .and_then(|id| pool.iter().copied().find(|g| g.id == id))
                .or_else(|| pool.first().copied());

            egui::Frame::new()
                .fill(rgba(theme.surface_elevated, 0.72))
                .stroke(Stroke::new(
                    1.2,
                    rgba(
                        if state.spinning {
                            theme.accent_secondary
                        } else {
                            theme.accent
                        },
                        0.7,
                    ),
                ))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        if let Some(g) = picked {
                            ui.label(
                                RichText::new(if state.spinning {
                                    "SPINNING..."
                                } else {
                                    "TONIGHT'S PICK"
                                })
                                .font(mono_font(10.0))
                                .color(rgb(if state.spinning {
                                    theme.accent_secondary
                                } else {
                                    theme.accent
                                })),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(&g.title)
                                    .font(semi_font(22.0))
                                    .color(rgb(theme.text)),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{}  ·  {}  ·  {}  ·  {}",
                                    g.source.label(),
                                    g.format_playtime(),
                                    g.format_size(),
                                    g.drive
                                ))
                                .font(mono_font(10.5))
                                .color(rgb(theme.text_muted)),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    "No installed games match this mood. Pick another mood.",
                                )
                                .font(body_font(13.0))
                                .color(rgb(theme.text_muted)),
                            );
                        }
                    });
                });

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                let spin_btn = egui::Button::new(
                    RichText::new(if state.spinning {
                        "Spinning..."
                    } else {
                        "Spin Roulette"
                    })
                    .font(semi_font(13.0))
                    .color(rgb(theme.bg)),
                )
                .fill(rgb(theme.accent))
                .min_size(Vec2::new(148.0, 34.0));
                if ui
                    .add_enabled(!state.spinning && !pool.is_empty(), spin_btn)
                    .clicked()
                {
                    state.spinning = true;
                    state.spin_progress = 0.0;
                    state.spin_seed = state
                        .spin_seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(crate::storage::now_epoch() ^ 0x9E37_79B9);
                    ctx.request_repaint();
                }

                if let Some(g) = picked
                    && !state.spinning
                {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Play Now").font(semi_font(13.0)))
                                .min_size(Vec2::new(110.0, 34.0)),
                        )
                        .clicked()
                    {
                        act = RouletteAction::Launch(g.id.clone());
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("? Intel").font(body_font(12.0)))
                                .min_size(Vec2::new(82.0, 34.0)),
                        )
                        .clicked()
                    {
                        act = RouletteAction::Inspect(g.id.clone());
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "Pool size: {} {}",
                    pool.len(),
                    if pool.len() == 1 {
                        "installed game"
                    } else {
                        "installed games"
                    }
                ))
                .font(mono_font(9.5))
                .color(rgb(theme.text_muted)),
            );
        });

    if !keep_open {
        state.open = false;
        return RouletteAction::Close;
    }
    act
}
