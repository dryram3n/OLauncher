use crate::models::ThemeConfig;
use crate::theme::{rgb, rgba};
use crate::ui::components::{body_font, mono_font, pill_button, semi_font};
use crate::updater::{ReleaseInfo, ReleaseNoteBlock, UpdatePhase, Version, parse_release_notes};
use eframe::egui::{self, Align2, CornerRadius, RichText, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateModalAction {
    None,
    Download,
    Install,
    OpenFolder,
}

fn paint_patch_notes(ui: &mut egui::Ui, release: &ReleaseInfo, theme: &ThemeConfig) {
    let blocks = parse_release_notes(&release.notes);
    ui.add_space(12.0);
    ui.label(
        RichText::new(format!("WHAT'S NEW IN v{}", release.version))
            .font(mono_font(9.5))
            .color(rgb(theme.accent)),
    );
    ui.add_space(5.0);
    egui::Frame::new()
        .fill(rgba(theme.surface_elevated, 0.55))
        .stroke(Stroke::new(
            1.0,
            rgba(theme.border, theme.border_opacity * 0.7),
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("olauncher_update_patch_notes")
                .max_height(190.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if blocks.is_empty() {
                        ui.label(
                            RichText::new(
                                "Bug fixes, performance improvements, and stability updates.",
                            )
                            .font(body_font(11.5))
                            .color(rgb(theme.text_muted)),
                        );
                        return;
                    }
                    for (i, block) in blocks.iter().enumerate() {
                        match block {
                            ReleaseNoteBlock::Heading(text) => {
                                if i > 0 {
                                    ui.add_space(7.0);
                                }
                                ui.label(
                                    RichText::new(text)
                                        .font(semi_font(12.5))
                                        .color(rgb(theme.text)),
                                );
                                ui.add_space(2.0);
                            }
                            ReleaseNoteBlock::Bullet(text) => {
                                ui.horizontal_top(|ui| {
                                    ui.label(
                                        RichText::new("•")
                                            .font(body_font(11.5))
                                            .color(rgb(theme.accent)),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(text)
                                                .font(body_font(11.5))
                                                .color(rgb(theme.text_muted)),
                                        )
                                        .wrap(),
                                    );
                                });
                            }
                            ReleaseNoteBlock::Paragraph(text) => {
                                ui.add_space(2.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(text)
                                            .font(body_font(11.5))
                                            .color(rgb(theme.text_muted)),
                                    )
                                    .wrap(),
                                );
                            }
                        }
                    }
                });
        });
}

/// Modal asking the user to update and showing patch notes pulled from the release body.
pub fn render_update_modal(
    ctx: &egui::Context,
    phase: &UpdatePhase,
    installed: bool,
    theme: &ThemeConfig,
    open: &mut bool,
) -> UpdateModalAction {
    if !*open {
        return UpdateModalAction::None;
    }
    match phase {
        UpdatePhase::Available(_) | UpdatePhase::Downloading { .. } | UpdatePhase::Ready { .. } => {
        }
        _ => {
            *open = false;
            return UpdateModalAction::None;
        }
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
        return UpdateModalAction::None;
    }

    let mut action = UpdateModalAction::None;
    let mut keep_open = true;

    egui::Window::new("olauncher_update_modal")
        .id(egui::Id::unique("olauncher_update_modal"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            egui::Frame::new()
                .fill(rgba(theme.surface, 0.97))
                .stroke(Stroke::new(1.3, rgba(theme.accent, 0.65)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(
                RichText::new("SOFTWARE UPDATE")
                    .font(mono_font(10.0))
                    .color(rgb(theme.accent)),
            );
            ui.add_space(6.0);

            match phase {
                UpdatePhase::Available(release) => {
                    ui.label(
                        RichText::new(format!("Update OLauncher to v{}?", release.version))
                            .font(semi_font(18.0))
                            .color(rgb(theme.text)),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "You have v{}. Download the update in the background, then choose when to restart.",
                            Version::current()
                        ))
                        .font(body_font(12.0))
                        .color(rgb(theme.text_muted)),
                    );
                    if !installed {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "Portable build: the update downloads to your updates folder for manual replacement.",
                            )
                            .font(body_font(11.0))
                            .color(rgb(theme.text_muted)),
                        );
                    }
                    paint_patch_notes(ui, release, theme);
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if pill_button(ui, "Download Update", true, theme, None).clicked() {
                            action = UpdateModalAction::Download;
                        }
                        if pill_button(ui, "Not Now", false, theme, None).clicked() {
                            keep_open = false;
                        }
                    });
                }
                UpdatePhase::Downloading { release } => {
                    ui.label(
                        RichText::new(format!("Downloading OLauncher v{}", release.version))
                            .font(semi_font(18.0))
                            .color(rgb(theme.text)),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(16.0).color(rgb(theme.accent)));
                        ui.label(
                            RichText::new("Downloading and verifying SHA-256 checksum...")
                                .font(body_font(12.0))
                                .color(rgb(theme.text_muted)),
                        );
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "You can keep using OLauncher. Installation waits for your confirmation.",
                        )
                        .font(body_font(11.0))
                        .color(rgb(theme.text_muted)),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if pill_button(ui, "Hide", false, theme, None).clicked() {
                            keep_open = false;
                        }
                    });
                }
                UpdatePhase::Ready { release, .. } => {
                    ui.label(
                        RichText::new(format!("Install OLauncher v{}?", release.version))
                            .font(semi_font(18.0))
                            .color(rgb(theme.text)),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(if installed {
                            "The update was downloaded and verified. Restart OLauncher to finish installing, then pick up right where you left off."
                        } else {
                            "The update was downloaded and verified. Portable build: replace your current olauncher.exe with the downloaded file in the updates folder."
                        })
                        .font(body_font(12.0))
                        .color(rgb(theme.text_muted)),
                    );
                    paint_patch_notes(ui, release, theme);
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if installed {
                            if pill_button(ui, "Install & Restart", true, theme, None).clicked() {
                                action = UpdateModalAction::Install;
                            }
                        } else if pill_button(ui, "Open Updates Folder", true, theme, None).clicked()
                        {
                            action = UpdateModalAction::OpenFolder;
                        }
                        if pill_button(ui, "Not Now", false, theme, None).clicked() {
                            keep_open = false;
                        }
                    });
                }
                _ => {}
            }
        });

    if !keep_open {
        *open = false;
    }
    action
}
