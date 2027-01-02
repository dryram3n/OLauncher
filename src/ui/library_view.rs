use crate::artwork::ArtManager;
use crate::models::{
    AppConfig, DriveInfo, GameEntry, GameSource, LibraryViewTab, SortMode, ViewDensity,
};
use crate::storage::format_bytes;
use crate::theme::{mix_rgb, rgb, rgba};
use crate::ui::components::{
    IconKind, body_font, draw_cover_art, icon_button, mono_font, paint_icon, pill_button,
    render_game_card, render_game_row, semi_font,
};
use eframe::egui::{self, Align2, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct SidebarStats {
    pub source_counts: HashMap<GameSource, usize>,
    pub drive_counts: HashMap<String, usize>,
    pub collection_counts: HashMap<String, usize>,
    pub active_sources: Vec<GameSource>,
    pub fav_count: usize,
    pub pin_count: usize,
    pub emu_count: usize,
    pub hidden_count: usize,
    pub recent_count: usize,
    pub visible_count: usize,
    pub offline_count: usize,
    pub missing_art_count: usize,
}

impl SidebarStats {
    pub fn compute(games: &[GameEntry]) -> Self {
        let mut s = Self::default();
        for g in games {
            if !g.installed {
                s.offline_count += 1;
            }
            if crate::backfill::needs_art(g) {
                s.missing_art_count += 1;
            }
            if g.hidden {
                s.hidden_count += 1;
                continue;
            }
            s.visible_count += 1;
            *s.source_counts.entry(g.source).or_default() += 1;
            if !g.drive.is_empty() {
                *s.drive_counts.entry(g.drive.clone()).or_default() += 1;
            }
            for cid in &g.collections {
                *s.collection_counts.entry(cid.clone()).or_default() += 1;
            }
            if g.favorite {
                s.fav_count += 1;
            }
            if g.pinned {
                s.pin_count += 1;
            }
            if g.source == GameSource::Emulator {
                s.emu_count += 1;
            }
            if g.last_played_epoch > 0 {
                s.recent_count += 1;
            }
        }
        s.active_sources = GameSource::ALL
            .iter()
            .copied()
            .filter(|src| s.source_counts.get(src).copied().unwrap_or(0) > 0)
            .collect();
        s
    }
}

#[derive(Default)]
pub struct LibraryActions {
    pub select_game: Option<String>,
    pub launch_game: Option<String>,
    pub toggle_fav: Option<String>,
    pub toggle_pin: Option<String>,
    pub toggle_hide: Option<String>,
    pub open_folder: Option<String>,
    pub open_detail: Option<String>,
    pub open_info: Option<String>,
    pub open_cleanup: Option<String>,
    pub fetch_sgdb: Option<String>,
    pub start_scan: bool,
    pub start_backfill: bool,
    pub open_add_game: bool,
    pub open_add_collection: bool,
    pub delete_collection: Option<String>,
    pub open_smart_playlist_builder: bool,
    pub delete_smart_playlist: Option<String>,
    pub hovered_game_id: Option<String>,
    pub sound_filter: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QuickFilter {
    All,
    Unplayed,
    Played,
    HasArt,
    HighConfidence,
}

impl QuickFilter {
    pub const ALL: &'static [QuickFilter] = &[
        QuickFilter::All,
        QuickFilter::Unplayed,
        QuickFilter::Played,
        QuickFilter::HasArt,
        QuickFilter::HighConfidence,
    ];

    pub fn label(self) -> &'static str {
        match self {
            QuickFilter::All => "All",
            QuickFilter::Unplayed => "Unplayed",
            QuickFilter::Played => "Played",
            QuickFilter::HasArt => "With Art",
            QuickFilter::HighConfidence => "Verified",
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_sidebar(
    ui: &mut Ui,
    config: &AppConfig,
    stats: &SidebarStats,
    smart_playlist_counts: &[(String, usize)],
    drives: &[DriveInfo],
    active_tab: &mut LibraryViewTab,
    actions: &mut LibraryActions,
) {
    let theme = &config.theme;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            sidebar_heading(ui, "LIBRARY", theme);
            sidebar_item(
                ui,
                "All Games",
                stats.visible_count,
                *active_tab == LibraryViewTab::All,
                None,
                theme,
                || {
                    *active_tab = LibraryViewTab::All;
                },
            );
            sidebar_item(
                ui,
                "Favorites",
                stats.fav_count,
                *active_tab == LibraryViewTab::Favorites,
                Some([250, 206, 86]),
                theme,
                || {
                    *active_tab = LibraryViewTab::Favorites;
                },
            );
            sidebar_item(
                ui,
                "Pinned",
                stats.pin_count,
                *active_tab == LibraryViewTab::Pinned,
                Some(theme.accent),
                theme,
                || {
                    *active_tab = LibraryViewTab::Pinned;
                },
            );
            sidebar_item(
                ui,
                "Recently Played",
                stats.recent_count,
                *active_tab == LibraryViewTab::Recent,
                None,
                theme,
                || {
                    *active_tab = LibraryViewTab::Recent;
                },
            );
            sidebar_item(
                ui,
                "Play Next",
                config.play_next_queue.len(),
                *active_tab == LibraryViewTab::PlayNext,
                Some(theme.accent_secondary),
                theme,
                || {
                    *active_tab = LibraryViewTab::PlayNext;
                },
            );
            if stats.emu_count > 0 {
                sidebar_item(
                    ui,
                    "Emulators & ROMs",
                    stats.emu_count,
                    *active_tab == LibraryViewTab::Emulators,
                    Some(GameSource::Emulator.badge_rgb()),
                    theme,
                    || {
                        *active_tab = LibraryViewTab::Emulators;
                    },
                );
            }
            if stats.hidden_count > 0 {
                sidebar_item(
                    ui,
                    "Hidden",
                    stats.hidden_count,
                    *active_tab == LibraryViewTab::Hidden,
                    None,
                    theme,
                    || {
                        *active_tab = LibraryViewTab::Hidden;
                    },
                );
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                sidebar_heading(ui, "COLLECTIONS", theme);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, IconKind::Plus, "New collection", 20.0, false, theme)
                        .clicked()
                    {
                        actions.open_add_collection = true;
                    }
                });
            });
            for col in &config.collections {
                let count = stats.collection_counts.get(&col.id).copied().unwrap_or(0);
                let dot = crate::theme::parse_hex_color(&col.color_hex);
                let is_active = *active_tab == LibraryViewTab::Collection(col.id.clone());
                let resp = sidebar_item_resp(ui, &col.name, count, is_active, dot, theme);
                if resp.clicked() {
                    *active_tab = LibraryViewTab::Collection(col.id.clone());
                }
                resp.context_menu(|ui| {
                    if ui.button("Delete Collection").clicked() {
                        actions.delete_collection = Some(col.id.clone());
                        ui.close();
                    }
                });
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                sidebar_heading(ui, "SMART PLAYLISTS", theme);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        IconKind::Plus,
                        "New smart playlist",
                        20.0,
                        false,
                        theme,
                    )
                    .clicked()
                    {
                        actions.open_smart_playlist_builder = true;
                    }
                });
            });
            for sp in &config.smart_playlists {
                let count = smart_playlist_counts
                    .iter()
                    .find(|(id, _)| id == &sp.id)
                    .map(|(_, c)| *c)
                    .unwrap_or(0);
                let is_active = *active_tab == LibraryViewTab::SmartPlaylist(sp.id.clone());
                let resp = sidebar_item_resp(
                    ui,
                    &sp.name,
                    count,
                    is_active,
                    Some(theme.accent_secondary),
                    theme,
                );
                if resp.clicked() {
                    *active_tab = LibraryViewTab::SmartPlaylist(sp.id.clone());
                }
                if !sp.builtin {
                    resp.context_menu(|ui| {
                        if ui.button("Delete Smart Playlist").clicked() {
                            actions.delete_smart_playlist = Some(sp.id.clone());
                            ui.close();
                        }
                    });
                }
            }

            if !stats.active_sources.is_empty() {
                ui.add_space(12.0);
                sidebar_heading(ui, "SOURCES", theme);
                for &src in &stats.active_sources {
                    let count = stats.source_counts.get(&src).copied().unwrap_or(0);
                    let is_active = *active_tab == LibraryViewTab::Source(src);
                    sidebar_item(
                        ui,
                        src.label(),
                        count,
                        is_active,
                        Some(src.badge_rgb()),
                        theme,
                        || {
                            *active_tab = LibraryViewTab::Source(src);
                        },
                    );
                }
            }

            if !drives.is_empty() {
                ui.add_space(12.0);
                sidebar_heading(ui, "DRIVES", theme);
                for d in drives {
                    let count = stats.drive_counts.get(&d.letter).copied().unwrap_or(0);
                    let is_active = *active_tab == LibraryViewTab::Drive(d.letter.clone());
                    let used = d.total_bytes.saturating_sub(d.free_bytes);
                    let frac = if d.total_bytes > 0 {
                        (used as f32 / d.total_bytes as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (rect, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
                    let bg = if is_active {
                        rgba(theme.accent, 0.16)
                    } else if resp.hovered() {
                        rgba(theme.surface_elevated, 0.72)
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
                    if is_active {
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                rect.left_top() + Vec2::new(0.0, 7.0),
                                Vec2::new(2.5, 22.0),
                            ),
                            CornerRadius::same(2),
                            rgb(theme.accent),
                        );
                    }
                    ui.painter().text(
                        Pos2::new(rect.left() + 10.0, rect.top() + 12.0),
                        Align2::LEFT_CENTER,
                        format!("{} {}", d.letter, d.label),
                        body_font(11.8),
                        if is_active {
                            rgb(theme.text)
                        } else {
                            rgb(theme.text_muted)
                        },
                    );
                    ui.painter().text(
                        Pos2::new(rect.right() - 8.0, rect.top() + 12.0),
                        Align2::RIGHT_CENTER,
                        format!("{count}"),
                        mono_font(10.5),
                        rgb(theme.text_muted),
                    );
                    let bar_bg = Rect::from_min_size(
                        Pos2::new(rect.left() + 10.0, rect.bottom() - 9.0),
                        Vec2::new(rect.width() - 18.0, 3.0),
                    );
                    ui.painter().rect_filled(
                        bar_bg,
                        CornerRadius::same(2),
                        rgba(theme.border, 0.35),
                    );
                    let fill_w = (bar_bg.width() * frac).max(2.0);
                    ui.painter().rect_filled(
                        Rect::from_min_size(bar_bg.min, Vec2::new(fill_w, 3.0)),
                        CornerRadius::same(2),
                        if frac > 0.88 {
                            rgb([244, 118, 102])
                        } else {
                            rgb(theme.accent)
                        },
                    );
                    if resp.clicked() {
                        *active_tab = LibraryViewTab::Drive(d.letter.clone());
                    }
                    resp.on_hover_text(format!(
                        "{} free of {}",
                        format_bytes(d.free_bytes),
                        format_bytes(d.total_bytes)
                    ));
                }
            }
            ui.add_space(16.0);
        });
}

fn sidebar_heading(ui: &mut Ui, text: &str, theme: &crate::models::ThemeConfig) {
    ui.label(
        RichText::new(text)
            .font(mono_font(10.0))
            .color(rgba(theme.text_muted, 0.8)),
    );
}

fn sidebar_item(
    ui: &mut Ui,
    label: &str,
    count: usize,
    active: bool,
    dot_rgb: Option<[u8; 3]>,
    theme: &crate::models::ThemeConfig,
    on_click: impl FnOnce(),
) {
    if sidebar_item_resp(ui, label, count, active, dot_rgb, theme).clicked() {
        on_click();
    }
}

fn sidebar_item_resp(
    ui: &mut Ui,
    label: &str,
    count: usize,
    active: bool,
    dot_rgb: Option<[u8; 3]>,
    theme: &crate::models::ThemeConfig,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), rgba(theme.accent, 0.16));
        ui.painter().rect_filled(
            Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 6.0), Vec2::new(2.5, 16.0)),
            CornerRadius::same(2),
            rgb(theme.accent),
        );
    } else if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(8),
            rgba(theme.surface_elevated, 0.72),
        );
    }

    let mut tx = rect.left() + 10.0;
    if let Some(d) = dot_rgb {
        ui.painter()
            .circle_filled(Pos2::new(tx + 3.0, rect.center().y), 3.2, rgb(d));
        tx += 12.0;
    }
    let text_clip = ui.painter().with_clip_rect(Rect::from_min_max(
        Pos2::new(tx, rect.top()),
        Pos2::new((rect.right() - 32.0).max(tx + 12.0), rect.bottom()),
    ));
    text_clip.text(
        Pos2::new(tx, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        if active {
            semi_font(12.2)
        } else {
            body_font(12.2)
        },
        if active || resp.hovered() {
            rgb(theme.text)
        } else {
            rgb(mix_rgb(theme.text, theme.text_muted, 0.55))
        },
    );
    ui.painter().text(
        Pos2::new(rect.right() - 8.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{count}"),
        mono_font(10.5),
        if active {
            rgb(theme.accent)
        } else {
            rgba(theme.text_muted, 0.72)
        },
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    resp
}

#[allow(clippy::too_many_arguments)]
pub fn render_library_main(
    ui: &mut Ui,
    config: &mut AppConfig,
    filtered_indices: &[usize],
    games: &[GameEntry],
    selected_id: Option<&str>,
    running_ids: &HashSet<String>,
    search_query: &mut String,
    search_focus_req: &mut bool,
    quick_filter: &mut QuickFilter,
    is_scanning: bool,
    is_backfilling: bool,
    art: &mut ArtManager,
    actions: &mut LibraryActions,
) {
    let theme = config.theme.clone();

    // Filter toolbar (wraps cleanly on narrow windows like 860x560)
    ui.horizontal_wrapped(|ui| {
        let search_w = (ui.available_width() * 0.36).clamp(150.0, 340.0);
        let search_box = egui::Frame::new()
            .fill(rgba(theme.surface, theme.surface_opacity.clamp(0.35, 1.0)))
            .stroke(Stroke::new(1.0, rgba(theme.border, theme.border_opacity)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(10, 5));
        search_box.show(ui, |ui| {
            ui.horizontal(|ui| {
                let (irec, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                paint_icon(
                    ui.painter(),
                    irec.center(),
                    13.0,
                    IconKind::Search,
                    rgb(theme.text_muted),
                );
                let te = ui.add(
                    egui::TextEdit::singleline(search_query)
                        .hint_text("Search... (Ctrl+F / Ctrl+K)")
                        .frame(egui::Frame::NONE)
                        .desired_width((search_w - 46.0).max(90.0)),
                );
                if *search_focus_req {
                    te.request_focus();
                    *search_focus_req = false;
                }
                if !search_query.is_empty()
                    && icon_button(ui, IconKind::Close, "Clear search", 18.0, false, &theme)
                        .clicked()
                {
                    search_query.clear();
                }
            });
        });

        // Sort combo
        egui::ComboBox::from_id_salt("library_sort_combo")
            .selected_text(config.sort_mode.label())
            .width(136.0)
            .show_ui(ui, |ui| {
                for &m in SortMode::ALL {
                    if ui
                        .selectable_value(&mut config.sort_mode, m, m.label())
                        .clicked()
                    {
                        ui.close();
                    }
                }
            });

        // Density segmented icons + rescan/add
        for &d in ViewDensity::ALL {
            let active = config.density == d;
            let ic = match d {
                ViewDensity::List => IconKind::List,
                ViewDensity::Compact => IconKind::Grid,
                ViewDensity::Comfortable => IconKind::Layers,
                ViewDensity::Showcase => IconKind::Sparkles,
            };
            if icon_button(ui, ic, d.label(), 28.0, active, &theme).clicked() {
                config.density = d;
                config.card_width = match d {
                    ViewDensity::Compact => 142.0,
                    ViewDensity::Comfortable => 178.0,
                    ViewDensity::Showcase => 226.0,
                    ViewDensity::List => config.card_width,
                };
            }
        }
        if icon_button(
            ui,
            IconKind::Refresh,
            if is_scanning {
                "Scan in progress..."
            } else {
                "Rescan all drives (Ctrl+R)"
            },
            28.0,
            is_scanning,
            &theme,
        )
        .clicked()
            && !is_scanning
        {
            actions.start_scan = true;
        }
        if icon_button(
            ui,
            IconKind::Palette,
            if is_backfilling {
                "Backfilling missing artwork..."
            } else {
                "Backfill missing game images"
            },
            28.0,
            is_backfilling,
            &theme,
        )
        .clicked()
            && !is_backfilling
        {
            actions.start_backfill = true;
        }
        if icon_button(ui, IconKind::Plus, "Add game manually", 28.0, false, &theme).clicked() {
            actions.open_add_game = true;
        }
    });

    ui.add_space(6.0);
    // Quick filter chips + match count
    ui.horizontal(|ui| {
        for &qf in QuickFilter::ALL {
            if pill_button(ui, qf.label(), *quick_filter == qf, &theme, None).clicked() {
                *quick_filter = qf;
                actions.sound_filter = true;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    filtered_indices.len(),
                    if filtered_indices.len() == 1 {
                        "GAME"
                    } else {
                        "GAMES"
                    }
                ))
                .font(mono_font(10.5))
                .color(rgb(theme.text_muted)),
            );
        });
    });

    ui.add_space(8.0);

    // Optional Hero Spotlight banner above the virtualized scroll region
    if theme.show_hero_spotlight && !filtered_indices.is_empty() {
        let spot_idx = selected_id
            .and_then(|sid| {
                filtered_indices
                    .iter()
                    .copied()
                    .find(|&i| games[i].id == sid)
            })
            .unwrap_or(filtered_indices[0]);
        render_spotlight_banner(
            ui,
            &games[spot_idx],
            running_ids.contains(&games[spot_idx].id),
            art,
            &theme,
            actions,
        );
        ui.add_space(10.0);
    }

    if filtered_indices.is_empty() {
        render_empty_state(ui, games.is_empty(), is_scanning, &theme, actions);
        return;
    }

    if config.density == ViewDensity::List {
        // Virtualized row scroll: only visible rows are painted or request textures
        egui::ScrollArea::vertical()
            .id_salt("library_list_scroll")
            .auto_shrink([false, false])
            .show_rows(ui, 59.0, filtered_indices.len(), |ui, row_range| {
                for row_i in row_range {
                    let g = &games[filtered_indices[row_i]];
                    let res = render_game_row(
                        ui,
                        g,
                        selected_id == Some(g.id.as_str()),
                        running_ids.contains(&g.id),
                        config.show_info_button_on_cards,
                        art,
                        &theme,
                    );
                    apply_card_interaction(g, res, actions);
                }
            });
    } else {
        let avail_w = ui.available_width();
        let spacing = theme.card_spacing.clamp(8.0, 28.0);
        let target_w = config.card_width.clamp(124.0, 280.0);
        let cols = ((avail_w + spacing) / (target_w + spacing))
            .floor()
            .max(1.0) as usize;
        let card_w = ((avail_w - spacing * (cols.saturating_sub(1) as f32)) / cols as f32)
            .floor()
            .max(118.0);
        let card_h = (card_w * 1.48).round();
        let row_h = card_h + spacing;
        let total_rows = filtered_indices.len().div_ceil(cols);

        // Virtualized grid rows: smooth at 60+ FPS even with 1,000+ games
        egui::ScrollArea::vertical()
            .id_salt("library_grid_scroll")
            .auto_shrink([false, false])
            .show_rows(ui, row_h, total_rows, |ui, row_range| {
                ui.add_space(4.0);
                for row_i in row_range {
                    let start = row_i * cols;
                    let end = (start + cols).min(filtered_indices.len());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = spacing;
                        for &idx in &filtered_indices[start..end] {
                            let g = &games[idx];
                            let res = render_game_card(
                                ui,
                                g,
                                card_w,
                                selected_id == Some(g.id.as_str()),
                                running_ids.contains(&g.id),
                                config.show_info_button_on_cards,
                                config.effects.card_hover_lift,
                                art,
                                &theme,
                            );
                            apply_card_interaction(g, res, actions);
                        }
                    });
                    ui.add_space(spacing * 0.5);
                }
            });
    }
}

fn apply_card_interaction(
    g: &GameEntry,
    res: crate::ui::components::CardInteraction,
    actions: &mut LibraryActions,
) {
    if res.hovered {
        actions.hovered_game_id = Some(g.id.clone());
    }
    if res.clicked {
        actions.select_game = Some(g.id.clone());
        actions.open_detail = Some(g.id.clone());
    }
    if res.open_detail {
        actions.select_game = Some(g.id.clone());
        actions.open_detail = Some(g.id.clone());
    }
    if res.fetch_art {
        actions.fetch_sgdb = Some(g.id.clone());
    }
    if res.play_clicked {
        actions.launch_game = Some(g.id.clone());
    }
    if res.fav_clicked {
        actions.toggle_fav = Some(g.id.clone());
    }
    if res.info_clicked {
        actions.select_game = Some(g.id.clone());
        actions.open_info = Some(g.id.clone());
    }
    if res.cleanup_clicked {
        actions.open_cleanup = Some(g.id.clone());
    }
    if res.toggle_pin {
        actions.toggle_pin = Some(g.id.clone());
    }
    if res.toggle_hide {
        actions.toggle_hide = Some(g.id.clone());
    }
    if res.open_folder {
        actions.open_folder = Some(g.id.clone());
    }
}

fn render_spotlight_banner(
    ui: &mut Ui,
    game: &GameEntry,
    running: bool,
    art: &mut ArtManager,
    theme: &crate::models::ThemeConfig,
    actions: &mut LibraryActions,
) {
    let h = 152.0;
    let w = ui.available_width();
    let (rect, _resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let cr = CornerRadius::same((theme.card_radius + 2.0).round().clamp(4.0, 24.0) as u8);

    // Base fill
    ui.painter().rect_filled(
        rect,
        cr,
        rgba(theme.surface_elevated, theme.surface_opacity.clamp(0.35, 0.96)),
    );

    // Hero background art faded nicely
    if let Some((tex, dom)) = art.get_hero(game) {
        let tex_sz = tex.resolution_vec2();
        let rect_aspect = rect.width() / rect.height().max(1.0);
        let tex_aspect = tex_sz.x / tex_sz.y.max(1.0);
        let uv = if tex_aspect > rect_aspect {
            let vis = rect_aspect / tex_aspect;
            let pad = (1.0 - vis) * 0.5;
            Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
        } else {
            let vis = tex_aspect / rect_aspect;
            let pad = (1.0 - vis) * 0.5;
            Rect::from_min_max(Pos2::new(0.0, pad), Pos2::new(1.0, 1.0 - pad))
        };
        ui.painter().add(egui::Shape::Rect(egui::epaint::RectShape {
            rect,
            corner_radius: cr,
            fill: egui::Color32::WHITE,
            stroke: Stroke::NONE,
            stroke_kind: egui::StrokeKind::Inside,
            round_to_pixels: None,
            blur_width: 0.0,
            angle: 0.0,
            brush: Some(std::sync::Arc::new(egui::epaint::Brush {
                fill_texture_id: tex.id(),
                uv,
            })),
        }));
        ui.painter().rect_filled(rect, cr, rgba(dom, 0.14));
    } else {
        ui.painter().circle_filled(
            Pos2::new(rect.right() - 120.0, rect.center().y),
            140.0,
            rgba(theme.accent, 0.10),
        );
    }

    // Smooth GPU vertex-color horizontal fade (zero seam, rich art on right, crisp dark behind text)
    {
        let mut mesh = egui::Mesh::default();
        let x_stops = [
            (rect.left() + 4.0, 232u8),
            (rect.left() + rect.width() * 0.36, 206u8),
            (rect.left() + rect.width() * 0.68, 108u8),
            (rect.right() - 2.0, 152u8),
        ];
        for &(sx, a) in &x_stops {
            let c = egui::Color32::from_rgba_unmultiplied(9, 10, 14, a);
            mesh.colored_vertex(Pos2::new(sx, rect.top() + 1.0), c);
            mesh.colored_vertex(Pos2::new(sx, rect.bottom() - 1.0), c);
        }
        for col in 0..3u32 {
            let i = col * 2;
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i + 1, i + 3, i + 2);
        }
        ui.painter().add(egui::Shape::mesh(mesh));
    }

    // Mini portrait card on left
    let cov_rect = Rect::from_min_size(
        rect.left_top() + Vec2::new(16.0, 16.0),
        Vec2::new(82.0, 120.0),
    );
    draw_cover_art(ui.painter(), cov_rect, game, art, 8.0, theme);
    ui.painter().rect_stroke(
        cov_rect,
        CornerRadius::same(8),
        Stroke::new(1.0, rgba(theme.border, 0.6)),
        egui::StrokeKind::Inside,
    );

    // Title & meta clipped neatly inside banner
    let x = cov_rect.right() + 20.0;
    let max_title_w = (rect.right() - x - 18.0).max(80.0);
    ui.painter().text(
        Pos2::new(x, rect.top() + 30.0),
        Align2::LEFT_CENTER,
        if game.installed {
            "SPOTLIGHT"
        } else {
            "OFFLINE DRIVE"
        },
        mono_font(10.0),
        if game.installed {
            rgb(theme.accent)
        } else {
            rgb([244, 174, 88])
        },
    );
    let t_clip = ui.painter().with_clip_rect(Rect::from_min_max(
        Pos2::new(x, rect.top() + 36.0),
        Pos2::new(x + max_title_w, rect.top() + 98.0),
    ));
    let drew_logo = if let Some(logo_tex) = art.get_logo(game) {
        let sz = logo_tex.resolution_vec2();
        if sz.x > 1.0 && sz.y > 1.0 {
            let max_h = 34.0;
            let max_w = max_title_w.min(280.0);
            let scale = (max_h / sz.y).min(max_w / sz.x);
            let lw = sz.x * scale;
            let lh = sz.y * scale;
            let logo_rect = Rect::from_min_size(
                Pos2::new(x, rect.top() + 56.0 - lh * 0.5),
                Vec2::new(lw, lh),
            );
            t_clip.rect_filled(
                logo_rect.expand2(Vec2::new(8.0, 4.0)),
                CornerRadius::same(8),
                rgba(theme.bg, 0.42),
            );
            t_clip.image(
                logo_tex.id(),
                logo_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            true
        } else {
            false
        }
    } else {
        false
    };
    if !drew_logo {
        t_clip.text(
            Pos2::new(x, rect.top() + 56.0),
            Align2::LEFT_CENTER,
            &game.title,
            semi_font(22.0),
            rgb(theme.text),
        );
    }
    let meta = format!(
        "{}  ·  {}  ·  {}  ·  {}",
        game.source.label(),
        if game.drive.is_empty() {
            "Virtual"
        } else {
            &game.drive
        },
        game.format_size(),
        game.format_playtime(),
    );
    t_clip.text(
        Pos2::new(x, rect.top() + 82.0),
        Align2::LEFT_CENTER,
        meta,
        body_font(12.0),
        rgb(theme.text_muted),
    );

    // Interactive Play + Details buttons (measured dynamically so icon & label never collide)
    let play_label = if running { "RELAUNCH" } else { "PLAY NOW" };
    let play_galley =
        ui.painter()
            .layout_no_wrap(play_label.to_string(), semi_font(11.5), rgb(theme.bg));
    let btn_w = (play_galley.size().x + 48.0).max(118.0);
    let btn_rect = Rect::from_min_size(Pos2::new(x, rect.bottom() - 46.0), Vec2::new(btn_w, 32.0));
    let btn_resp = ui.interact(btn_rect, egui::Id::unique("spot_play_btn"), Sense::click());
    let play_bg = if running {
        rgb([66, 224, 146])
    } else if btn_resp.hovered() {
        rgb(mix_rgb(theme.accent, [255, 255, 255], 0.18))
    } else {
        rgb(theme.accent)
    };
    if theme.glow_intensity > 0.01 {
        ui.painter().rect(
            btn_rect.expand(3.0),
            CornerRadius::same(19),
            egui::Color32::TRANSPARENT,
            Stroke::new(
                4.0,
                rgba(
                    theme.accent,
                    if btn_resp.hovered() { 0.34 } else { 0.16 } * theme.glow_intensity,
                ),
            ),
            egui::StrokeKind::Outside,
        );
    }
    ui.painter()
        .rect_filled(btn_rect, CornerRadius::same(16), play_bg);
    let group_w = 12.0 + 7.0 + play_galley.size().x;
    let gx = btn_rect.center().x - group_w * 0.5;
    paint_icon(
        ui.painter(),
        Pos2::new(gx + 6.0, btn_rect.center().y),
        12.0,
        IconKind::Play,
        rgb(theme.bg),
    );
    ui.painter().galley(
        Pos2::new(gx + 19.0, btn_rect.center().y - play_galley.size().y * 0.5),
        play_galley,
        rgb(theme.bg),
    );
    btn_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, play_label));
    if btn_resp.clicked() {
        actions.launch_game = Some(game.id.clone());
    }

    let det_rect = Rect::from_min_size(
        Pos2::new(btn_rect.right() + 10.0, rect.bottom() - 46.0),
        Vec2::new(88.0, 32.0),
    );
    let det_resp = ui.interact(det_rect, egui::Id::unique("spot_det_btn"), Sense::click());
    ui.painter().rect(
        det_rect,
        CornerRadius::same(16),
        if det_resp.hovered() {
            rgba(theme.surface_elevated, 0.96)
        } else {
            rgba(theme.surface, 0.72)
        },
        Stroke::new(
            1.0,
            rgba(theme.border, if det_resp.hovered() { 0.9 } else { 0.5 }),
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        det_rect.center(),
        Align2::CENTER_CENTER,
        "Details",
        semi_font(12.0),
        rgb(theme.text),
    );
    if det_resp.clicked() {
        actions.select_game = Some(game.id.clone());
        actions.open_detail = Some(game.id.clone());
    }

    let q_rect = Rect::from_center_size(
        Pos2::new(det_rect.right() + 24.0, det_rect.center().y),
        Vec2::splat(30.0),
    );
    let q_resp = ui.interact(q_rect, egui::Id::unique("spot_info_btn"), Sense::click());
    ui.painter().circle_filled(
        q_rect.center(),
        14.0,
        if q_resp.hovered() {
            rgba(theme.surface_elevated, 0.96)
        } else {
            rgba(theme.surface, 0.72)
        },
    );
    ui.painter().circle_stroke(
        q_rect.center(),
        14.0,
        Stroke::new(
            1.0,
            rgba(theme.accent, if q_resp.hovered() { 0.95 } else { 0.55 }),
        ),
    );
    ui.painter().text(
        q_rect.center(),
        Align2::CENTER_CENTER,
        "?",
        semi_font(13.0),
        if q_resp.hovered() {
            rgb(theme.accent)
        } else {
            rgb(theme.text)
        },
    );
    if q_resp
        .on_hover_text("Game Info: live players, specs, achievements")
        .clicked()
    {
        actions.open_info = Some(game.id.clone());
    }

    ui.painter().rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, rgba(theme.border, theme.border_opacity)),
        egui::StrokeKind::Inside,
    );
}

fn render_empty_state(
    ui: &mut Ui,
    library_truly_empty: bool,
    is_scanning: bool,
    theme: &crate::models::ThemeConfig,
    actions: &mut LibraryActions,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(70.0);
        let title = if is_scanning {
            "Scanning drives for games..."
        } else if library_truly_empty {
            "Your unified library is ready"
        } else {
            "No games match your current filter"
        };
        ui.label(RichText::new(title).font(semi_font(18.0)).color(rgb(theme.text)));
        ui.add_space(6.0);
        let sub = if is_scanning {
            "Inspecting Steam, Epic, GOG, Ubisoft, EA, Battle.net, Riot, Xbox, emulators, and standalone folders."
        } else if library_truly_empty {
            "Scan all drives to automatically detect every installed game, launcher, and emulator."
        } else {
            "Try clearing the search query or switching to All Games."
        };
        ui.label(RichText::new(sub).font(body_font(12.5)).color(rgb(theme.text_muted)));
        ui.add_space(16.0);
        if !is_scanning {
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 270.0).max(0.0) * 0.5);
                if ui.button("Scan All Drives").clicked() {
                    actions.start_scan = true;
                }
                if ui.button("Add Game Manually").clicked() {
                    actions.open_add_game = true;
                }
            });
        }
    });
}
