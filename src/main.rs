#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod achievements_sync;
mod artwork;
mod hotkey;
mod audio;
mod backfill;
mod captures;
mod cleanup;
mod config_lab;
mod fx;
mod game_info;
mod input;
mod install_core;
mod installer_ui;
mod journal;
mod launcher;
mod models;
mod net;
mod orchestrator;
mod overlay;
mod progression;
mod relocate;
mod save_vault;
mod scanner;
mod single_instance;
mod smart_collections;
mod storage;
#[cfg(test)]
mod tests;
mod theme;
mod tray;
mod ui;
mod uninstall;
mod updater;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    // Update swap helper: waits for the old process to exit, verifies and installs the
    // staged executable, then relaunches OLauncher in normal mode.
    if args.iter().any(|a| a == "--apply-update") {
        let _ = updater::run_apply_update_helper(&args);
        return Ok(());
    }

    // Uninstall mode, used by the Add/Remove Programs entry written by olauncher-setup.
    if args.iter().any(|a| a == "--uninstall") {
        let silent = args.iter().any(|a| a == "--silent");
        let purge = args.iter().any(|a| a == "--purge");
        if silent {
            let code = match uninstall::uninstall_silent(purge) {
                Ok(()) => 0,
                Err(_) => 1,
            };
            std::process::exit(code);
        }
        return uninstall::run_window(purge);
    }

    // Headless scanner diagnostic mode: prints detected drives & games as JSON
    if args.iter().any(|a| a == "--scan-json") {
        let cfg = models::ScannerConfig::default();
        let output = scanner::run_full_scan(&cfg, &[], None);
        let summary = serde_json::json!({
            "duration_ms": output.duration_ms,
            "drives": output.drives,
            "game_count": output.games.len(),
            "games": output.games,
        });
        if let Ok(text) = serde_json::to_string_pretty(&summary) {
            println!("{text}");
        }
        return Ok(());
    }

    let cli_immersive = args.iter().any(|a| a == "--immersive");
    // Autostart launches pass --background so the app comes up quietly in the tray.
    let cli_background = args.iter().any(|a| a == "--background");

    // Single instance: a second launch wakes the first (e.g. one hidden in the tray) and exits.
    let _instance = match single_instance::acquire(cli_immersive) {
        single_instance::Instance::Forwarded => return Ok(()),
        single_instance::Instance::Primary(guard) => guard,
    };

    let storage = storage::StoragePaths::resolve();
    let cfg = storage.load_config();
    let icon = build_app_icon();

    let cli_settings = args.iter().any(|a| a == "--settings");
    let cli_profile = args.iter().any(|a| a == "--profile");
    let cli_updated = args.iter().any(|a| a == "--updated");
    let cli_overlay = args.iter().any(|a| a == "--overlay");

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("OLauncher")
        .with_inner_size([cfg.window_width.max(960.0), cfg.window_height.max(640.0)])
        .with_min_inner_size([860.0, 560.0])
        .with_icon(icon);

    if cli_background {
        viewport = viewport.with_visible(false);
    } else if cfg.start_in_immersive || cli_immersive {
        viewport = viewport.with_fullscreen(true);
    }

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) = wgpu_options.wgpu_setup {
        create_new.instance_descriptor.backends = match cfg.gpu_backend {
            models::GpuBackend::Auto => {
                eframe::wgpu::Backends::DX12 | eframe::wgpu::Backends::VULKAN
            }
            models::GpuBackend::Dx12 => eframe::wgpu::Backends::DX12,
            models::GpuBackend::Vulkan => eframe::wgpu::Backends::VULKAN,
        };
    }

    let native_options = eframe::NativeOptions {
        viewport,
        wgpu_options,
        ..Default::default()
    };

    eframe::run_native(
        "OLauncher",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(ui::OLauncherApp::new(
                cc,
                cli_immersive,
                cli_settings,
                cli_profile,
                cli_updated,
                cli_overlay,
                cli_background,
            )))
        }),
    )
}

fn build_app_icon() -> egui::IconData {
    const PNG_BYTES: &[u8] = include_bytes!("../assets/olauncher_64.png");
    if let Ok(img) = image::load_from_memory(PNG_BYTES) {
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        return egui::IconData {
            rgba: rgba.into_raw(),
            width,
            height,
        };
    }
    egui::IconData {
        rgba: vec![0u8; 4],
        width: 1,
        height: 1,
    }
}
