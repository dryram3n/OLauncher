//! OLauncher Setup: branded per-user installer, updater, repair tool, and uninstaller.
//!
//! The app binary is embedded at build time (see `build.rs`). Setup opens a dark egui
//! wizard that matches OLauncher's Obsidian theme:
//!   detect existing install -> choose action -> configure -> progress -> finish.
//!
//! It writes the same per-user layout the in-app auto-updater expects:
//!   `HKCU\Software\OLauncher\InstallPath` -> folder containing `olauncher.exe`.
//!
//! Silent mode (automation and tests):
//!   olauncher-setup.exe --silent [--dir <path>] [--no-desktop] [--no-start-menu] [--startup] [--launch]
//!   olauncher-setup.exe --silent --uninstall [--purge] [--dir <path>]

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../install_core.rs"]
mod install_core;
#[path = "../installer_ui.rs"]
mod installer_ui;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Pos2, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use install_core::{ExistingInstall, InstalledKind};
use installer_ui as kit;
use std::cmp::Ordering;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

const SETUP_VERSION: &str = env!("CARGO_PKG_VERSION");
const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/olauncher_payload.exe"));
const WINDOW_TITLE: &str = "OLauncher Setup";
/// Fixed footer height so pages with a button row and pages with only a status
/// label keep the same layout. Dynamic panel heights would shrink on the progress
/// page and stay too small on the finish page.
const FOOTER_HEIGHT: f32 = 95.0;
const COPY_CHUNK: usize = 128 * 1024;
const EXTRA_SPACE_MARGIN: u64 = 4 * 1024 * 1024;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ---------------------------------------------------------------------------------------
// Entry point and silent mode
// ---------------------------------------------------------------------------------------

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse_cli(&args) {
        Ok(cli) => cli,
        Err(message) => {
            let wants_silent = args.iter().any(|a| is_silent_flag(a));
            if wants_silent {
                eprintln!("olauncher-setup: {message}");
                std::process::exit(2);
            }
            native_error(&format!(
                "{message}\n\nRun with --help to see the available options."
            ));
            std::process::exit(2);
        }
    };

    if cli.help {
        print_usage();
        return;
    }

    if cli.silent {
        match run_silent(&cli) {
            Ok(()) => std::process::exit(0),
            Err(message) => {
                eprintln!("olauncher-setup: {message}");
                std::process::exit(1);
            }
        }
    }

    if let Err(err) = run_gui() {
        native_error(&format!(
            "OLauncher Setup could not open its window.\n\n{err}"
        ));
    }
}

fn print_usage() {
    println!(
        "OLauncher Setup {SETUP_VERSION}\n\n\
Usage:\n  olauncher-setup.exe\n  olauncher-setup.exe --silent [options]\n\n\
Options:\n  --silent, /S              Run without a window (install, update, or repair)\n  --dir <path>              Install folder (default: %LOCALAPPDATA%\\Programs\\OLauncher)\n  --no-desktop              Don't create a desktop shortcut\n  --no-start-menu           Don't create a Start Menu shortcut\n  --startup                 Start OLauncher with Windows\n  --launch                  Launch OLauncher when setup finishes\n  --uninstall               With --silent: uninstall instead of install\n  --purge                   With --uninstall: also delete %APPDATA%\\OLauncher\n  --help                    Show this help"
    );
}

fn is_silent_flag(arg: &str) -> bool {
    matches!(
        arg.to_ascii_lowercase().as_str(),
        "--silent" | "/s" | "-silent"
    )
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Cli {
    silent: bool,
    dir: Option<String>,
    no_desktop: bool,
    no_start_menu: bool,
    startup: bool,
    launch: bool,
    uninstall: bool,
    purge: bool,
    help: bool,
}

fn parse_cli(args: &[String]) -> Result<Cli, String> {
    let mut cli = Cli::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let lower = arg.to_ascii_lowercase();
        if is_silent_flag(arg) {
            cli.silent = true;
        } else if lower == "--dir" || lower == "/dir" {
            i += 1;
            let value = args
                .get(i)
                .ok_or_else(|| "--dir needs a folder path.".to_string())?;
            if value.trim().is_empty() {
                return Err("--dir needs a folder path.".to_string());
            }
            cli.dir = Some(value.clone());
        } else if lower.starts_with("--dir=") {
            let value = &arg[6..];
            if value.trim().is_empty() {
                return Err("--dir needs a folder path.".to_string());
            }
            cli.dir = Some(value.to_string());
        } else if lower.starts_with("/dir=") {
            let value = &arg[5..];
            if value.trim().is_empty() {
                return Err("--dir needs a folder path.".to_string());
            }
            cli.dir = Some(value.to_string());
        } else if lower == "--no-desktop" {
            cli.no_desktop = true;
        } else if lower == "--no-start-menu" {
            cli.no_start_menu = true;
        } else if lower == "--startup" {
            cli.startup = true;
        } else if lower == "--launch" {
            cli.launch = true;
        } else if lower == "--uninstall" {
            cli.uninstall = true;
        } else if lower == "--purge" {
            cli.purge = true;
        } else if matches!(lower.as_str(), "--help" | "-h" | "/?" | "/help") {
            cli.help = true;
        } else {
            return Err(format!("Unknown option: {arg}"));
        }
        i += 1;
    }
    Ok(cli)
}

fn run_silent(cli: &Cli) -> Result<(), String> {
    let reporter = Reporter {
        tx: None,
        ctx: None,
    };
    let existing = install_core::detect_existing_install();

    if cli.uninstall {
        let target = resolve_uninstall_target(existing, cli.dir.as_deref())?;
        let outcome = perform_uninstall(&target, cli.purge, &reporter)?;
        if !outcome.warnings.is_empty() {
            return Err(outcome.warnings.join(" "));
        }
        return Ok(());
    }

    if !payload_ok() {
        return Err(
            "This setup build has no OLauncher program embedded. Build `olauncher` first, then rebuild `olauncher-setup` with OLAUNCHER_PAYLOAD pointing at it."
                .to_string(),
        );
    }

    let explicit_dir = match cli.dir.as_deref() {
        Some(raw) => Some(install_core::normalize_install_dir(raw)?),
        None => None,
    };

    let matching_existing = match (&existing, &explicit_dir) {
        (Some(found), Some(dir)) if install_core::same_path(&found.dir, dir) => Some(found.clone()),
        (Some(found), None) => Some(found.clone()),
        _ => None,
    };

    // Enforce downgrade protection whenever any newer OLauncher is already installed, even if --dir differs.
    if let Some(found) = &existing
        && relation(found.version.as_deref()) == Relation::InstalledNewer
    {
        let installed_text = found
            .version
            .clone()
            .unwrap_or_else(|| "unknown".to_string());
        return Err(format!(
            "A newer OLauncher ({installed_text}) is already installed at '{}'. Setup won't downgrade it. Run `olauncher-setup.exe --silent --uninstall` first if you really want to replace it.",
            install_core::clean_path_string(&found.dir)
        ));
    }

    let (mode, dir, desktop, start_menu, startup) = match matching_existing {
        Some(found) => {
            let mode = match relation(found.version.as_deref()) {
                Relation::SetupNewer => InstallMode::Update,
                Relation::Same | Relation::Unknown => InstallMode::Repair,
                Relation::InstalledNewer => unreachable!(),
            };
            let desktop = (mode == InstallMode::Repair || found.desktop_shortcut) && !cli.no_desktop;
            let start_menu =
                (mode == InstallMode::Repair || found.start_menu_shortcut) && !cli.no_start_menu;
            let startup = if cli.startup {
                true
            } else {
                found.startup_enabled
            };
            (mode, found.dir.clone(), desktop, start_menu, startup)
        }
        None => {
            let dir = explicit_dir.unwrap_or_else(install_core::default_install_dir);
            (
                InstallMode::Fresh,
                dir,
                !cli.no_desktop,
                !cli.no_start_menu,
                cli.startup,
            )
        }
    };

    let job = InstallJob {
        mode,
        dir_text: install_core::clean_path_string(&dir),
        desktop,
        start_menu,
        startup,
        launch: cli.launch,
    };
    let outcome = perform_install(&job, &reporter)?;
    if job.launch {
        spawn_launch(&outcome.exe);
    }
    for warning in &outcome.warnings {
        eprintln!("olauncher-setup: warning: {warning}");
    }
    Ok(())
}

fn resolve_uninstall_target(
    existing: Option<ExistingInstall>,
    dir_arg: Option<&str>,
) -> Result<ExistingInstall, String> {
    if let Some(raw) = dir_arg {
        let dir = install_core::normalize_install_dir(raw)?;
        if let Some(found) = existing
            .as_ref()
            .filter(|found| install_core::same_path(&found.dir, &dir))
        {
            return Ok(found.clone());
        }
        let exe = install_core::exe_path_in(&dir);
        return Ok(ExistingInstall {
            dir,
            exe_present: exe.is_file(),
            exe,
            version: None,
            // Never run an Inno uninstaller from an explicit folder unless the registry
            // confirmed it belongs to OLauncher; manual cleanup is safe either way.
            kind: InstalledKind::Unmanaged,
            legacy_uninstaller: None,
            desktop_shortcut: false,
            start_menu_shortcut: false,
            startup_enabled: false,
        });
    }
    existing.ok_or_else(|| "No installed OLauncher was found to uninstall.".to_string())
}

fn native_error(message: &str) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

        let title = install_core::ensure_wide(WINDOW_TITLE);
        let text = install_core::ensure_wide(message);
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
    #[cfg(not(windows))]
    eprintln!("{message}");
}

// ---------------------------------------------------------------------------------------
// Core types
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum InstallMode {
    Fresh,
    Update,
    Repair,
    Uninstall,
}

/// How the installed copy compares to this setup build.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Relation {
    /// Installed version is older than setup: an update is available.
    SetupNewer,
    Same,
    /// Installed version is newer than setup: never downgrade automatically.
    InstalledNewer,
    Unknown,
}

fn relation(installed: Option<&str>) -> Relation {
    match installed.and_then(|v| install_core::compare_versions(v, SETUP_VERSION)) {
        Some(Ordering::Less) => Relation::SetupNewer,
        Some(Ordering::Equal) => Relation::Same,
        Some(Ordering::Greater) => Relation::InstalledNewer,
        None => Relation::Unknown,
    }
}

fn payload_ok() -> bool {
    !PAYLOAD.is_empty()
}

fn needed_space() -> u64 {
    PAYLOAD.len() as u64 + EXTRA_SPACE_MARGIN
}

struct FormState {
    mode: InstallMode,
    dir_text: String,
    desktop: bool,
    start_menu: bool,
    startup: bool,
    launch: bool,
    purge: bool,
    existing: Option<ExistingInstall>,
    dir_error: Option<String>,
}

impl FormState {
    fn fresh() -> Self {
        Self {
            mode: InstallMode::Fresh,
            dir_text: install_core::clean_path_string(&install_core::default_install_dir()),
            desktop: true,
            start_menu: true,
            startup: false,
            launch: true,
            purge: false,
            existing: None,
            dir_error: None,
        }
    }

    fn for_existing(existing: &ExistingInstall, mode: InstallMode) -> Self {
        let repair = mode == InstallMode::Repair;
        Self {
            mode,
            dir_text: install_core::clean_path_string(&existing.dir),
            desktop: repair || existing.desktop_shortcut,
            start_menu: repair || existing.start_menu_shortcut,
            startup: existing.startup_enabled,
            launch: true,
            purge: false,
            existing: Some(existing.clone()),
            dir_error: None,
        }
    }

    fn for_uninstall(existing: &ExistingInstall) -> Self {
        Self {
            mode: InstallMode::Uninstall,
            dir_text: install_core::clean_path_string(&existing.dir),
            desktop: false,
            start_menu: false,
            startup: false,
            launch: false,
            purge: false,
            existing: Some(existing.clone()),
            dir_error: None,
        }
    }
}

#[derive(Clone)]
struct Outcome {
    mode: InstallMode,
    dir: PathBuf,
    exe: PathBuf,
    version: String,
    warnings: Vec<String>,
    removed_shortcuts: usize,
    purged: bool,
    launch: bool,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    startup_enabled: bool,
    dir_remaining: bool,
}

enum Msg {
    Step { index: usize, fraction: f32 },
    Progress(f32),
    Done(Result<Outcome, String>),
}

/// Sends progress messages to the GUI; a no-op in silent mode.
struct Reporter<'a> {
    tx: Option<&'a Sender<Msg>>,
    ctx: Option<&'a egui::Context>,
}

impl Reporter<'_> {
    fn step(&self, index: usize, fraction: f32) {
        if let (Some(tx), Some(ctx)) = (self.tx, self.ctx) {
            let _ = tx.send(Msg::Step {
                index,
                fraction: fraction.clamp(0.0, 1.0),
            });
            ctx.request_repaint();
        }
    }

    fn fraction(&self, fraction: f32) {
        if let (Some(tx), Some(ctx)) = (self.tx, self.ctx) {
            let _ = tx.send(Msg::Progress(fraction.clamp(0.0, 1.0)));
            ctx.request_repaint();
        }
    }
}

#[derive(Clone)]
struct InstallJob {
    mode: InstallMode,
    dir_text: String,
    desktop: bool,
    start_menu: bool,
    startup: bool,
    launch: bool,
}

// ---------------------------------------------------------------------------------------
// Background work
// ---------------------------------------------------------------------------------------

fn locked_error(dir: &Path, action: &str, err: &std::io::Error) -> String {
    let dir_text = install_core::clean_path_string(dir);
    let code = err.raw_os_error();
    if code == Some(206) {
        return format!(
            "The install path '{dir_text}' is too long for Windows. Choose a shorter folder."
        );
    }
    let blocked = matches!(code, Some(5) | Some(32) | Some(33))
        || matches!(
            err.kind(),
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::AlreadyExists
        );
    if blocked {
        format!(
            "Couldn't {action} olauncher.exe in '{dir_text}'. Close OLauncher and any security tool scanning the folder, then try again. ({err})"
        )
    } else {
        format!("Couldn't {action} olauncher.exe in '{dir_text}': {err}")
    }
}

fn legacy_uninstaller_in(existing: &ExistingInstall) -> Option<PathBuf> {
    if existing.kind != InstalledKind::LegacyInno {
        return None;
    }
    let path = existing.dir.join("unins000.exe");
    if path.is_file() { Some(path) } else { None }
}

fn perform_install(job: &InstallJob, reporter: &Reporter<'_>) -> Result<Outcome, String> {
    reporter.step(0, 0.01);

    if !payload_ok() {
        return Err(
            "This setup build has no OLauncher program embedded. Build `olauncher` first, then rebuild `olauncher-setup`."
                .to_string(),
        );
    }

    let dir = install_core::normalize_install_dir(&job.dir_text)?;
    let exe = install_core::exe_path_in(&dir);
    let dir_text = install_core::clean_path_string(&dir);
    let payload_len = PAYLOAD.len() as u64;

    if let Some(free) = install_core::free_space_bytes(&dir) {
        let needed = needed_space();
        if free < needed {
            return Err(format!(
                "Not enough free space in '{dir_text}'. Setup needs {} but only {} is available on this drive.",
                install_core::format_size(needed),
                install_core::format_size(free)
            ));
        }
    }

    if dir.exists() && !dir.is_dir() {
        return Err(format!(
            "'{dir_text}' is a file, not a folder. Choose a different install location."
        ));
    }

    reporter.step(0, 0.02);
    fs::create_dir_all(&dir).map_err(|e| {
        let code = e.raw_os_error();
        if matches!(code, Some(5) | Some(32) | Some(33)) {
            format!(
                "Couldn't create '{dir_text}'. Choose a folder you can write to, such as one under your user profile. ({e})"
            )
        } else {
            format!("Couldn't create '{dir_text}': {e}")
        }
    })?;

    reporter.step(1, 0.05);
    install_core::stop_running_olauncher(&dir, None)?;

    // Stage the new executable next to the old one, then swap. This mirrors the
    // updater's `.bak` convention so a failed swap can always be rolled back.
    reporter.step(2, 0.10);
    let tmp = dir.join("olauncher.exe.new");
    let mut file = fs::File::create(&tmp).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        locked_error(&dir, "write to", &e)
    })?;
    let mut written = 0usize;
    for chunk in PAYLOAD.chunks(COPY_CHUNK) {
        file.write_all(chunk).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Couldn't copy OLauncher files into '{dir_text}': {e}")
        })?;
        written += chunk.len();
        let fraction = 0.10 + 0.66 * (written as f32 / payload_len as f32);
        reporter.fraction(fraction);
    }
    file.flush()
        .and_then(|_| file.sync_all())
        .map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Couldn't finish writing OLauncher files: {e}")
        })?;
    drop(file);

    reporter.step(3, 0.78);
    let bak = dir.join("olauncher.exe.bak");
    if bak.exists() {
        let _ = install_core::remove_file_retry(&bak, 8);
    }
    let had_existing = exe.exists();
    if had_existing {
        let mut moved = false;
        let mut last_err = None;
        for _ in 0..10 {
            match fs::rename(&exe, &bak) {
                Ok(()) => {
                    moved = true;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    std::thread::sleep(Duration::from_millis(120));
                }
            }
        }
        if !moved {
            let _ = fs::remove_file(&tmp);
            return Err(locked_error(
                &dir,
                "replace",
                &last_err.unwrap_or_else(|| std::io::Error::other("locked")),
            ));
        }
    }
    let mut swapped = false;
    let mut swap_err = None;
    for _ in 0..10 {
        match fs::rename(&tmp, &exe) {
            Ok(()) => {
                swapped = true;
                break;
            }
            Err(e) => {
                swap_err = Some(e);
                std::thread::sleep(Duration::from_millis(120));
            }
        }
    }
    if !swapped {
        if had_existing {
            let _ = fs::rename(&bak, &exe);
        }
        let _ = fs::remove_file(&tmp);
        return Err(locked_error(
            &dir,
            "replace",
            &swap_err.unwrap_or_else(|| std::io::Error::other("locked")),
        ));
    }
    let mut warnings: Vec<String> = Vec::new();
    if had_existing && !install_core::remove_file_retry(&bak, 8) {
        warnings.push(format!(
            "The previous version was left as '{}' and will be cleaned up next time.",
            bak.display()
        ));
    }

    // Take over the registration from an older Inno Setup install in this folder.
    reporter.step(3, 0.84);
    install_core::cleanup_legacy_inno(&dir);

    let estimated_size = payload_len + if bak.exists() { payload_len } else { 0 };
    install_core::write_install_registry(&dir, &exe, SETUP_VERSION, estimated_size).map_err(
        |e| format!("OLauncher files were copied, but Windows registration failed: {e}"),
    )?;

    reporter.step(4, 0.90);
    if let Err(e) = install_core::apply_shortcut_options(&exe, job.desktop, job.start_menu) {
        warnings.push(e);
    }
    if let Err(e) = install_core::sync_start_with_windows(&exe, job.startup) {
        warnings.push(format!("Start with Windows couldn't be updated: {e}"));
    }

    let dir_final = dir.clone();
    reporter.step(4, 1.0);
    Ok(Outcome {
        mode: job.mode,
        dir: dir_final,
        exe,
        version: SETUP_VERSION.to_string(),
        warnings,
        removed_shortcuts: 0,
        purged: false,
        launch: job.launch,
        desktop_shortcut: job.desktop,
        start_menu_shortcut: job.start_menu,
        startup_enabled: job.startup,
        dir_remaining: false,
    })
}

fn run_legacy_uninstaller(unins: &Path, dir: &Path) {
    let mut cmd = Command::new(unins);
    cmd.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    // Inno's uninstaller copies itself to %TEMP% and returns early, so wait for the
    // original process and then poll until the install folder stops changing.
    if let Ok(mut child) = cmd.spawn() {
        let _ = child.wait();
    }
    let deadline = Instant::now() + Duration::from_secs(25);
    let exe = install_core::exe_path_in(dir);
    while Instant::now() < deadline {
        if !exe.exists() && !unins.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    std::thread::sleep(Duration::from_millis(250));
}

fn perform_uninstall(
    existing: &ExistingInstall,
    purge: bool,
    reporter: &Reporter<'_>,
) -> Result<Outcome, String> {
    reporter.step(0, 0.01);
    let dir = existing.dir.clone();
    let dir_text = install_core::clean_path_string(&dir);
    if dir.exists() && !dir.is_dir() {
        return Err(format!(
            "The recorded install location '{dir_text}' is not a folder, so there is nothing to remove there."
        ));
    }
    if install_core::is_drive_root(&dir) {
        return Err("Refused to uninstall from a drive root folder.".to_string());
    }
    let exe = install_core::exe_path_in(&dir);

    let shortcuts_before = [
        install_core::desktop_shortcut_path(),
        install_core::start_menu_shortcut_path(),
    ]
    .into_iter()
    .flatten()
    .filter(|lnk| install_core::shortcut_targets_exe(lnk, &exe))
    .count();

    reporter.step(1, 0.05);
    install_core::stop_running_olauncher(&dir, None)?;

    let legacy_unins = legacy_uninstaller_in(existing);
    let mut next_index = 2usize;
    if let Some(unins) = legacy_unins.as_ref() {
        reporter.step(2, 0.14);
        run_legacy_uninstaller(unins, &dir);
        next_index = 3;
    }

    reporter.step(next_index, 0.58);
    let mut warnings: Vec<String> = Vec::new();
    install_core::cleanup_legacy_inno(&dir);
    let _ = install_core::remove_shortcuts_for_exe(&exe);
    let shortcuts_after = [
        install_core::desktop_shortcut_path(),
        install_core::start_menu_shortcut_path(),
    ]
    .into_iter()
    .flatten()
    .filter(|lnk| install_core::shortcut_targets_exe(lnk, &exe))
    .count();
    let removed_shortcuts = shortcuts_before.saturating_sub(shortcuts_after);
    install_core::remove_registry_for_install(&exe);
    install_core::remove_install_leftovers(&dir);
    if exe.exists() && !install_core::remove_file_retry(&exe, 12) {
        return Err(format!(
            "Couldn't remove '{}'. Close OLauncher if it is still running, then try again.",
            install_core::clean_path_string(&exe)
        ));
    }
    reporter.step(next_index, 0.74);

    install_core::remove_updates_cache();
    if purge {
        reporter.step(next_index, 0.84);
        if let Err(e) = install_core::remove_user_data() {
            warnings.push(format!(
                "Your settings and library could not be fully removed: {e}"
            ));
        }
    }

    install_core::remove_install_leftovers(&dir);
    let _ = install_core::remove_dir_if_empty(&dir);
    let dir_remaining = dir.exists()
        && fs::read_dir(&dir)
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false);
    let final_index = if next_index >= 3 { 4 } else { 3 };
    reporter.step(final_index, 1.0);

    // A leftover legacy key or file that survived an old uninstaller is worth reporting.
    if dir.join("unins000.exe").exists() {
        warnings.push(format!(
            "The classic uninstaller file in '{}' could not be removed.",
            dir_text
        ));
    }

    Ok(Outcome {
        mode: InstallMode::Uninstall,
        dir,
        exe,
        version: existing.version.clone().unwrap_or_default(),
        warnings,
        removed_shortcuts,
        purged: purge,
        launch: false,
        desktop_shortcut: false,
        start_menu_shortcut: false,
        startup_enabled: false,
        dir_remaining,
    })
}

fn spawn_launch(exe: &Path) {
    let mut cmd = Command::new(exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    let _ = cmd.spawn();
}

// ---------------------------------------------------------------------------------------
// GUI state machine
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum RetryKind {
    Install,
    Uninstall,
}

enum Page {
    Placeholder,
    Existing(ExistingInstall),
    Configure,
    UninstallConfirm(ExistingInstall),
    Progress,
    Done(Outcome),
    Failed { message: String, retry: RetryKind },
}

struct ProgressState {
    mode: InstallMode,
    steps: Vec<&'static str>,
    current: usize,
    fraction_target: f32,
    fraction_shown: f32,
    rx: Receiver<Msg>,
}

struct SetupApp {
    icon: egui::TextureHandle,
    form: FormState,
    page: Page,
    progress: Option<ProgressState>,
    last_tick: Instant,
    should_close: bool,
    cached_free_dir: String,
    cached_free_bytes: Option<u64>,
}

const INSTALL_STEPS: [&str; 5] = [
    "Preparing",
    "Closing running OLauncher",
    "Installing files",
    "Registering and creating shortcuts",
    "Finishing up",
];

const UNINSTALL_STEPS: [&str; 4] = [
    "Preparing",
    "Closing running OLauncher",
    "Removing files, shortcuts, and registry entries",
    "Cleaning up",
];

const UNINSTALL_LEGACY_STEPS: [&str; 5] = [
    "Preparing",
    "Closing running OLauncher",
    "Running the classic uninstaller",
    "Removing files, shortcuts, and registry entries",
    "Cleaning up",
];

impl SetupApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        kit::install_fonts(&cc.egui_ctx);
        kit::apply_style(&cc.egui_ctx);
        let existing = install_core::detect_existing_install();
        let (form, page) = match existing {
            Some(found) => (FormState::for_uninstall(&found), Page::Existing(found)),
            None => (FormState::fresh(), Page::Configure),
        };
        Self {
            icon: kit::install_icon(&cc.egui_ctx),
            form,
            page,
            progress: None,
            last_tick: Instant::now(),
            should_close: false,
            cached_free_dir: String::new(),
            cached_free_bytes: None,
        }
    }

    fn start_install(&mut self, ctx: &egui::Context) {
        let job = InstallJob {
            mode: self.form.mode,
            dir_text: self.form.dir_text.clone(),
            desktop: self.form.desktop,
            start_menu: self.form.start_menu,
            startup: self.form.startup,
            launch: self.form.launch,
        };
        let mode = job.mode;
        let (tx, rx) = channel::<Msg>();
        self.progress = Some(ProgressState {
            mode,
            steps: INSTALL_STEPS.to_vec(),
            current: 0,
            fraction_target: 0.01,
            fraction_shown: 0.0,
            rx,
        });
        self.last_tick = Instant::now();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let reporter = Reporter {
                tx: Some(&tx),
                ctx: Some(&ctx),
            };
            let result = perform_install(&job, &reporter);
            let _ = tx.send(Msg::Done(result));
            ctx.request_repaint();
        });
    }

    fn start_uninstall(&mut self, ctx: &egui::Context) {
        let Some(existing) = self.form.existing.clone() else {
            return;
        };
        let purge = self.form.purge;
        let has_legacy = legacy_uninstaller_in(&existing).is_some();
        let steps = if has_legacy {
            UNINSTALL_LEGACY_STEPS.to_vec()
        } else {
            UNINSTALL_STEPS.to_vec()
        };
        let (tx, rx) = channel::<Msg>();
        self.progress = Some(ProgressState {
            mode: InstallMode::Uninstall,
            steps,
            current: 0,
            fraction_target: 0.01,
            fraction_shown: 0.0,
            rx,
        });
        self.last_tick = Instant::now();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let reporter = Reporter {
                tx: Some(&tx),
                ctx: Some(&ctx),
            };
            let result = perform_uninstall(&existing, purge, &reporter);
            let _ = tx.send(Msg::Done(result));
            ctx.request_repaint();
        });
    }

    /// Drains worker messages. Returns a new page when the job has finished.
    fn poll_progress(&mut self) -> Option<Page> {
        let mut finished: Option<Result<Outcome, String>> = None;
        let mut mode = InstallMode::Fresh;
        if let Some(progress) = &mut self.progress {
            mode = progress.mode;
            loop {
                match progress.rx.try_recv() {
                    Ok(Msg::Step { index, fraction }) => {
                        if !progress.steps.is_empty() {
                            progress.current = index.min(progress.steps.len() - 1);
                        }
                        progress.fraction_target =
                            progress.fraction_target.max(fraction.clamp(0.0, 1.0));
                    }
                    Ok(Msg::Progress(fraction)) => {
                        progress.fraction_target =
                            progress.fraction_target.max(fraction.clamp(0.0, 1.0));
                    }
                    Ok(Msg::Done(result)) => {
                        finished = Some(result);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        finished = Some(Err(
                            "Setup stopped unexpectedly before finishing. Close setup and try again."
                                .to_string(),
                        ));
                        break;
                    }
                }
            }
        }
        let result = finished?;
        self.progress = None;
        Some(match result {
            Ok(outcome) => Page::Done(outcome),
            Err(message) => Page::Failed {
                message,
                retry: if mode == InstallMode::Uninstall {
                    RetryKind::Uninstall
                } else {
                    RetryKind::Install
                },
            },
        })
    }

    fn begin_existing_flow(
        &mut self,
        mode: InstallMode,
        existing: &ExistingInstall,
        next_page: &mut Option<Page>,
    ) {
        self.form = FormState::for_existing(existing, mode);
        *next_page = Some(Page::Configure);
    }

    fn begin_uninstall_flow(&mut self, existing: &ExistingInstall, next_page: &mut Option<Page>) {
        self.form = FormState::for_uninstall(existing);
        *next_page = Some(Page::UninstallConfirm(existing.clone()));
    }
}

// ---------------------------------------------------------------------------------------
// GUI rendering
// ---------------------------------------------------------------------------------------

impl eframe::App for SetupApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().clamp(0.001, 0.1);
        self.last_tick = now;

        // Completed background jobs move the wizard forward.
        let mut next_page: Option<Page> = if matches!(self.page, Page::Progress) {
            self.poll_progress()
        } else {
            None
        };

        let busy = matches!(self.page, Page::Progress) && self.progress.is_some();
        if let Some(progress) = &mut self.progress
            && busy
        {
            let k = (dt * 10.0).min(1.0);
            progress.fraction_shown += (progress.fraction_target - progress.fraction_shown) * k;
            if (progress.fraction_target - progress.fraction_shown).abs() < 0.0015 {
                progress.fraction_shown = progress.fraction_target;
            }
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if busy {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.should_close = true;
        }

        let full = ui.max_rect();
        kit::paint_background(ui.painter(), full);

        let page = std::mem::replace(&mut self.page, Page::Placeholder);

        self.render_top(ui);

        egui::Panel::bottom("setup_footer")
            .exact_size(FOOTER_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 26,
                right: 26,
                top: 10,
                bottom: 16,
            }))
            .show(ui, |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, 0.0, kit::with_alpha(kit::BORDER, 0.9));
                ui.add_space(12.0);
                match &page {
                    Page::Existing(existing) => {
                        self.existing_footer(ui, existing, &ctx, &mut next_page)
                    }
                    Page::Configure => self.configure_footer(ui, &ctx, &mut next_page),
                    Page::UninstallConfirm(existing) => {
                        self.uninstall_confirm_footer(ui, existing, &ctx, &mut next_page)
                    }
                    Page::Progress => {
                        let label = match &self.progress {
                            Some(progress) => progress
                                .steps
                                .get(progress.current)
                                .copied()
                                .unwrap_or("Working"),
                            None => "Working",
                        };
                        ui.label(
                            RichText::new(format!("{label}..."))
                                .font(kit::body(12.0))
                                .color(kit::MUTED),
                        );
                    }
                    Page::Done(outcome) => self.done_footer(ui, outcome, &ctx),
                    Page::Failed { retry, .. } => {
                        self.failed_footer(ui, *retry, &ctx, &mut next_page)
                    }
                    Page::Placeholder => {}
                }
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 26,
                right: 26,
                top: 2,
                bottom: 4,
            }))
            .show(ui, |ui| match &page {
                Page::Existing(existing) => self.existing_content(ui, existing),
                Page::Configure => self.configure_content(ui),
                Page::UninstallConfirm(existing) => self.uninstall_confirm_content(ui, existing),
                Page::Progress => self.progress_content(ui),
                Page::Done(outcome) => self.done_content(ui, outcome),
                Page::Failed { message, retry } => self.failed_content(ui, message, *retry),
                Page::Placeholder => {}
            });

        self.page = next_page.unwrap_or(page);
        if self.should_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

// Shared chrome -------------------------------------------------------------------------

fn page_heading(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(
        RichText::new(title)
            .font(kit::semibold(24.0))
            .color(kit::TEXT),
    );
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            RichText::new(subtitle)
                .font(kit::body(13.0))
                .color(kit::MUTED),
        )
        .wrap(),
    );
}

fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), kit::semibold(11.5), color);
    let size = Vec2::new(galley.size().x + 20.0, 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(12),
        kit::with_alpha(kit::SURFACE_ELEVATED, 0.92),
        Stroke::new(1.0, kit::with_alpha(kit::BORDER, 0.9)),
        StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
    let _ = painter;
}

fn divider(ui: &mut Ui) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, kit::with_alpha(kit::BORDER, 0.45));
    ui.add_space(4.0);
}

fn short_path(path: &Path) -> String {
    let text = install_core::clean_path_string(path);
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 58 {
        return text;
    }
    let front: String = chars[..28].iter().collect();
    let back: String = chars[chars.len() - 25..].iter().collect();
    format!("{front}...{back}")
}

fn dialog_start_dir(raw: &str) -> PathBuf {
    let expanded = install_core::expand_env_vars(raw.trim().trim_matches('"'));
    let mut probe = PathBuf::from(expanded);
    loop {
        if probe.is_dir() {
            return probe;
        }
        match probe.parent() {
            Some(parent) if parent != probe => probe = parent.to_path_buf(),
            _ => return install_core::default_install_dir(),
        }
    }
}

fn free_space_for_text(raw: &str) -> Option<u64> {
    let expanded = install_core::expand_env_vars(raw.trim().trim_matches('"'));
    if expanded.trim().is_empty() {
        return None;
    }
    install_core::free_space_bytes(Path::new(expanded.trim()))
}

fn mode_title(mode: InstallMode) -> String {
    match mode {
        InstallMode::Fresh => "Install OLauncher".to_string(),
        InstallMode::Update => format!("Update OLauncher to {SETUP_VERSION}"),
        InstallMode::Repair => format!("Repair OLauncher {SETUP_VERSION}"),
        InstallMode::Uninstall => "Uninstall OLauncher".to_string(),
    }
}

fn mode_subtitle(mode: InstallMode) -> &'static str {
    match mode {
        InstallMode::Fresh => "Choose where OLauncher goes and what setup should create for you.",
        InstallMode::Update => {
            "Your library, settings, themes, and artwork are kept. Only the program files, shortcuts, and Windows registration are refreshed."
        }
        InstallMode::Repair => {
            "Setup reinstalls the program files over the current copy and refreshes shortcuts, startup, and Windows registration. Your data stays untouched."
        }
        InstallMode::Uninstall => {
            "Remove OLauncher from this PC. This only affects your Windows user account."
        }
    }
}

impl SetupApp {
    fn render_top(&self, ui: &mut Ui) {
        egui::Panel::top("setup_top")
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 26,
                right: 26,
                top: 14,
                bottom: 6,
            }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(11.0, 0.0);
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    kit::paint_icon(ui.painter(), &self.icon, rect);
                    ui.vertical(|ui| {
                        ui.add_space(1.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 0.0);
                            ui.label(
                                RichText::new("OLauncher")
                                    .font(kit::semibold(16.0))
                                    .color(kit::TEXT),
                            );
                            ui.label(
                                RichText::new("Setup")
                                    .font(kit::body(15.0))
                                    .color(kit::MUTED),
                            );
                        });
                        ui.add_space(1.0);
                        ui.label(
                            RichText::new("Unified game launcher")
                                .font(kit::body(11.0))
                                .color(kit::FAINT),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        badge(ui, &format!("Setup v{SETUP_VERSION}"), kit::ACCENT);
                    });
                });
            });
    }

    // Existing install ------------------------------------------------------------------

    fn existing_content(&self, ui: &mut Ui, existing: &ExistingInstall) {
        let rel = relation(existing.version.as_deref());
        let installed_text = existing
            .version
            .clone()
            .unwrap_or_else(|| "Unknown".to_string());

        let subtitle = match rel {
            Relation::SetupNewer => format!(
                "Version {installed_text} is installed. Setup can update it to {SETUP_VERSION} without touching your library, settings, or artwork."
            ),
            Relation::Same => format!(
                "Version {installed_text} is already installed. You can repair the installation or remove it from this PC."
            ),
            Relation::InstalledNewer => format!(
                "Version {installed_text} is installed, which is newer than this setup ({SETUP_VERSION}). Setup won't downgrade it."
            ),
            Relation::Unknown => format!(
                "OLauncher already exists on this PC, but its version could not be read. You can reinstall version {SETUP_VERSION} over it or remove it."
            ),
        };
        page_heading(ui, "OLauncher is already installed", &subtitle);
        ui.add_space(14.0);

        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            kit::section_label(ui, "INSTALLED COPY");
            ui.add_space(2.0);
            let version_display = match (existing.version.as_deref(), rel) {
                (Some(v), Relation::SetupNewer) => {
                    format!("{v}  (update to {SETUP_VERSION} available)")
                }
                (Some(v), Relation::Same) => format!("{v}  (up to date)"),
                (Some(v), Relation::InstalledNewer) => format!("{v}  (newer than this setup)"),
                (Some(v), Relation::Unknown) => v.to_string(),
                (None, _) => "Unknown".to_string(),
            };
            kit::kv_row(
                ui,
                "Version",
                &version_display,
                if rel == Relation::SetupNewer {
                    kit::ACCENT
                } else {
                    kit::TEXT
                },
            );
            kit::kv_row(ui, "Location", &short_path(&existing.dir), kit::TEXT);
            let source = match existing.kind {
                InstalledKind::Current => "OLauncher Setup",
                InstalledKind::LegacyInno => "Classic OLauncher installer",
                InstalledKind::Unmanaged => "Files without an uninstall entry",
            };
            kit::kv_row(ui, "Installed by", source, kit::TEXT);
            let shortcuts = match (existing.desktop_shortcut, existing.start_menu_shortcut) {
                (true, true) => "Desktop and Start Menu",
                (true, false) => "Desktop only",
                (false, true) => "Start Menu only",
                (false, false) => "None found",
            };
            kit::kv_row(ui, "Shortcuts", shortcuts, kit::TEXT);
            kit::kv_row(
                ui,
                "Start with Windows",
                if existing.startup_enabled {
                    "On"
                } else {
                    "Off"
                },
                if existing.startup_enabled {
                    kit::SUCCESS
                } else {
                    kit::MUTED
                },
            );
        });

        ui.add_space(10.0);
        let (note_title, note_body, tone) = match rel {
            Relation::SetupNewer => {
                let mut body = String::from(
                    "Update replaces only the program files and keeps your shortcuts, startup preference, and %APPDATA%\\OLauncher data. Repair reinstalls the same version over the current files and restores missing shortcuts.",
                );
                if existing.kind == InstalledKind::LegacyInno {
                    body.push_str(" The old classic uninstaller will be replaced by the new one.");
                }
                ("Update keeps everything", body, kit::ACCENT)
            }
            Relation::Same => {
                let mut body = String::from(
                    "Repair reinstalls the program files, refreshes shortcuts and startup settings, and keeps your data untouched. Uninstall removes OLauncher from this PC and asks before deleting your settings and library.",
                );
                if existing.kind == InstalledKind::LegacyInno {
                    body.push_str(" This copy was installed with the classic installer, so setup will also replace its old uninstall entry.");
                }
                ("Repair or remove this copy", body, kit::SUCCESS)
            }
            Relation::InstalledNewer => (
                "Downgrades aren't supported",
                format!(
                    "To go back to an older version, uninstall OLauncher first and then run this setup again. Uninstalling keeps your settings and library unless you choose to delete them. You can also simply close setup and keep version {installed_text}."
                ),
                kit::WARM,
            ),
            Relation::Unknown => (
                "Version couldn't be detected",
                format!(
                    "Repair reinstalls version {SETUP_VERSION} over the existing files and keeps your data. If the installed copy is actually newer than {SETUP_VERSION}, uninstall it first and then run this setup."
                ),
                kit::WARM,
            ),
        };
        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 5.0);
            ui.label(
                RichText::new(note_title)
                    .font(kit::semibold(14.0))
                    .color(tone),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(note_body)
                        .font(kit::body(12.5))
                        .color(kit::TEXT),
                )
                .wrap(),
            );
        });

        if !payload_ok() {
            ui.add_space(10.0);
            kit::card(ui, |ui| {
                ui.label(
                    RichText::new("This setup build has no program payload")
                        .font(kit::semibold(13.0))
                        .color(kit::DANGER),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new("Build olauncher first, then rebuild olauncher-setup with OLAUNCHER_PAYLOAD set. Uninstall still works.")
                            .font(kit::body(12.0))
                            .color(kit::MUTED),
                    )
                    .wrap(),
                );
            });
        }
    }

    fn existing_footer(
        &mut self,
        ui: &mut Ui,
        existing: &ExistingInstall,
        ctx: &egui::Context,
        next_page: &mut Option<Page>,
    ) {
        let rel = relation(existing.version.as_deref());
        let can_install = payload_ok();

        ui.horizontal(|ui| {
            match rel {
                Relation::SetupNewer | Relation::Same | Relation::Unknown => {
                    if kit::button(ui, "Close", kit::ButtonKind::Ghost, true).clicked() {
                        self.should_close = true;
                    }
                }
                Relation::InstalledNewer => {
                    if kit::button(ui, "Uninstall", kit::ButtonKind::Danger, true).clicked() {
                        self.begin_uninstall_flow(existing, next_page);
                    }
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match rel {
                Relation::SetupNewer => {
                    let label = format!("Update to {SETUP_VERSION}");
                    if kit::button(ui, &label, kit::ButtonKind::Primary, can_install).clicked() {
                        self.begin_existing_flow(InstallMode::Update, existing, next_page);
                    }
                    if kit::button(ui, "Repair", kit::ButtonKind::Secondary, can_install).clicked()
                    {
                        self.begin_existing_flow(InstallMode::Repair, existing, next_page);
                    }
                    if kit::button(ui, "Uninstall", kit::ButtonKind::Danger, true).clicked() {
                        self.begin_uninstall_flow(existing, next_page);
                    }
                }
                Relation::Same | Relation::Unknown => {
                    if kit::button(ui, "Repair", kit::ButtonKind::Primary, can_install).clicked() {
                        self.begin_existing_flow(InstallMode::Repair, existing, next_page);
                    }
                    if kit::button(ui, "Uninstall", kit::ButtonKind::Danger, true).clicked() {
                        self.begin_uninstall_flow(existing, next_page);
                    }
                }
                Relation::InstalledNewer => {
                    if kit::button(ui, "Close", kit::ButtonKind::Primary, true).clicked() {
                        self.should_close = true;
                    }
                }
            });
        });
        let _ = ctx;
    }

    // Configure -------------------------------------------------------------------------

    fn configure_content(&mut self, ui: &mut Ui) {
        let mode = self.form.mode;
        page_heading(ui, &mode_title(mode), mode_subtitle(mode));
        ui.add_space(12.0);

        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            kit::section_label(ui, "INSTALL LOCATION");
            ui.add_space(4.0);

            let mut live_error: Option<String> = None;
            if mode == InstallMode::Fresh {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
                    let browse_w = 96.0;
                    let edit_w = (ui.available_width() - browse_w - 8.0).max(160.0);
                    let border = if self.form.dir_error.is_some() {
                        kit::with_alpha(kit::DANGER, 0.75)
                    } else {
                        kit::BORDER
                    };
                    let edit = egui::TextEdit::singleline(&mut self.form.dir_text)
                        .font(kit::body(13.0))
                        .hint_text(
                            RichText::new("C:\\Users\\you\\AppData\\Local\\Programs\\OLauncher")
                                .color(kit::FAINT),
                        )
                        .frame(
                            egui::Frame::new()
                                .fill(kit::FIELD_BG)
                                .stroke(Stroke::new(1.0, border))
                                .corner_radius(CornerRadius::same(9))
                                .inner_margin(egui::Margin::symmetric(12, 8)),
                        );
                    let resp = ui.add_sized([edit_w, 38.0], edit);
                    if resp.changed() {
                        self.form.dir_error = None;
                    }
                    if kit::button_sized(
                        ui,
                        "Browse...",
                        kit::ButtonKind::Secondary,
                        true,
                        browse_w,
                    )
                    .clicked()
                    {
                        let start = dialog_start_dir(&self.form.dir_text);
                        if let Some(picked) = rfd::FileDialog::new()
                            .set_title("Choose install folder")
                            .set_directory(start)
                            .pick_folder()
                        {
                            self.form.dir_text = install_core::clean_path_string(&picked);
                            self.form.dir_error =
                                install_core::normalize_install_dir(&self.form.dir_text).err();
                        }
                    }
                });
                if let Some(err) = &self.form.dir_error {
                    ui.label(RichText::new(err).font(kit::body(11.5)).color(kit::DANGER));
                }
            } else {
                let path_text = self.form.dir_text.clone();
                ui.add(
                    egui::Label::new(
                        RichText::new(&path_text)
                            .font(kit::semibold(13.5))
                            .color(kit::TEXT),
                    )
                    .wrap(),
                );
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new("Updates and repairs keep the existing folder so shortcuts, the Windows uninstall entry, and auto-updates stay in sync.")
                            .font(kit::body(11.5))
                            .color(kit::MUTED),
                    )
                    .wrap(),
                );
            }

            ui.add_space(4.0);
            if payload_ok() {
                let mut info = format!(
                    "OLauncher {}  ·  {} download",
                    SETUP_VERSION,
                    install_core::format_size(PAYLOAD.len() as u64)
                );
                if self.cached_free_dir != self.form.dir_text {
                    self.cached_free_dir = self.form.dir_text.clone();
                    self.cached_free_bytes = free_space_for_text(&self.form.dir_text);
                }
                if let Some(free) = self.cached_free_bytes {
                    info.push_str(&format!(
                        "  ·  {} free on this drive",
                        install_core::format_size(free)
                    ));
                    if free < needed_space() {
                        live_error = Some(format!(
                            "Not enough free space. Setup needs about {}.",
                            install_core::format_size(needed_space())
                        ));
                    }
                }
                ui.label(RichText::new(info).font(kit::body(11.5)).color(kit::MUTED));
                if let Some(err) = live_error {
                    ui.label(RichText::new(err).font(kit::body(11.5)).color(kit::WARM));
                }
            }
        });

        ui.add_space(10.0);
        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 2.0);
            kit::section_label(ui, "OPTIONS");
            ui.add_space(4.0);
            kit::checkbox_row(
                ui,
                &mut self.form.desktop,
                "Create a desktop shortcut",
                "Adds OLauncher to your Desktop.",
                true,
            );
            kit::checkbox_row(
                ui,
                &mut self.form.start_menu,
                "Add OLauncher to the Start Menu",
                "Adds a shortcut under Start > Programs.",
                true,
            );
            kit::checkbox_row(
                ui,
                &mut self.form.startup,
                "Start OLauncher with Windows",
                "Opens OLauncher when you sign in. You can change this later in Settings.",
                true,
            );
            kit::checkbox_row(
                ui,
                &mut self.form.launch,
                "Launch OLauncher when setup finishes",
                "Opens the app after a successful install, update, or repair.",
                true,
            );
        });

        if !payload_ok() {
            ui.add_space(10.0);
            kit::card(ui, |ui| {
                ui.label(
                    RichText::new("Setup payload missing")
                        .font(kit::semibold(13.0))
                        .color(kit::DANGER),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new("This development build of olauncher-setup has no OLauncher program embedded. Build olauncher first (cargo build --release --bin olauncher), then rebuild olauncher-setup with OLAUNCHER_PAYLOAD pointing at it.")
                            .font(kit::body(12.0))
                            .color(kit::MUTED),
                    )
                    .wrap(),
                );
            });
        }
    }

    fn configure_footer(&mut self, ui: &mut Ui, ctx: &egui::Context, next_page: &mut Option<Page>) {
        let mode = self.form.mode;
        let can_install = payload_ok();
        let primary_label = match mode {
            InstallMode::Fresh => "Install OLauncher".to_string(),
            InstallMode::Update => format!("Update to {SETUP_VERSION}"),
            InstallMode::Repair => "Repair OLauncher".to_string(),
            InstallMode::Uninstall => "Uninstall".to_string(),
        };
        let mut start_now = false;
        let mut go_back = false;
        let mut close = false;

        ui.horizontal(|ui| {
            if mode == InstallMode::Fresh {
                if kit::button(ui, "Cancel", kit::ButtonKind::Ghost, true).clicked() {
                    close = true;
                }
            } else if kit::button(ui, "Back", kit::ButtonKind::Ghost, true).clicked() {
                go_back = true;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if kit::button(ui, &primary_label, kit::ButtonKind::Primary, can_install).clicked()
                {
                    start_now = true;
                }
            });
        });

        if close {
            self.should_close = true;
        } else if go_back {
            self.form.dir_error = None;
            if let Some(existing) = self.form.existing.clone() {
                *next_page = Some(Page::Existing(existing));
            } else {
                self.should_close = true;
            }
        } else if start_now && can_install {
            match install_core::normalize_install_dir(&self.form.dir_text) {
                Ok(normalized) => {
                    self.form.dir_text = install_core::clean_path_string(&normalized);
                    self.form.dir_error = None;
                    self.start_install(ctx);
                    *next_page = Some(Page::Progress);
                }
                Err(err) => {
                    self.form.dir_error = Some(err);
                }
            }
        }
    }

    // Uninstall confirmation ------------------------------------------------------------

    fn uninstall_confirm_content(&mut self, ui: &mut Ui, existing: &ExistingInstall) {
        page_heading(
            ui,
            &mode_title(InstallMode::Uninstall),
            mode_subtitle(InstallMode::Uninstall),
        );
        ui.add_space(14.0);

        let version_text = existing
            .version
            .clone()
            .unwrap_or_else(|| "Unknown".to_string());

        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            kit::kv_row(ui, "Installed version", &version_text, kit::TEXT);
            kit::kv_row(
                ui,
                "Install location",
                &short_path(&existing.dir),
                kit::TEXT,
            );
            divider(ui);
            for line in [
                "Program files in the install folder",
                "Desktop and Start Menu shortcuts",
                "Startup entry and Windows registry keys",
                "Cached update downloads",
            ] {
                bullet_line(ui, line, kit::MUTED);
            }
            if existing.kind == InstalledKind::LegacyInno {
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new("The classic OLauncher uninstaller runs silently first, then setup removes anything it leaves behind.")
                            .font(kit::body(11.5))
                            .color(kit::MUTED),
                    )
                    .wrap(),
                );
            }
        });

        ui.add_space(10.0);
        kit::card(ui, |ui| {
            kit::checkbox_row(
                ui,
                &mut self.form.purge,
                "Also delete my settings, library, and artwork",
                "%APPDATA%\\OLauncher - library, profiles, themes, custom covers, and cached art",
                true,
            );
        });
    }

    fn uninstall_confirm_footer(
        &mut self,
        ui: &mut Ui,
        existing: &ExistingInstall,
        ctx: &egui::Context,
        next_page: &mut Option<Page>,
    ) {
        let mut confirm = false;
        let mut go_back = false;
        ui.horizontal(|ui| {
            if kit::button(ui, "Back", kit::ButtonKind::Ghost, true).clicked() {
                go_back = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if kit::button(ui, "Uninstall", kit::ButtonKind::Danger, true).clicked() {
                    confirm = true;
                }
            });
        });
        if go_back {
            *next_page = Some(Page::Existing(existing.clone()));
        } else if confirm {
            self.form.existing = Some(existing.clone());
            self.start_uninstall(ctx);
            *next_page = Some(Page::Progress);
        }
    }

    // Progress --------------------------------------------------------------------------

    fn progress_content(&self, ui: &mut Ui) {
        let Some(progress) = &self.progress else {
            return;
        };
        let step = progress
            .steps
            .get(progress.current)
            .copied()
            .unwrap_or("Working");
        page_heading(ui, &mode_title(progress.mode), mode_subtitle(progress.mode));
        ui.add_space(14.0);

        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{step}..."))
                        .font(kit::semibold(14.0))
                        .color(kit::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{:.0}%", progress.fraction_shown * 100.0))
                            .font(kit::semibold(13.0))
                            .color(kit::ACCENT),
                    );
                });
            });
            ui.add_space(6.0);
            kit::progress_bar(ui, progress.fraction_shown, 12.0);
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "This only takes a moment. Setup will not close while it is working.",
                )
                .font(kit::body(11.5))
                .color(kit::MUTED),
            );
        });

        ui.add_space(10.0);
        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 2.0);
            for (index, label) in progress.steps.iter().enumerate() {
                let state = if index < progress.current {
                    StepState::Done
                } else if index == progress.current {
                    StepState::Active
                } else {
                    StepState::Pending
                };
                progress_step_row(ui, label, state);
            }
        });
    }

    // Done ------------------------------------------------------------------------------

    fn done_content(&self, ui: &mut Ui, outcome: &Outcome) {
        let uninstall = outcome.mode == InstallMode::Uninstall;
        let (title, subtitle) = if uninstall {
            let subtitle = if outcome.purged {
                "OLauncher and your OLauncher data were removed from this PC.".to_string()
            } else {
                "OLauncher was removed from this PC. Your settings and library were kept in %APPDATA%\\OLauncher.".to_string()
            };
            ("OLauncher has been uninstalled", subtitle)
        } else {
            match outcome.mode {
                InstallMode::Fresh => (
                    "OLauncher is installed",
                    format!(
                        "Version {} is ready to use on this Windows account.",
                        outcome.version
                    ),
                ),
                InstallMode::Update => (
                    "Update complete",
                    format!(
                        "OLauncher is now on version {}. Your library and settings were kept.",
                        outcome.version
                    ),
                ),
                _ => (
                    "Repair complete",
                    format!(
                        "OLauncher {} is ready to use. Shortcuts, startup, and Windows registration were refreshed.",
                        outcome.version
                    ),
                ),
            }
        };

        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 104.0), Sense::hover());
        let painter = ui.painter();
        let badge_color = if uninstall { kit::SUCCESS } else { kit::ACCENT };
        kit::paint_check_badge(
            painter,
            Pos2::new(rect.center().x, rect.top() + 30.0),
            23.0,
            badge_color,
        );
        painter.text(
            Pos2::new(rect.center().x, rect.top() + 78.0),
            Align2::CENTER_CENTER,
            title,
            kit::semibold(22.0),
            kit::TEXT,
        );
        ui.vertical_centered(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(subtitle)
                        .font(kit::body(13.0))
                        .color(kit::MUTED),
                )
                .wrap(),
            );
        });
        ui.add_space(14.0);

        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            if uninstall {
                let shortcuts = if outcome.removed_shortcuts == 0 {
                    "None found".to_string()
                } else {
                    format!("{} removed", outcome.removed_shortcuts)
                };
                kit::kv_row(ui, "Shortcuts", &shortcuts, kit::TEXT);
                kit::kv_row(
                    ui,
                    "Settings and library",
                    if outcome.purged {
                        "Removed"
                    } else {
                        "Kept in %APPDATA%\\OLauncher"
                    },
                    kit::TEXT,
                );
                kit::kv_row(ui, "Registry and startup entries", "Removed", kit::TEXT);
                kit::kv_row(ui, "Program files", "Removed", kit::TEXT);
                if outcome.dir_remaining {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "Other files in '{}' were left untouched.",
                                short_path(&outcome.dir)
                            ))
                            .font(kit::body(11.5))
                            .color(kit::MUTED),
                        )
                        .wrap(),
                    );
                }
            } else {
                kit::kv_row(ui, "Version", &outcome.version, kit::ACCENT);
                kit::kv_row(ui, "Location", &short_path(&outcome.dir), kit::TEXT);
                let shortcuts = match (outcome.desktop_shortcut, outcome.start_menu_shortcut) {
                    (true, true) => "Desktop and Start Menu",
                    (true, false) => "Desktop only",
                    (false, true) => "Start Menu only",
                    (false, false) => "None",
                };
                kit::kv_row(ui, "Shortcuts", shortcuts, kit::TEXT);
                kit::kv_row(
                    ui,
                    "Start with Windows",
                    if outcome.startup_enabled { "On" } else { "Off" },
                    if outcome.startup_enabled {
                        kit::SUCCESS
                    } else {
                        kit::MUTED
                    },
                );
            }
        });

        if !outcome.warnings.is_empty() {
            ui.add_space(10.0);
            kit::card(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                ui.label(
                    RichText::new("A few optional steps didn't finish")
                        .font(kit::semibold(13.0))
                        .color(kit::WARM),
                );
                for warning in &outcome.warnings {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("- {warning}"))
                                .font(kit::body(12.0))
                                .color(kit::MUTED),
                        )
                        .wrap(),
                    );
                }
            });
        }
    }

    fn done_footer(&self, ui: &mut Ui, outcome: &Outcome, ctx: &egui::Context) {
        let uninstall = outcome.mode == InstallMode::Uninstall;
        let mut finish = false;
        let mut open_folder = false;
        ui.horizontal(|ui| {
            if !uninstall && kit::button(ui, "Open folder", kit::ButtonKind::Ghost, true).clicked()
            {
                open_folder = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if uninstall {
                    "Close"
                } else if outcome.launch {
                    "Finish & Launch"
                } else {
                    "Finish"
                };
                if kit::button(ui, label, kit::ButtonKind::Primary, true).clicked() {
                    finish = true;
                }
            });
        });
        if open_folder {
            let _ = open::that(&outcome.dir);
        }
        if finish {
            if !uninstall && outcome.launch {
                spawn_launch(&outcome.exe);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    // Failed ----------------------------------------------------------------------------

    fn failed_content(&self, ui: &mut Ui, message: &str, retry: RetryKind) {
        let title = if retry == RetryKind::Uninstall {
            "Couldn't uninstall OLauncher"
        } else {
            "Setup couldn't finish"
        };
        page_heading(
            ui,
            title,
            "Setup stopped before completing this step. You can try again or go back and change your choices.",
        );
        ui.add_space(14.0);
        kit::card(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            ui.label(
                RichText::new("What happened")
                    .font(kit::semibold(13.0))
                    .color(kit::DANGER),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(message)
                        .font(kit::body(13.0))
                        .color(kit::TEXT),
                )
                .wrap(),
            );
            divider(ui);
            ui.add(
                egui::Label::new(
                    RichText::new("If OLauncher is open, close it and try again. Antivirus tools and Windows Controlled Folder Access can also block changes inside protected folders.")
                        .font(kit::body(11.5))
                        .color(kit::MUTED),
                )
                .wrap(),
            );
        });
    }

    fn failed_footer(
        &mut self,
        ui: &mut Ui,
        retry: RetryKind,
        ctx: &egui::Context,
        next_page: &mut Option<Page>,
    ) {
        let mut try_again = false;
        let mut go_back = false;
        let mut close = false;
        ui.horizontal(|ui| {
            if kit::button(ui, "Close", kit::ButtonKind::Ghost, true).clicked() {
                close = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_retry = match retry {
                    RetryKind::Install => payload_ok(),
                    RetryKind::Uninstall => self.form.existing.is_some(),
                };
                if kit::button(ui, "Try again", kit::ButtonKind::Primary, can_retry).clicked() {
                    try_again = true;
                }
                let back_label = match retry {
                    RetryKind::Install => "Back",
                    RetryKind::Uninstall => "Back",
                };
                if kit::button(ui, back_label, kit::ButtonKind::Secondary, true).clicked() {
                    go_back = true;
                }
            });
        });
        if close {
            self.should_close = true;
        } else if go_back {
            *next_page = Some(match retry {
                RetryKind::Install => Page::Configure,
                RetryKind::Uninstall => self
                    .form
                    .existing
                    .clone()
                    .map(Page::UninstallConfirm)
                    .unwrap_or(Page::Configure),
            });
        } else if try_again {
            match retry {
                RetryKind::Install if payload_ok() => {
                    self.start_install(ctx);
                    *next_page = Some(Page::Progress);
                }
                RetryKind::Uninstall if self.form.existing.is_some() => {
                    self.start_uninstall(ctx);
                    *next_page = Some(Page::Progress);
                }
                _ => {}
            }
        }
    }
}

fn bullet_line(ui: &mut Ui, text: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
    let painter = ui.painter();
    painter.circle_filled(
        Pos2::new(rect.left() + 6.0, rect.center().y),
        2.2,
        kit::with_alpha(color, 0.8),
    );
    painter.text(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        kit::body(12.5),
        color,
    );
}

#[derive(Clone, Copy)]
enum StepState {
    Done,
    Active,
    Pending,
}

fn progress_step_row(ui: &mut Ui, label: &str, state: StepState) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
    let painter = ui.painter();
    let center = Pos2::new(rect.left() + 11.0, rect.center().y);
    match state {
        StepState::Done => {
            kit::paint_check_badge(painter, center, 8.5, kit::SUCCESS);
        }
        StepState::Active => {
            painter.circle_filled(center, 8.5, kit::with_alpha(kit::ACCENT, 0.16));
            painter.circle_stroke(center, 8.5, Stroke::new(1.5, kit::ACCENT));
            painter.circle_filled(center, 3.3, kit::ACCENT);
        }
        StepState::Pending => {
            painter.circle_stroke(
                center,
                8.0,
                Stroke::new(1.2, kit::with_alpha(kit::BORDER, 0.95)),
            );
        }
    }
    let (font, color) = match state {
        StepState::Done => (kit::body(13.0), kit::MUTED),
        StepState::Active => (kit::semibold(13.0), kit::TEXT),
        StepState::Pending => (kit::body(13.0), kit::FAINT),
    };
    painter.text(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
}

// ---------------------------------------------------------------------------------------
// Window setup
// ---------------------------------------------------------------------------------------

fn run_gui() -> eframe::Result<()> {
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) = wgpu_options.wgpu_setup {
        create_new.instance_descriptor.backends =
            eframe::wgpu::Backends::DX12 | eframe::wgpu::Backends::VULKAN;
    }
    let viewport = egui::ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_inner_size([840.0, 680.0])
        .with_min_inner_size([840.0, 680.0])
        .with_max_inner_size([840.0, 680.0])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_icon(kit::app_icon());
    let options = eframe::NativeOptions {
        viewport,
        wgpu_options,
        ..Default::default()
    };
    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(SetupApp::new(cc)))),
    )
}

// ---------------------------------------------------------------------------------------
// Tests (pure helpers only; end-to-end install tests run against a disposable folder)
// ---------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_silent_flags() {
        let args: Vec<String> = [
            "--silent",
            "--dir",
            r"D:\Games\OLauncher",
            "--no-desktop",
            "--no-start-menu",
            "--startup",
            "--launch",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let cli = parse_cli(&args).unwrap();
        assert!(cli.silent);
        assert_eq!(cli.dir.as_deref(), Some(r"D:\Games\OLauncher"));
        assert!(cli.no_desktop);
        assert!(cli.no_start_menu);
        assert!(cli.startup);
        assert!(cli.launch);
        assert!(!cli.uninstall);
    }

    #[test]
    fn cli_accepts_inno_style_flags_and_equals_form() {
        let args: Vec<String> = ["/S", "/DIR=C:\\Games\\OL", "--uninstall", "--purge"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let cli = parse_cli(&args).unwrap();
        assert!(cli.silent);
        assert_eq!(cli.dir.as_deref(), Some(r"C:\Games\OL"));
        assert!(cli.uninstall);
        assert!(cli.purge);

        let err = parse_cli(&["--silent".to_string(), "--dir".to_string()]).unwrap_err();
        assert!(err.contains("--dir"));
        let err = parse_cli(&["--bogus".to_string()]).unwrap_err();
        assert!(err.contains("Unknown option"));
    }

    #[test]
    fn relation_maps_versions_to_actions() {
        assert_eq!(relation(Some("0.1.0")), Relation::SetupNewer);
        assert_eq!(relation(Some(SETUP_VERSION)), Relation::Same);
        assert_eq!(relation(Some("v99.0.0")), Relation::InstalledNewer);
        assert_eq!(relation(None), Relation::Unknown);
        assert_eq!(relation(Some("")), Relation::Unknown);
    }

    #[test]
    fn short_path_keeps_long_paths_bounded() {
        let short = Path::new(r"C:\Games\OLauncher");
        assert_eq!(short_path(short), r"C:\Games\OLauncher");
        let long = Path::new(
            r"C:\Users\someone\AppData\Local\Programs\SomeVeryLongVendorFolder\OLauncher",
        );
        let text = short_path(long);
        assert!(text.contains("..."));
        assert!(text.chars().count() <= 56);
    }

    #[test]
    fn fresh_form_defaults_to_local_programs_folder() {
        let form = FormState::fresh();
        let default_dir = install_core::default_install_dir();
        assert_eq!(form.dir_text, install_core::clean_path_string(&default_dir));
        assert!(form.desktop);
        assert!(form.start_menu);
        assert!(!form.startup);
        assert!(form.launch);
        assert_eq!(form.mode, InstallMode::Fresh);
    }
}
