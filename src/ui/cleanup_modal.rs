use crate::cleanup::{CleanupExecResult, CleanupRisk, CleanupScanResult};
use crate::models::ThemeConfig;
use crate::storage::format_bytes;
use crate::theme::{rgb, rgba};
use crate::ui::components::{body_font, mono_font, semi_font};
use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

pub struct CleanupModalState {
    pub open: bool,
    pub game_id: String,
    pub game_title: String,
    pub scanning: bool,
    pub executing: bool,
    pub permanent: bool,
    pub remove_from_library: bool,
    pub confirm_step: bool,
    pub scan_result: Option<CleanupScanResult>,
    pub exec_result: Option<CleanupExecResult>,
}

impl Default for CleanupModalState {
    fn default() -> Self {
        Self {
            open: false,
            game_id: String::new(),
            game_title: String::new(),
            scanning: false,
            executing: false,
            permanent: false,
            remove_from_library: true,
            confirm_step: false,
            scan_result: None,
            exec_result: None,
        }
    }
}

#[derive(Default)]
pub struct CleanupModalAction {
    pub close: bool,
    pub rescan: bool,
    pub run_official_uninstaller: bool,
    pub execute_cleanup: bool,
}

pub fn render_cleanup_modal(
    ctx: &egui::Context,
    state: &mut CleanupModalState,
    theme: &ThemeConfig,
    confirm_required: bool,
) -> CleanupModalAction {
    let mut act = CleanupModalAction::default();
    if !state.open {
        return act;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !state.executing {
        act.close = true;
        return act;
    }

    let mut keep_open = true;
    egui::Window::new(format!("Uninstall & Clean - {}", state.game_title))
        .id(egui::Id::unique("cleanup_modal"))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .default_size(Vec2::new(660.0, 520.0))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            egui::Frame::new()
                .fill(rgba(theme.surface, 0.96))
                .stroke(Stroke::new(1.2, rgba([246, 108, 108], 0.65)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(18)),
        )
        .show(ctx, |ui| {
            if state.scanning {
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.label(RichText::new("Scanning install folder, AppData, Saved Games, caches, and uninstall registry...").font(semi_font(14.0)).color(rgb(theme.text)));
                    ui.add_space(10.0);
                    ui.spinner();
                });
                return;
            }
            if state.executing {
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.label(RichText::new("Cleaning selected items safely...").font(semi_font(14.0)).color(rgb(theme.text)));
                    ui.add_space(10.0);
                    ui.spinner();
                });
                return;
            }
            if let Some(ref exec) = state.exec_result {
                ui.label(RichText::new("CLEANUP COMPLETE").font(mono_font(11.0)).color(rgb([86, 236, 158])));
                ui.add_space(8.0);
                ui.label(RichText::new(format!(
                    "Removed {} item(s) ({} failed) · Reclaimed ~{} {}",
                    exec.items_deleted,
                    exec.items_failed,
                    format_bytes(exec.bytes_reclaimed),
                    if exec.used_recycle_bin { "(moved to Recycle Bin)" } else { "(permanently deleted)" }
                )).font(semi_font(13.0)).color(rgb(theme.text)));
                for err in &exec.errors {
                    ui.label(RichText::new(format!("- {err}")).font(body_font(11.0)).color(rgb([246, 148, 148])));
                }
                ui.add_space(14.0);
                if ui.button("Done").clicked() {
                    act.close = true;
                }
                return;
            }

            let Some(ref mut scan) = state.scan_result else {
                ui.label("No scan results yet.");
                return;
            };

            ui.label(RichText::new("Revo-style safe cleanup: review every detected folder, cache, and registry key before deleting.").font(body_font(11.5)).color(rgb(theme.text_muted)));
            ui.add_space(8.0);

            if let Some(ref uninst) = scan.uninstaller {
                egui::Frame::new()
                    .fill(rgba(theme.accent, 0.10))
                    .stroke(Stroke::new(1.0, rgba(theme.accent, 0.45)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Official Uninstaller: {}", uninst.display_name)).font(semi_font(12.0)).color(rgb(theme.text)));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Run Official Uninstaller").clicked() {
                                    act.run_official_uninstaller = true;
                                }
                            });
                        });
                    });
                ui.add_space(8.0);
            }

            let selected_bytes: u64 = scan.targets.iter().filter(|t| t.selected).map(|t| t.size_bytes).sum();
            let selected_count: usize = scan.targets.iter().filter(|t| t.selected).count();

            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("FOUND {} ITEMS ({})", scan.targets.len(), format_bytes(scan.total_bytes_found))).font(mono_font(10.5)).color(rgb(theme.accent)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Rescan").clicked() {
                        act.rescan = true;
                    }
                    if ui.small_button("None").clicked() {
                        for t in &mut scan.targets {
                            t.selected = false;
                        }
                    }
                    if ui.small_button("Safe Only").clicked() {
                        for t in &mut scan.targets {
                            t.selected = t.risk == CleanupRisk::Safe;
                        }
                    }
                });
            });

            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    if scan.targets.is_empty() {
                        ui.label(RichText::new("No leftover files or folders detected.").font(body_font(12.0)).color(rgb(theme.text_muted)));
                    }
                    for t in &mut scan.targets {
                        let risk_col = match t.risk {
                            CleanupRisk::Safe => [86, 236, 158],
                            CleanupRisk::Review => [246, 194, 88],
                            CleanupRisk::AdminOnly => [164, 174, 190],
                        };
                        let risk_lbl = match t.risk {
                            CleanupRisk::Safe => "SAFE",
                            CleanupRisk::Review => "REVIEW",
                            CleanupRisk::AdminOnly => "HKLM (ADMIN)",
                        };
                        egui::Frame::new()
                            .fill(rgba(theme.surface_elevated, 0.48))
                            .stroke(Stroke::new(1.0, rgba(if t.selected { risk_col } else { theme.border }, if t.selected { 0.55 } else { 0.3 })))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add_enabled(t.risk != CleanupRisk::AdminOnly, egui::Checkbox::new(&mut t.selected, ""));
                                    ui.label(RichText::new(t.kind.label()).font(semi_font(11.5)).color(rgb(theme.text)));
                                    ui.label(RichText::new(risk_lbl).font(mono_font(9.0)).color(rgb(risk_col)));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if t.size_bytes > 0 {
                                            ui.label(RichText::new(format!("{} ({} files)", format_bytes(t.size_bytes), t.file_count)).font(mono_font(10.0)).color(rgb(theme.text_muted)));
                                        }
                                    });
                                });
                                ui.label(RichText::new(&t.display_path).font(mono_font(10.0)).color(rgba(theme.text_muted, 0.9)));
                                ui.label(RichText::new(&t.reason).font(body_font(10.0)).color(rgb(theme.text_muted)));
                            });
                        ui.add_space(4.0);
                    }
                });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut state.remove_from_library, "Remove game from OLauncher library (keeps profile playtime/XP)");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut state.permanent, "Permanent Delete (skip Recycle Bin)");
                });
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can_run = selected_count > 0 || state.remove_from_library;
                if state.confirm_step {
                    let msg = if state.permanent {
                        format!("Confirm PERMANENT delete of {selected_count} item(s) ({})?", format_bytes(selected_bytes))
                    } else {
                        format!("Move {selected_count} item(s) ({}) to Recycle Bin?", format_bytes(selected_bytes))
                    };
                    ui.label(RichText::new(msg).font(semi_font(12.0)).color(rgb([255, 168, 168])));
                    if ui.button(RichText::new("YES, CLEAN NOW").color(rgb([246, 108, 108]))).clicked() {
                        act.execute_cleanup = true;
                        state.confirm_step = false;
                    }
                    if ui.button("Cancel").clicked() {
                        state.confirm_step = false;
                    }
                } else {
                    let btn_txt = if state.permanent {
                        format!("Permanent Clean ({selected_count})...")
                    } else {
                        format!("Recycle & Clean ({selected_count})...")
                    };
                    if ui.add_enabled(can_run, egui::Button::new(RichText::new(btn_txt).color(rgb([246, 138, 138])))).clicked() {
                        if confirm_required {
                            state.confirm_step = true;
                        } else {
                            act.execute_cleanup = true;
                        }
                    }
                    if ui.button("Close").clicked() {
                        act.close = true;
                    }
                }
            });
        });

    if !keep_open && !state.executing {
        act.close = true;
    }
    act
}
