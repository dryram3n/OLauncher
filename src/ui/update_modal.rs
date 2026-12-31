use crate::models::ThemeConfig;
use crate::theme::{rgb, rgba};
use crate::ui::components::{body_font, mono_font, pill_button, semi_font};
use crate::updater::{UpdatePhase, Version};
use eframe::egui::{self, Align2, CornerRadius, RichText, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateModalAction {
    None,
    Download,
    Install,
    OpenFolder,
}

/// Modal prompting the user at each stage of a downloaded or available update.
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
            ui.set_width(420.0);
            ui.label(
                RichText::new("SOFTWARE UPDATE")
                    .font(mono_font(10.0))
                    .color(rgb(theme.accent)),
            );
            ui.add_space(6.0);

            match phase {
                UpdatePhase::Available(release) => {
                    ui.label(
                        RichText::new(format!("OLauncher v{} is available", release.version))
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
                    let notes: Vec<&str> = release
                        .notes
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .take(3)
                        .collect();
                    if !notes.is_empty() {
                        ui.add_space(8.0);
                        let mut snippet = notes.join("\n");
                        if snippet.chars().count() > 280 {
                            snippet = snippet.chars().take(280).collect::<String>() + "...";
                        }
                        ui.label(
                            RichText::new(snippet)
                                .font(body_font(11.0))
                                .color(rgb(theme.text_muted)),
                        );
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if pill_button(ui, "Download Update", true, theme, None).clicked() {
                            action = UpdateModalAction::Download;
                        }
                        if pill_button(ui, "Later", false, theme, None).clicked() {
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
                        RichText::new("You can keep using OLauncher. Installation waits for your confirmation.")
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
                        RichText::new(format!("OLauncher v{} is ready", release.version))
                            .font(semi_font(18.0))
                            .color(rgb(theme.text)),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(if installed {
                            "The update was downloaded and verified. OLauncher will restart to finish installing."
                        } else {
                            "The update was downloaded and verified. Portable build: replace your current olauncher.exe with the downloaded file in the updates folder."
                        })
                        .font(body_font(12.0))
                        .color(rgb(theme.text_muted)),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if installed {
                            if pill_button(ui, "Install & Restart", true, theme, None).clicked() {
                                action = UpdateModalAction::Install;
                            }
                        } else if pill_button(ui, "Open Updates Folder", true, theme, None).clicked() {
                            action = UpdateModalAction::OpenFolder;
                        }
                        if pill_button(ui, "Later", false, theme, None).clicked() {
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
