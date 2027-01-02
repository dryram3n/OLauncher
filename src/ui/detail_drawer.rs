use crate::artwork::ArtManager;
use crate::models::{Collection, GameEntry, GameSource, LaunchAction, LaunchVariant, ThemeConfig};
use crate::orchestrator::{LaunchProfile, ProcessPriority, is_blocked_env_key};
use crate::save_vault::GameVaultManifest;
use crate::smart_collections::CompletionStatus;
use crate::storage::format_bytes;
use crate::theme::{mix_rgb, rgb, rgba};
use crate::ui::components::{
    IconKind, body_font, draw_cover_art, icon_button, mono_font, paint_icon, pill_button, semi_font,
};
use eframe::egui::{self, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::path::PathBuf;

#[derive(Default)]
pub struct DetailActions {
    pub close: bool,
    pub launch: bool,
    pub launch_variant: Option<LaunchVariant>,
    pub add_variant_exe: bool,
    pub open_folder: bool,
    pub create_shortcut: bool,
    pub open_info: bool,
    pub open_cleanup: bool,
    pub fetch_sgdb: bool,
    pub pick_cover: bool,
    pub pick_hero: bool,
    pub pick_logo: bool,
    pub toggle_play_next: bool,
    pub pick_save_dir: bool,
    pub vault_snapshot: bool,
    pub vault_verify: Option<String>,
    pub vault_restore: Option<String>,
    pub open_config_lab: bool,
    pub open_capture: Option<PathBuf>,
    pub remove_entry: bool,
    pub dirty_library: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_detail_drawer(
    ui: &mut Ui,
    game: &mut GameEntry,
    collections: &[Collection],
    running: bool,
    has_sgdb_key: bool,
    in_play_next: bool,
    vault_manifest: &GameVaultManifest,
    auto_variants: &[LaunchVariant],
    captures: &[PathBuf],
    tags_draft: &mut String,
    confirm_delete: &mut bool,
    confirm_required: bool,
    art: &mut ArtManager,
    theme: &ThemeConfig,
) -> DetailActions {
    let mut act = DetailActions::default();

    egui::ScrollArea::vertical()
        .id_salt("detail_drawer_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Top close row
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(game.source.label().to_uppercase())
                        .font(mono_font(10.5))
                        .color(rgb(game.source.badge_rgb())),
                );
                if let Some(ref plat) = game.platform_tag {
                    ui.label(
                        RichText::new(format!("· {plat}"))
                            .font(mono_font(10.5))
                            .color(rgb(theme.text_muted)),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, IconKind::Close, "Close drawer", 26.0, false, theme)
                        .clicked()
                    {
                        act.close = true;
                    }
                });
            });

            ui.add_space(8.0);

            // Cover & Hero preview
            let w = ui.available_width();
            let cov_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(w, 180.0));
            ui.allocate_exact_size(Vec2::new(w, 180.0), Sense::hover());
            if let Some((tex, _)) = art.get_hero(game) {
                let cr = CornerRadius::same(12);
                let tex_sz = tex.resolution_vec2();
                let ra = cov_rect.width() / cov_rect.height().max(1.0);
                let ta = tex_sz.x / tex_sz.y.max(1.0);
                let uv = if ta > ra {
                    let vis = ra / ta;
                    let pad = (1.0 - vis) * 0.5;
                    Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
                } else {
                    let vis = ta / ra;
                    let pad = (1.0 - vis) * 0.5;
                    Rect::from_min_max(Pos2::new(0.0, pad), Pos2::new(1.0, 1.0 - pad))
                };
                ui.painter().add(egui::Shape::Rect(egui::epaint::RectShape {
                    rect: cov_rect,
                    corner_radius: cr,
                    fill: egui::Color32::WHITE,
                    stroke: Stroke::new(1.0, rgba(theme.border, theme.border_opacity)),
                    stroke_kind: egui::StrokeKind::Inside,
                    round_to_pixels: None,
                    blur_width: 0.0,
                    angle: 0.0,
                    brush: Some(std::sync::Arc::new(egui::epaint::Brush {
                        fill_texture_id: tex.id(),
                        uv,
                    })),
                }));
            } else {
                draw_cover_art(ui.painter(), cov_rect, game, art, 12.0, theme);
            }

            ui.add_space(12.0);
            ui.label(
                RichText::new(&game.title)
                    .font(semi_font(20.0))
                    .color(rgb(theme.text)),
            );
            if !game.notes.trim().is_empty() {
                ui.add_space(6.0);
                let snippet: String = game.notes.trim().chars().take(160).collect();
                egui::Frame::new()
                    .fill(rgba(theme.accent, 0.10))
                    .stroke(Stroke::new(1.0, rgba(theme.accent, 0.42)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("WHERE I LEFT OFF")
                                .font(mono_font(9.0))
                                .color(rgb(theme.accent)),
                        );
                        ui.label(
                            RichText::new(snippet)
                                .font(body_font(11.0))
                                .color(rgb(theme.text)),
                        );
                    });
            }
            ui.add_space(10.0);

            // Primary Launch button (dynamically measured icon + text so label never overlaps!)
            let (p_rect, p_resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::click());
            let p_bg = if running {
                rgb([66, 224, 146])
            } else if p_resp.hovered() {
                rgb(mix_rgb(theme.accent, [255, 255, 255], 0.16))
            } else {
                rgb(theme.accent)
            };
            ui.painter()
                .rect_filled(p_rect, CornerRadius::same(10), p_bg);
            let play_label = if running {
                "RUNNING (RELAUNCH)"
            } else {
                "PLAY"
            };
            let galley =
                ui.painter()
                    .layout_no_wrap(play_label.to_string(), semi_font(13.5), rgb(theme.bg));
            let total_w = 13.0 + 8.0 + galley.size().x;
            let start_x = p_rect.center().x - total_w * 0.5;
            paint_icon(
                ui.painter(),
                Pos2::new(start_x + 6.5, p_rect.center().y),
                13.0,
                IconKind::Play,
                rgb(theme.bg),
            );
            ui.painter().galley(
                Pos2::new(start_x + 21.0, p_rect.center().y - galley.size().y * 0.5),
                galley,
                rgb(theme.bg),
            );
            p_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, play_label));
            if p_resp.clicked() {
                if let Some(idx) = game.active_variant
                    && let Some(v) = game.launch_variants.get(idx).cloned()
                {
                    act.launch_variant = Some(v);
                } else {
                    act.launch = true;
                }
            }

            // Port / Mod Profile & Launch Variant Switcher
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("PROFILE")
                        .font(mono_font(9.0))
                        .color(rgb(theme.text_muted)),
                );
                if pill_button(ui, "Default", game.active_variant.is_none(), theme, None).clicked()
                {
                    game.active_variant = None;
                    act.dirty_library = true;
                }
                let mut remove_variant_idx: Option<usize> = None;
                for (i, v) in game.launch_variants.iter().enumerate() {
                    if pill_button(ui, &v.name, game.active_variant == Some(i), theme, None)
                        .clicked()
                    {
                        game.active_variant = Some(i);
                        act.dirty_library = true;
                    }
                    if ui
                        .small_button("x")
                        .on_hover_text(format!("Remove variant '{}'", v.name))
                        .clicked()
                    {
                        remove_variant_idx = Some(i);
                    }
                }
                if let Some(rm) = remove_variant_idx {
                    game.launch_variants.remove(rm);
                    game.active_variant = match game.active_variant {
                        Some(cur) if cur == rm => None,
                        Some(cur) if cur > rm => Some(cur - 1),
                        other => other,
                    };
                    act.dirty_library = true;
                }
                for v in auto_variants.iter().take(4) {
                    if ui
                        .small_button(format!("▶ {}", v.name))
                        .on_hover_text(format!("Launch variant directly: {}", v.exe_path))
                        .clicked()
                    {
                        act.launch_variant = Some(v.clone());
                    }
                }
                if ui
                    .small_button("+ Exe")
                    .on_hover_text("Add a custom modded/port executable profile")
                    .clicked()
                {
                    act.add_variant_exe = true;
                }
            });

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if icon_button(
                    ui,
                    IconKind::Star(game.favorite),
                    "Favorite",
                    32.0,
                    game.favorite,
                    theme,
                )
                .clicked()
                {
                    game.favorite = !game.favorite;
                    act.dirty_library = true;
                }
                if icon_button(
                    ui,
                    IconKind::Pin(game.pinned),
                    "Pin to top",
                    32.0,
                    game.pinned,
                    theme,
                )
                .clicked()
                {
                    game.pinned = !game.pinned;
                    act.dirty_library = true;
                }
                if icon_button(
                    ui,
                    if game.hidden {
                        IconKind::Eye
                    } else {
                        IconKind::EyeOff
                    },
                    if game.hidden { "Unhide" } else { "Hide" },
                    32.0,
                    game.hidden,
                    theme,
                )
                .clicked()
                {
                    game.hidden = !game.hidden;
                    act.dirty_library = true;
                }
                if icon_button(
                    ui,
                    IconKind::Folder,
                    "Open install folder",
                    32.0,
                    false,
                    theme,
                )
                .clicked()
                {
                    act.open_folder = true;
                }
                if ui
                    .button("? Info")
                    .on_hover_text("Live players, PC specs & achievements")
                    .clicked()
                {
                    act.open_info = true;
                }
                if ui.button("Shortcut").clicked() {
                    act.create_shortcut = true;
                }
            });

            ui.add_space(12.0);
            // Metadata grid
            egui::Frame::new()
                .fill(rgba(theme.surface_elevated, 0.52))
                .stroke(Stroke::new(
                    1.0,
                    rgba(theme.border, theme.border_opacity * 0.6),
                ))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    meta_row(ui, "Playtime", &game.format_playtime(), theme);
                    meta_row(ui, "Launches", &game.launch_count.to_string(), theme);
                    meta_row(ui, "Size", &game.format_size(), theme);
                    meta_row(
                        ui,
                        "Drive",
                        if game.drive.is_empty() {
                            "-"
                        } else {
                            &game.drive
                        },
                        theme,
                    );
                    meta_row(ui, "Confidence", &format!("{}%", game.confidence), theme);
                    meta_row(ui, "Detector", &game.detection_reason, theme);
                });

            ui.add_space(12.0);
            // Backlog, rating & Play Next queue controls
            egui::Frame::new()
                .fill(rgba(theme.surface_elevated, 0.48))
                .stroke(Stroke::new(
                    1.0,
                    rgba(theme.border, theme.border_opacity * 0.55),
                ))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("STATUS")
                                .font(mono_font(9.2))
                                .color(rgb(theme.accent)),
                        );
                        egui::ComboBox::from_id_salt(format!("status_{}", game.id))
                            .selected_text(game.completion_status.label())
                            .width(105.0)
                            .show_ui(ui, |ui| {
                                for &st in CompletionStatus::ALL {
                                    if ui
                                        .selectable_value(
                                            &mut game.completion_status,
                                            st,
                                            st.label(),
                                        )
                                        .changed()
                                    {
                                        act.dirty_library = true;
                                    }
                                }
                            });
                        let q_lbl = if in_play_next {
                            "In Play Next"
                        } else {
                            "Queue Next"
                        };
                        if pill_button(
                            ui,
                            q_lbl,
                            in_play_next,
                            theme,
                            Some(theme.accent_secondary),
                        )
                        .clicked()
                        {
                            act.toggle_play_next = true;
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("RATING")
                                .font(mono_font(9.2))
                                .color(rgb(theme.text_muted)),
                        );
                        for star in 1..=5u8 {
                            let lit = game.user_rating >= star;
                            let col = if lit {
                                [250, 206, 86]
                            } else {
                                theme.text_muted
                            };
                            if ui
                                .button(
                                    RichText::new(if lit { "★" } else { "☆" })
                                        .color(rgb(col))
                                        .font(semi_font(12.5)),
                                )
                                .on_hover_text(format!("Rate {star}/5 (click again to clear)"))
                                .clicked()
                            {
                                game.user_rating = if game.user_rating == star { 0 } else { star };
                                act.dirty_library = true;
                            }
                        }
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("HLTB h")
                                .font(mono_font(9.2))
                                .color(rgb(theme.text_muted)),
                        );
                        let mut hltb_str = game
                            .hltb_hours_override
                            .map(|h| format!("{h:.0}"))
                            .unwrap_or_default();
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut hltb_str)
                                    .hint_text("-")
                                    .desired_width(38.0),
                            )
                            .changed()
                        {
                            let t = hltb_str.trim();
                            if t.is_empty() {
                                game.hltb_hours_override = None;
                            } else if let Ok(v) = t.parse::<f32>()
                                && v.is_finite()
                                && (0.0..=5000.0).contains(&v)
                            {
                                game.hltb_hours_override = Some(v);
                            }
                            act.dirty_library = true;
                        }
                    });
                });

            ui.add_space(12.0);
            ui.label(
                RichText::new("COLLECTIONS")
                    .font(mono_font(10.0))
                    .color(rgb(theme.text_muted)),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for col in collections {
                    let active = game.collections.iter().any(|c| c == &col.id);
                    let dot = crate::theme::parse_hex_color(&col.color_hex);
                    if pill_button(ui, &col.name, active, theme, dot).clicked() {
                        if active {
                            game.collections.retain(|c| c != &col.id);
                        } else {
                            game.collections.push(col.id.clone());
                        }
                        act.dirty_library = true;
                    }
                }
            });

            ui.add_space(14.0);
            ui.label(
                RichText::new("ARTWORK")
                    .font(mono_font(10.0))
                    .color(rgb(theme.text_muted)),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Set Cover...").clicked() {
                    act.pick_cover = true;
                }
                if ui.button("Set Hero...").clicked() {
                    act.pick_hero = true;
                }
                if ui.button("Set Logo...").clicked() {
                    act.pick_logo = true;
                }
                let sgdb_btn = ui.add_enabled(has_sgdb_key, egui::Button::new("Fetch SteamGridDB"));
                if sgdb_btn.clicked() {
                    act.fetch_sgdb = true;
                }
                if !has_sgdb_key {
                    sgdb_btn
                        .on_disabled_hover_text("Add a SteamGridDB API key in Settings > Scanner");
                }
            });

            ui.add_space(14.0);
            ui.label(
                RichText::new("EDIT DETAILS")
                    .font(mono_font(10.0))
                    .color(rgb(theme.text_muted)),
            );
            ui.add_space(4.0);

            ui.label(
                RichText::new("Display Title")
                    .font(body_font(11.0))
                    .color(rgb(theme.text_muted)),
            );
            if ui.text_edit_singleline(&mut game.title).changed() {
                game.sort_title = GameEntry::normalized_sort_title(&game.title);
                game.user_modified = true;
                act.dirty_library = true;
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new("Launch Arguments")
                    .font(body_font(11.0))
                    .color(rgb(theme.text_muted)),
            );
            if ui.text_edit_singleline(&mut game.custom_args).changed() {
                act.dirty_library = true;
            }
            if matches!(
                game.launch,
                LaunchAction::Uri { .. } | LaunchAction::ShellApp { .. }
            ) {
                ui.label(
                    RichText::new("Note: URI and Store launches ignore custom CLI arguments.")
                        .font(body_font(10.0))
                        .color(rgb([246, 198, 86])),
                );
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new("Working Directory (optional)")
                    .font(body_font(11.0))
                    .color(rgb(theme.text_muted)),
            );
            if ui.text_edit_singleline(&mut game.custom_cwd).changed() {
                act.dirty_library = true;
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new("Tags (comma separated, Enter to apply)")
                    .font(body_font(11.0))
                    .color(rgb(theme.text_muted)),
            );
            let tags_resp = ui.text_edit_singleline(tags_draft);
            let commit_tags = tags_resp.lost_focus()
                || (tags_resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if commit_tags {
                let parsed: Vec<String> = tags_draft
                    .split(',')
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
                if parsed != game.tags {
                    game.tags = parsed;
                    act.dirty_library = true;
                }
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("SCRATCHPAD & KEYBIND NOTES")
                        .font(mono_font(9.5))
                        .color(rgb(theme.accent)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} chars", game.notes.len()))
                            .font(mono_font(9.0))
                            .color(rgb(theme.text_muted)),
                    );
                });
            });
            ui.add_space(3.0);
            if ui
                .add(
                    egui::TextEdit::multiline(&mut game.notes)
                        .hint_text(
                            "Quest reminders, mod load order, port flags, custom keybinds...",
                        )
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                act.dirty_library = true;
            }

            // Local Captures & Screenshot Gallery
            if !captures.is_empty() {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!("LOCAL CAPTURES ({})", captures.len()))
                        .font(mono_font(9.5))
                        .color(rgb(theme.accent)),
                );
                ui.add_space(4.0);
                egui::ScrollArea::horizontal()
                    .id_salt(format!("captures_strip_{}", game.id))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for cap_path in captures.iter().take(12) {
                                let thumb_sz = Vec2::new(112.0, 64.0);
                                let (rect, resp) = ui.allocate_exact_size(thumb_sz, Sense::click());
                                if let Some(tex) = art.get_capture_thumb(cap_path) {
                                    ui.painter().image(
                                        tex.id(),
                                        rect,
                                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                        egui::Color32::WHITE,
                                    );
                                } else {
                                    ui.painter().rect_filled(
                                        rect,
                                        CornerRadius::same(6),
                                        rgba(theme.surface_elevated, 0.7),
                                    );
                                }
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(6),
                                    Stroke::new(
                                        if resp.hovered() { 1.4 } else { 1.0 },
                                        if resp.hovered() {
                                            rgb(theme.accent)
                                        } else {
                                            rgba(theme.border, 0.45)
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                if resp.clicked() {
                                    act.open_capture = Some(cap_path.clone());
                                }
                                resp.on_hover_text(
                                    cap_path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("Open capture"),
                                );
                            }
                        });
                    });
            }

            if let Some(ref dir) = game.install_dir {
                ui.add_space(10.0);
                ui.label(
                    RichText::new("INSTALL PATH")
                        .font(mono_font(9.5))
                        .color(rgb(theme.text_muted)),
                );
                ui.label(
                    RichText::new(dir)
                        .font(mono_font(10.0))
                        .color(rgba(theme.text_muted, 0.9)),
                );
            }

            ui.add_space(12.0);
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "Save Vault ({} snapshots)",
                    vault_manifest.snapshots.len()
                ))
                .font(mono_font(10.0))
                .color(rgb(theme.accent)),
            )
            .id_salt(format!("save_vault_{}", game.id))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut game.save_dir)
                            .hint_text("Select save folder...")
                            .desired_width(170.0),
                    );
                    if ui.button("Pick...").clicked() {
                        act.pick_save_dir = true;
                    }
                });
                if ui
                    .checkbox(
                        &mut game.save_dir_confirmed,
                        "Confirm this is the exact save folder",
                    )
                    .changed()
                {
                    act.dirty_library = true;
                }
                if ui
                    .add_enabled(
                        game.save_dir_confirmed && !game.save_dir.trim().is_empty(),
                        egui::Checkbox::new(
                            &mut game.auto_backup_saves,
                            "Auto-backup 2s after game exits",
                        ),
                    )
                    .changed()
                {
                    act.dirty_library = true;
                }
                let can_snap = !running && game.save_dir_confirmed && !game.save_dir.trim().is_empty();
                if ui
                    .add_enabled(can_snap, egui::Button::new("Snapshot Now"))
                    .on_disabled_hover_text(if running {
                        "Close the game before taking a save snapshot."
                    } else {
                        "Pick and confirm a save directory first."
                    })
                    .clicked()
                {
                    act.vault_snapshot = true;
                }
                if !vault_manifest.snapshots.is_empty() {
                    ui.add_space(6.0);
                    for snap in vault_manifest.snapshots.iter().take(6) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} ({}, {} files)",
                                    if snap.label.is_empty() {
                                        "Snapshot"
                                    } else {
                                        &snap.label
                                    },
                                    format_bytes(snap.total_bytes),
                                    snap.file_count
                                ))
                                .font(mono_font(9.2))
                                .color(rgb(theme.text_muted)),
                            );
                            if ui.small_button("Verify").clicked() {
                                act.vault_verify = Some(snap.id.clone());
                            }
                            if ui
                                .add_enabled(!running, egui::Button::new("Restore").small())
                                .clicked()
                            {
                                act.vault_restore = Some(snap.id.clone());
                            }
                        });
                    }
                }
            });

            ui.add_space(6.0);
            egui::CollapsingHeader::new(
                RichText::new(if game.launch_profile.is_default() {
                    "Launch Profile & Orchestrator"
                } else {
                    "Launch Profile & Orchestrator (custom)"
                })
                .font(mono_font(10.0))
                .color(rgb(theme.accent_secondary)),
            )
            .id_salt(format!("launch_prof_{}", game.id))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Competitive").clicked() {
                        game.launch_profile = LaunchProfile::preset_competitive();
                        act.dirty_library = true;
                    }
                    if ui.small_button("Balanced").clicked() {
                        game.launch_profile = LaunchProfile::preset_balanced();
                        act.dirty_library = true;
                    }
                    if ui.small_button("Silent").clicked() {
                        game.launch_profile = LaunchProfile::preset_silent();
                        act.dirty_library = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Priority").font(body_font(10.8)).color(rgb(theme.text_muted)));
                    egui::ComboBox::from_id_salt(format!("prio_{}", game.id))
                        .selected_text(game.launch_profile.process_priority.label())
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for &pr in ProcessPriority::ALL {
                                if ui
                                    .selectable_value(
                                        &mut game.launch_profile.process_priority,
                                        pr,
                                        pr.label(),
                                    )
                                    .changed()
                                {
                                    act.dirty_library = true;
                                }
                            }
                        });
                });
                if ui
                    .checkbox(
                        &mut game.launch_profile.high_perf_power_plan,
                        "High-Performance Power Plan while playing",
                    )
                    .changed()
                {
                    act.dirty_library = true;
                }
                ui.label(
                    RichText::new("Environment Variables")
                        .font(body_font(10.8))
                        .color(rgb(theme.text_muted)),
                );
                let mut rm_env: Option<usize> = None;
                for (i, (k, v)) in game.launch_profile.env_vars.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::TextEdit::singleline(k).hint_text("KEY").desired_width(82.0))
                            .changed()
                        {
                            act.dirty_library = true;
                        }
                        if ui
                            .add(egui::TextEdit::singleline(v).hint_text("VAL").desired_width(96.0))
                            .changed()
                        {
                            act.dirty_library = true;
                        }
                        if ui.small_button("x").clicked() {
                            rm_env = Some(i);
                        }
                    });
                    if !k.trim().is_empty() && is_blocked_env_key(k) {
                        ui.label(
                            RichText::new("Blocked OS variable; will be ignored on launch.")
                                .font(body_font(9.5))
                                .color(rgb([246, 138, 138])),
                        );
                    }
                }
                if let Some(i) = rm_env {
                    game.launch_profile.env_vars.remove(i);
                    act.dirty_library = true;
                }
                if ui.small_button("+ Add Env Var").clicked() {
                    game.launch_profile
                        .env_vars
                        .push((String::new(), String::new()));
                    act.dirty_library = true;
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Pre-Launch Companion (.exe)")
                        .font(body_font(10.5))
                        .color(rgb(theme.text_muted)),
                );
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut game.launch_profile.pre_launch_exe)
                            .hint_text("Optional .exe path")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    act.dirty_library = true;
                }
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut game.launch_profile.pre_launch_args)
                            .hint_text("Companion args")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    act.dirty_library = true;
                }
                ui.label(
                    RichText::new("Post-Exit Companion (.exe)")
                        .font(body_font(10.5))
                        .color(rgb(theme.text_muted)),
                );
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut game.launch_profile.post_exit_exe)
                            .hint_text("Optional .exe path")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    act.dirty_library = true;
                }
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut game.launch_profile.post_exit_args)
                            .hint_text("Post-exit args")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    act.dirty_library = true;
                }
                if ui
                    .checkbox(
                        &mut game.launch_profile.kill_companion_on_exit,
                        "Close pre-launch companion on game exit",
                    )
                    .changed()
                {
                    act.dirty_library = true;
                }
                if ui
                    .checkbox(
                        &mut game.launch_profile.allow_unc_companion,
                        "Allow UNC network companion paths",
                    )
                    .changed()
                {
                    act.dirty_library = true;
                }
            });

            ui.add_space(10.0);
            if ui
                .button("Edit Config Files (Config Lab)...")
                .on_hover_text("Safely edit game INI/CFG/JSON/TOML/XML with diff preview and backup")
                .clicked()
            {
                act.open_config_lab = true;
            }

            ui.add_space(10.0);
            if ui
                .button(RichText::new("Uninstall & Clean Leftovers...").color(rgb([246, 138, 138])))
                .on_hover_text(
                    "Revo-style scan of install dir, AppData, saves, caches, and uninstall keys",
                )
                .clicked()
            {
                act.open_cleanup = true;
            }

            if game.source == GameSource::Custom {
                ui.add_space(14.0);
                if *confirm_delete {
                    ui.horizontal(|ui| {
                        if ui
                            .button(RichText::new("Confirm Delete").color(rgb([246, 108, 108])))
                            .clicked()
                        {
                            act.remove_entry = true;
                            *confirm_delete = false;
                        }
                        if ui.button("Cancel").clicked() {
                            *confirm_delete = false;
                        }
                    });
                } else if ui
                    .button(RichText::new("Delete Custom Entry").color(rgb([246, 108, 108])))
                    .clicked()
                {
                    if confirm_required {
                        *confirm_delete = true;
                    } else {
                        act.remove_entry = true;
                    }
                }
            }

            ui.add_space(20.0);
        });

    act
}

fn meta_row(ui: &mut Ui, key: &str, value: &str, theme: &ThemeConfig) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(key)
                .font(body_font(11.0))
                .color(rgb(theme.text_muted)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .font(mono_font(11.0))
                    .color(rgb(theme.text)),
            );
        });
    });
}
