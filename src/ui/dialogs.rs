use crate::models::{Collection, GameEntry, GameSource, LaunchAction, ScanProgress, ThemeConfig};
use crate::scanner::drives::drive_letter_of_str;
use crate::storage::{fnv1a_hex, now_epoch};
use crate::theme::{rgb, rgba};
use crate::ui::components::{body_font, mono_font, semi_font};
use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

#[derive(Default)]
pub struct AddGameDraft {
    pub open: bool,
    pub title: String,
    pub exe_path: String,
    pub args: String,
    pub cover_path: String,
    pub tags: String,
}

impl AddGameDraft {
    pub fn build_entry(&self) -> Option<GameEntry> {
        let exe = self.exe_path.trim();
        let title = self.title.trim();
        if exe.is_empty() || title.is_empty() {
            return None;
        }
        let parent = std::path::Path::new(exe)
            .parent()
            .map(|p| p.to_string_lossy().to_string());
        let cover =
            (!self.cover_path.trim().is_empty()).then(|| self.cover_path.trim().to_string());
        let tags: Vec<String> = self
            .tags
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        Some(GameEntry {
            id: format!("custom_{}", fnv1a_hex(&format!("{title}:{exe}"))),
            sort_title: GameEntry::normalized_sort_title(title),
            title: title.to_string(),
            source: GameSource::Custom,
            install_dir: parent.clone(),
            exe_path: Some(exe.to_string()),
            drive: drive_letter_of_str(exe),
            // Store user arguments in custom_args only (not launch.args) so launch_game never duplicates them
            launch: LaunchAction::Executable {
                path: exe.to_string(),
                args: Vec::new(),
                cwd: parent,
            },
            custom_args: self.args.trim().to_string(),
            cover_path: cover,
            tags,
            added_epoch: now_epoch(),
            confidence: 100,
            detection_reason: "Added manually".to_string(),
            user_modified: true,
            ..Default::default()
        })
    }
}

pub fn render_add_game_modal(
    ctx: &egui::Context,
    draft: &mut AddGameDraft,
    theme: &ThemeConfig,
) -> Option<GameEntry> {
    if !draft.open {
        return None;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        draft.open = false;
        return None;
    }
    let mut created = None;
    let mut keep_open = true;

    egui::Window::new("Add Game Manually")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(430.0, 310.0))
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Title")
                    .font(body_font(11.5))
                    .color(rgb(theme.text_muted)),
            );
            ui.add(egui::TextEdit::singleline(&mut draft.title).desired_width(f32::INFINITY));

            ui.add_space(6.0);
            ui.label(
                RichText::new("Executable Path")
                    .font(body_font(11.5))
                    .color(rgb(theme.text_muted)),
            );
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut draft.exe_path).desired_width(310.0));
                if ui.button("Browse").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Executables", &["exe", "bat", "cmd", "lnk"])
                        .pick_file()
                {
                    if draft.title.trim().is_empty()
                        && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                    {
                        draft.title = crate::scanner::standalone::clean_folder_title(stem);
                    }
                    draft.exe_path = p.to_string_lossy().to_string();
                }
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new("Arguments (optional)")
                    .font(body_font(11.5))
                    .color(rgb(theme.text_muted)),
            );
            ui.add(egui::TextEdit::singleline(&mut draft.args).desired_width(f32::INFINITY));

            ui.add_space(6.0);
            ui.label(
                RichText::new("Cover Image (optional)")
                    .font(body_font(11.5))
                    .color(rgb(theme.text_muted)),
            );
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut draft.cover_path).desired_width(310.0));
                if ui.button("Browse").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                        .pick_file()
                {
                    draft.cover_path = p.to_string_lossy().to_string();
                }
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new("Tags (comma separated)")
                    .font(body_font(11.5))
                    .color(rgb(theme.text_muted)),
            );
            ui.add(egui::TextEdit::singleline(&mut draft.tags).desired_width(f32::INFINITY));

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let can_add = !draft.title.trim().is_empty() && !draft.exe_path.trim().is_empty();
                if ui
                    .add_enabled(can_add, egui::Button::new("Add to Library"))
                    .clicked()
                {
                    created = draft.build_entry();
                    draft.open = false;
                    *draft = AddGameDraft::default();
                }
                if ui.button("Cancel").clicked() {
                    draft.open = false;
                }
            });
        });

    if !keep_open {
        draft.open = false;
    }
    created
}

#[derive(Default)]
pub struct AddCollectionDraft {
    pub open: bool,
    pub name: String,
    pub color_hex: String,
}

pub fn render_add_collection_modal(
    ctx: &egui::Context,
    draft: &mut AddCollectionDraft,
    theme: &ThemeConfig,
) -> Option<Collection> {
    if !draft.open {
        return None;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        draft.open = false;
        return None;
    }
    if draft.color_hex.is_empty() {
        draft.color_hex = "#6CE0FF".to_string();
    }
    let mut created = None;
    let mut keep_open = true;

    egui::Window::new("New Collection")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(340.0, 175.0))
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Name")
                    .font(body_font(11.5))
                    .color(rgb(theme.text_muted)),
            );
            ui.add(egui::TextEdit::singleline(&mut draft.name).desired_width(f32::INFINITY));

            ui.add_space(8.0);
            ui.label(
                RichText::new("Accent Color")
                    .font(body_font(11.5))
                    .color(rgb(theme.text_muted)),
            );
            ui.horizontal(|ui| {
                for hex in [
                    "#6CE0FF", "#8680FF", "#FF4E98", "#7EE0A6", "#F6C26B", "#FF7B6B", "#E4E8F0",
                ] {
                    let c = crate::theme::parse_hex_color(hex).unwrap_or([108, 224, 255]);
                    let selected = draft.color_hex.eq_ignore_ascii_case(hex);
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                    ui.painter().circle_filled(r.center(), 9.0, rgb(c));
                    if selected {
                        ui.painter().circle_stroke(
                            r.center(),
                            11.0,
                            Stroke::new(1.5, rgb(theme.text)),
                        );
                    }
                    if resp.clicked() {
                        draft.color_hex = hex.to_string();
                    }
                }
            });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let valid = !draft.name.trim().is_empty();
                if ui.add_enabled(valid, egui::Button::new("Create")).clicked() {
                    let n = draft.name.trim().to_string();
                    created = Some(Collection {
                        id: format!("col_{}", fnv1a_hex(&format!("{n}:{}", now_epoch()))),
                        name: n,
                        color_hex: draft.color_hex.clone(),
                    });
                    draft.open = false;
                    draft.name.clear();
                }
                if ui.button("Cancel").clicked() {
                    draft.open = false;
                }
            });
        });

    if !keep_open {
        draft.open = false;
    }
    created
}

#[allow(dead_code)]
pub enum PaletteAction {
    LaunchGame(String),
    OpenSettings,
    OpenProfile,
    BackfillArt,
    ToggleImmersive,
    Rescan,
    AddGame,
    ApplyPreset(String),
}

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub fn render_command_palette(
    ctx: &egui::Context,
    open: &mut bool,
    just_opened: &mut bool,
    selected_idx: &mut usize,
    query: &mut String,
    games: &[GameEntry],
    theme: &ThemeConfig,
) -> Option<PaletteAction> {
    if !*open {
        return None;
    }
    let mut chosen = None;
    let q = query.trim().to_lowercase();

    egui::Window::new("command_palette")
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 96.0))
        .fixed_size(Vec2::new(540.0, 400.0))
        .frame(
            egui::Frame::new()
                .fill(rgba(theme.surface, 0.96))
                .stroke(Stroke::new(1.2, rgba(theme.accent, 0.55)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            let te = ui.add(
                egui::TextEdit::singleline(query)
                    .hint_text("Jump to any game, command, or theme preset...")
                    .font(semi_font(15.0))
                    .desired_width(f32::INFINITY),
            );
            if *just_opened {
                te.request_focus();
                *just_opened = false;
                *selected_idx = 0;
            }
            ui.add_space(8.0);
            ui.separator();

            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                *open = false;
                return;
            }

            let mut entries: Vec<(String, String, PaletteAction)> = Vec::new();
            let cmds = [
                (
                    "Toggle Immersive Big Picture Mode",
                    "F11",
                    PaletteAction::ToggleImmersive,
                ),
                (
                    "Open Profile & Achievements",
                    "P",
                    PaletteAction::OpenProfile,
                ),
                (
                    "Backfill Missing Artwork",
                    "ART",
                    PaletteAction::BackfillArt,
                ),
                ("Rescan All Drives", "Ctrl+R", PaletteAction::Rescan),
                (
                    "Open Customization Settings",
                    "Ctrl+,",
                    PaletteAction::OpenSettings,
                ),
                ("Add Game Manually", "+", PaletteAction::AddGame),
            ];
            for (label, hint, action) in cmds {
                if q.is_empty() || label.to_lowercase().contains(&q) {
                    entries.push((format!("{label}   [{hint}]"), "CMD".to_string(), action));
                }
            }

            // Show up to 14 matching games (or top 12 games on empty query so palette feels alive!)
            let limit = if q.is_empty() { 12 } else { 18 };
            for g in games
                .iter()
                .filter(|g| !g.hidden && (q.is_empty() || g.title.to_lowercase().contains(&q)))
                .take(limit)
            {
                entries.push((
                    format!("{}  ·  {} ({})", g.title, g.source.label(), g.drive),
                    "GAME".to_string(),
                    PaletteAction::LaunchGame(g.id.clone()),
                ));
            }

            for preset_name in [
                "Obsidian Minimal",
                "Cyber Kinetic",
                "Warm Editorial",
                "Frost Glass",
                "Graphite Emerald",
                "Monochrome Ink",
            ] {
                let label = format!("Theme: {preset_name}");
                if q.is_empty() || label.to_lowercase().contains(&q) {
                    entries.push((
                        label,
                        "THEME".to_string(),
                        PaletteAction::ApplyPreset(preset_name.to_string()),
                    ));
                }
            }

            if entries.is_empty() {
                *selected_idx = 0;
            } else {
                *selected_idx = (*selected_idx).min(entries.len() - 1);
                if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    *selected_idx = (*selected_idx + 1).min(entries.len() - 1);
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    *selected_idx = selected_idx.saturating_sub(1);
                }
            }

            let mut clicked_idx = None;
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    let mut last_group = "";
                    for (i, (label, group, _)) in entries.iter().enumerate() {
                        if group != last_group {
                            if !last_group.is_empty() {
                                ui.add_space(6.0);
                            }
                            ui.label(
                                RichText::new(group.as_str())
                                    .font(mono_font(9.5))
                                    .color(rgb(theme.text_muted)),
                            );
                            last_group = group.as_str();
                        }
                        if ui.selectable_label(i == *selected_idx, label).clicked() {
                            clicked_idx = Some(i);
                        }
                    }
                });

            let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let take_idx = clicked_idx
                .or_else(|| (enter_pressed && !entries.is_empty()).then_some(*selected_idx));
            if let Some(i) = take_idx {
                chosen = Some(entries.swap_remove(i).2);
                *open = false;
            }
        });

    chosen
}

pub fn render_scan_progress_pill(ctx: &egui::Context, prog: &ScanProgress, theme: &ThemeConfig) {
    egui::Area::new(egui::Id::unique("scan_progress_pill"))
        .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -44.0))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(rgba(theme.surface_elevated, 0.94))
                .stroke(Stroke::new(1.0, rgba(theme.accent, 0.65)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::symmetric(18, 10))
                .show(ui, |ui| {
                    ui.set_min_width(340.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&prog.stage)
                                .font(semi_font(12.5))
                                .color(rgb(theme.text)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{} found", prog.found_so_far))
                                    .font(mono_font(11.0))
                                    .color(rgb(theme.accent)),
                            );
                        });
                    });
                    ui.label(
                        RichText::new(&prog.detail)
                            .font(body_font(11.0))
                            .color(rgb(theme.text_muted)),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::ProgressBar::new(prog.progress.clamp(0.0, 1.0))
                            .desired_height(5.0)
                            .fill(rgb(theme.accent)),
                    );
                });
        });
}
