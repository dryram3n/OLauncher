//! Uninstall flow for the installed OLauncher build (`olauncher.exe --uninstall`).
//!
//! The GUI window lets the user confirm, optionally purges `%APPDATA%\OLauncher`, and
//! then hands exe/folder removal to a tiny detached PowerShell helper because Windows
//! cannot delete a running executable. `--uninstall --silent [--purge]` runs the same
//! cleanup headlessly (used by tests and automation).

use crate::install_core as core;
use crate::installer_ui as kit;
use eframe::egui::{self, Align2, Pos2, Sense, Ui, Vec2};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

#[derive(Debug, Clone)]
struct InstallTarget {
    exe: PathBuf,
    dir: PathBuf,
}

#[derive(Debug, Clone)]
struct Summary {
    removed_shortcuts: usize,
    purged: bool,
}

enum Msg {
    Step(f32, String),
    Done(Result<Summary, String>),
}

enum Page {
    Confirm,
    Progress,
    Done(Summary),
    Blocked(String),
}

struct UninstallApp {
    target: Result<InstallTarget, String>,
    version: String,
    purge: bool,
    page: Page,
    icon: egui::TextureHandle,
    rx: Option<Receiver<Msg>>,
    pending_self_delete: Option<InstallTarget>,
    progress_target: f32,
    progress_shown: f32,
    status: String,
    last_tick: Instant,
}

impl Drop for UninstallApp {
    fn drop(&mut self) {
        if let Some(target) = self.pending_self_delete.take() {
            let _ = spawn_self_delete_helper(&target);
        }
    }
}

impl UninstallApp {
    fn new(cc: &eframe::CreationContext<'_>, default_purge: bool) -> Self {
        kit::install_fonts(&cc.egui_ctx);
        kit::apply_style(&cc.egui_ctx);
        let target = resolve_target();
        let page = match &target {
            Ok(_) => Page::Confirm,
            Err(e) => Page::Blocked(e.clone()),
        };
        Self {
            target,
            version: env!("CARGO_PKG_VERSION").to_string(),
            purge: default_purge,
            page,
            icon: kit::install_icon(&cc.egui_ctx),
            rx: None,
            pending_self_delete: None,
            progress_target: 0.0,
            progress_shown: 0.0,
            status: "Preparing...".to_string(),
            last_tick: Instant::now(),
        }
    }

    fn start_uninstall(&mut self, ctx: &egui::Context) {
        let Ok(target) = self.target.clone() else {
            return;
        };
        let purge = self.purge;
        let (tx, rx) = channel::<Msg>();
        self.rx = Some(rx);
        self.page = Page::Progress;
        self.progress_target = 0.04;
        self.progress_shown = 0.0;
        self.status = "Preparing...".to_string();
        self.last_tick = Instant::now();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let sender = tx.clone();
            let progress = |fraction: f32, status: &str| {
                let _ = sender.send(Msg::Step(fraction, status.to_string()));
                ctx.request_repaint();
            };
            let result = perform_cleanup(&target, purge, Some(std::process::id()), false, &progress);
            let _ = tx.send(Msg::Done(result));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let mut finished: Option<Result<Summary, String>> = None;
        let mut disconnected = false;
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(Msg::Step(fraction, status)) => {
                        self.progress_target = fraction;
                        self.status = status;
                    }
                    Ok(Msg::Done(result)) => {
                        finished = Some(result);
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if let Some(result) = finished {
            self.rx = None;
            match result {
                Ok(summary) => {
                    self.progress_target = 1.0;
                    self.progress_shown = 1.0;
                    // Defer spawning the self-delete helper until the window actually closes
                    // so leaving the Done screen open >30s never orphans olauncher.exe.
                    if let Ok(target) = self.target.clone() {
                        self.pending_self_delete = Some(target);
                    }
                    self.page = Page::Done(summary);
                }
                Err(e) => self.page = Page::Blocked(e),
            }
        } else if disconnected {
            self.rx = None;
            self.page = Page::Blocked(
                "The uninstall worker stopped unexpectedly. Please try again.".to_string(),
            );
        }
    }
}

impl eframe::App for UninstallApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().clamp(0.001, 0.1);
        self.last_tick = now;

        self.poll();
        let busy = matches!(self.page, Page::Progress);
        if busy {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            let k = (dt * 9.0).min(1.0);
            self.progress_shown += (self.progress_target - self.progress_shown) * k;
            if (self.progress_target - self.progress_shown).abs() < 0.002 {
                self.progress_shown = self.progress_target;
            }
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        let full = ui.max_rect();
        kit::paint_background(ui.painter(), full);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(28, 22)))
            .show(ui, |ui| match &self.page {
                Page::Confirm => self.render_confirm(ui, &ctx),
                Page::Progress => self.render_progress(ui),
                Page::Done(summary) => self.render_done(ui, &ctx, summary),
                Page::Blocked(message) => self.render_blocked(ui, &ctx, message.clone()),
            });
    }
}

impl UninstallApp {
    fn header(&self, ui: &mut Ui, title: &str, subtitle: &str) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(14.0, 0.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
            kit::paint_icon(ui.painter(), &self.icon, rect);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(title)
                        .font(kit::semibold(22.0))
                        .color(kit::TEXT),
                );
                ui.add_space(1.0);
                ui.label(
                    egui::RichText::new(subtitle)
                        .font(kit::body(12.5))
                        .color(kit::MUTED),
                );
            });
        });
    }

    fn render_confirm(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Ok(target) = self.target.clone() else {
            return;
        };
        self.header(
            ui,
            "Uninstall OLauncher",
            "Remove OLauncher from this PC. This only affects your Windows user account.",
        );
        ui.add_space(16.0);

        let dir_text = core::clean_path_string(&target.dir);
        let mut uninstall_clicked = false;
        let mut cancel_clicked = false;

        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            kit::kv_row(ui, "Installed version", &self.version, kit::TEXT);
            kit::kv_row(ui, "Install location", &dir_text, kit::TEXT);
            ui.add_space(6.0);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, 0.0, kit::with_alpha(kit::BORDER, 0.55));
            ui.add_space(6.0);
            for line in [
                "Program files in the install folder",
                "Desktop and Start Menu shortcuts",
                "Startup entry and Windows registry keys",
                "Cached update downloads",
            ] {
                ui.label(
                    egui::RichText::new(format!("•  {line}"))
                        .font(kit::body(12.5))
                        .color(kit::MUTED),
                );
            }
        });

        ui.add_space(10.0);
        kit::card(ui, |ui| {
            kit::checkbox_row(
                ui,
                &mut self.purge,
                "Also delete my settings, library, and artwork",
                "%APPDATA%\\OLauncher - profile, saved themes, custom covers, and cached art",
                true,
            );
        });

        ui.add_space(14.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if kit::button(ui, "Uninstall", kit::ButtonKind::Danger, true).clicked() {
                uninstall_clicked = true;
            }
            if kit::button(ui, "Cancel", kit::ButtonKind::Secondary, true).clicked() {
                cancel_clicked = true;
            }
        });

        if uninstall_clicked {
            self.start_uninstall(ctx);
        } else if cancel_clicked {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn render_progress(&self, ui: &mut Ui) {
        self.header(
            ui,
            "Uninstalling OLauncher",
            "Removing shortcuts, registry entries, and program files.",
        );
        ui.add_space(18.0);
        kit::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(&self.status)
                        .font(kit::semibold(13.0))
                        .color(kit::TEXT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("{:.0}%", self.progress_shown * 100.0))
                            .font(kit::semibold(12.5))
                            .color(kit::ACCENT),
                    );
                });
            });
            ui.add_space(8.0);
            kit::progress_bar(ui, self.progress_shown, 10.0);
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("This only takes a moment. Please keep this window open.")
                    .font(kit::body(11.5))
                    .color(kit::MUTED),
            );
        });
    }

    fn render_done(&self, ui: &mut Ui, ctx: &egui::Context, summary: &Summary) {
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 84.0), Sense::hover());
        let painter = ui.painter();
        let center = Pos2::new(rect.center().x, rect.top() + 32.0);
        kit::paint_check_badge(painter, center, 25.0, kit::SUCCESS);
        painter.text(
            Pos2::new(rect.center().x, rect.top() + 68.0),
            Align2::CENTER_CENTER,
            "OLauncher has been uninstalled",
            kit::semibold(20.0),
            kit::TEXT,
        );
        ui.add_space(10.0);
        kit::card(ui, |ui| {
            let shortcuts = if summary.removed_shortcuts == 0 {
                "None found".to_string()
            } else {
                format!("{} removed", summary.removed_shortcuts)
            };
            kit::kv_row(ui, "Shortcuts", &shortcuts, kit::TEXT);
            kit::kv_row(
                ui,
                "Settings & library",
                if summary.purged {
                    "Removed"
                } else {
                    "Kept in %APPDATA%\\OLauncher"
                },
                kit::TEXT,
            );
            kit::kv_row(ui, "Registry & startup entries", "Removed", kit::TEXT);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "The remaining program files are cleaned up when this window closes.",
                )
                .font(kit::body(11.5))
                .color(kit::MUTED),
            );
        });
        ui.add_space(14.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if kit::button(ui, "Close", kit::ButtonKind::Primary, true).clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn render_blocked(&self, ui: &mut Ui, ctx: &egui::Context, message: String) {
        self.header(
            ui,
            "Couldn't uninstall OLauncher",
            "The uninstaller stopped before finishing.",
        );
        ui.add_space(16.0);
        kit::card(ui, |ui| {
            ui.label(
                egui::RichText::new(message)
                    .font(kit::body(13.0))
                    .color(kit::DANGER),
            );
        });
        ui.add_space(14.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if kit::button(ui, "Close", kit::ButtonKind::Secondary, true).clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if kit::button(ui, "Open install folder", kit::ButtonKind::Ghost, true).clicked() {
                let dir = match &self.target {
                    Ok(target) => target.dir.clone(),
                    Err(_) => core::default_install_dir(),
                };
                if dir.is_dir() {
                    let _ = open::that(&dir);
                }
            }
        });
    }
}

fn resolve_target() -> Result<InstallTarget, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Failed locating the OLauncher executable: {e}"))?;
    let file_ok = exe
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case(core::EXE_NAME))
        .unwrap_or(false);
    if !file_ok {
        return Err(
            "Run the uninstaller from the installed olauncher.exe (Windows Settings > Apps > OLauncher > Uninstall)."
                .to_string(),
        );
    }
    let dir = exe
        .parent()
        .ok_or_else(|| "Could not determine the install folder.".to_string())?
        .to_path_buf();

    if core::is_drive_root(&dir) {
        return Err("Refused to uninstall from a drive root folder.".to_string());
    }

    let info = core::read_registry_info();
    let registered = info
        .install_path
        .as_deref()
        .map(|p| core::same_path(p, &dir))
        .unwrap_or(false)
        || info
            .own_location
            .as_deref()
            .map(|p| core::same_path(p, &dir))
            .unwrap_or(false)
        || core::same_path(&core::default_install_dir(), &dir);
    if !registered {
        return Err(format!(
            "OLauncher isn't installed in '{}'. Use the setup program or the uninstall entry in Windows Settings to remove an installed copy.",
            dir.display()
        ));
    }
    Ok(InstallTarget { exe, dir })
}

fn perform_cleanup(
    target: &InstallTarget,
    purge: bool,
    skip_pid: Option<u32>,
    spawn_helper_now: bool,
    progress: &dyn Fn(f32, &str),
) -> Result<Summary, String> {
    progress(0.08, "Closing running OLauncher...");
    if let Err(e) = core::stop_running_olauncher(&target.dir, skip_pid) {
        return Err(format!("Could not stop running OLauncher instance: {e}"));
    }

    progress(0.26, "Removing shortcuts...");
    let removed_shortcuts = core::remove_shortcuts_for_exe(&target.exe);

    progress(0.44, "Removing registry entries...");
    // If this copy was originally installed by the classic Inno Setup installer and the
    // takeover left its uninstaller files behind, clean them up too.
    core::cleanup_legacy_inno(&target.dir);
    core::remove_registry_for_install(&target.exe);

    progress(0.60, "Removing leftover files...");
    core::remove_install_leftovers(&target.dir);

    progress(0.72, "Removing update cache...");
    core::remove_updates_cache();

    if purge {
        progress(0.84, "Deleting settings, library, and artwork...");
        // Rust's fs::remove_dir_all does not traverse Windows junctions/symlinks.
        core::remove_user_data()?;
    }

    if spawn_helper_now {
        progress(0.94, "Finishing up...");
        spawn_self_delete_helper(target)?;
    }
    Ok(Summary {
        removed_shortcuts,
        purged: purge,
    })
}

fn spawn_self_delete_helper(target: &InstallTarget) -> Result<(), String> {
    // Removed PowerShell 5.1 Remove-Item -Recurse on OL_APPDATA (symlink escape risk).
    // User data is already purged by Rust's symlink-safe remove_user_data().
    let script = r#"
$ErrorActionPreference = 'SilentlyContinue';
$procId = [int]$env:OL_PID;
$expectedExe = $env:OL_EXE;
for ($i = 0; $i -lt 120; $i++) {
  $p = Get-Process -Id $procId -ErrorAction SilentlyContinue;
  if (-not $p) { break }
  if ($p.Path -and ($p.Path -ine $expectedExe)) { break }
  Start-Sleep -Milliseconds 250;
}
Start-Sleep -Milliseconds 250;
$exe = $env:OL_EXE;
$dir = $env:OL_DIR;
$targets = @($exe, "$($exe).bak", "$($exe).new");
for ($i = 0; $i -lt 40; $i++) {
  $left = $false;
  foreach ($f in $targets) {
    if (Test-Path -LiteralPath $f) {
      try { Remove-Item -LiteralPath $f -Force -ErrorAction Stop } catch { $left = $true }
    }
  }
  if (-not $left) { break }
  Start-Sleep -Milliseconds 150;
}
if (Test-Path -LiteralPath $dir) {
  $remaining = @(Get-ChildItem -LiteralPath $dir -Force -ErrorAction SilentlyContinue);
  if ($remaining.Count -eq 0) { Remove-Item -LiteralPath $dir -Force -ErrorAction SilentlyContinue }
}
"#;
    let ps = crate::launcher::powershell_exe();
    let mut cmd = Command::new(ps);
    cmd.current_dir(std::env::temp_dir())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .env("OL_PID", std::process::id().to_string())
        .env("OL_EXE", core::clean_path_string(&target.exe))
        .env("OL_DIR", core::clean_path_string(&target.dir))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed scheduling file cleanup: {e}"))
}

/// Headless uninstall used by automation and tests. Returns once cleanup is scheduled;
/// the current process still needs to exit before the helper removes `olauncher.exe`.
pub fn uninstall_silent(purge: bool) -> Result<(), String> {
    let target = resolve_target()?;
    let _ = perform_cleanup(&target, purge, Some(std::process::id()), true, &|_, _| {})?;
    Ok(())
}

pub fn run_window(default_purge: bool) -> eframe::Result<()> {
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) = wgpu_options.wgpu_setup {
        create_new.instance_descriptor.backends =
            eframe::wgpu::Backends::DX12 | eframe::wgpu::Backends::VULKAN;
    }
    let viewport = egui::ViewportBuilder::default()
        .with_title("Uninstall OLauncher")
        .with_inner_size([620.0, 520.0])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_icon(kit::app_icon());
    let options = eframe::NativeOptions {
        viewport,
        wgpu_options,
        ..Default::default()
    };
    eframe::run_native(
        "Uninstall OLauncher",
        options,
        Box::new(move |cc| Ok(Box::new(UninstallApp::new(cc, default_purge)))),
    )
}
