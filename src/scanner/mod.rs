pub mod battlenet;
pub mod dedup;
pub mod drives;
pub mod ea;
pub mod emulators;
pub mod epic;
pub mod gog;
pub mod other_launchers;
pub mod riot;
pub mod standalone;
pub mod steam;
pub mod ubisoft;
pub mod xbox;

use crate::models::{DriveInfo, GameEntry, ScanProgress, ScannerConfig};
use crossbeam_channel::Sender;
use std::path::PathBuf;

pub struct ScanOutput {
    pub games: Vec<GameEntry>,
    pub drives: Vec<DriveInfo>,
    pub duration_ms: u128,
}

pub fn run_full_scan(
    cfg: &ScannerConfig,
    previous: &[GameEntry],
    progress_tx: Option<&Sender<ScanProgress>>,
) -> ScanOutput {
    let started = std::time::Instant::now();
    let emit = |stage: &str, detail: &str, progress: f32, found_so_far: usize| {
        if let Some(tx) = progress_tx {
            let _ = tx.send(ScanProgress {
                stage: stage.to_string(),
                detail: detail.to_string(),
                progress,
                found_so_far,
            });
        }
    };

    emit(
        "Enumerating drives",
        "Checking fixed and removable volumes",
        0.04,
        0,
    );
    let all_drives = drives::enumerate_drives();
    let active_drives: Vec<DriveInfo> = all_drives
        .iter()
        .filter(|d| !drives::is_excluded_drive(&d.letter, &cfg.excluded_drives))
        .cloned()
        .collect();
    let active_letters: std::collections::HashSet<String> = active_drives
        .iter()
        .map(|d| d.letter.to_ascii_uppercase())
        .collect();
    // Preserve previous games on drives that are either excluded or currently unplugged
    let offline_or_excluded: std::collections::HashSet<String> = previous
        .iter()
        .map(|g| g.drive.to_ascii_uppercase())
        .filter(|d| !d.is_empty() && !active_letters.contains(d))
        .collect();

    let mut discovered = Vec::new();
    let mut owned_dirs: Vec<PathBuf> = Vec::new();

    if cfg.scan_steam {
        emit(
            "Scanning Steam",
            "Reading libraryfolders.vdf and app manifests",
            0.14,
            discovered.len(),
        );
        let (g, d) = steam::scan_steam(&active_drives, &cfg.excluded_drives);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_epic {
        emit(
            "Scanning Epic Games",
            "Checking Epic, .egstore & Heroic manifests",
            0.24,
            discovered.len(),
        );
        let (g, d) = epic::scan_epic(&active_drives, &cfg.excluded_drives);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_gog {
        emit(
            "Scanning GOG Galaxy",
            "Checking registry and goggame manifests",
            0.33,
            discovered.len(),
        );
        let (g, d) = gog::scan_gog(&active_drives);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_ubisoft {
        emit(
            "Scanning Ubisoft Connect",
            "Checking installs registry and game folders",
            0.42,
            discovered.len(),
        );
        let (g, d) = ubisoft::scan_ubisoft(&active_drives);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_ea {
        emit(
            "Scanning EA App",
            "Checking EA / Origin installer manifests",
            0.50,
            discovered.len(),
        );
        let (g, d) = ea::scan_ea(&active_drives, &cfg.excluded_drives);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_battlenet {
        emit(
            "Scanning Battle.net",
            "Checking Blizzard titles across drives",
            0.57,
            discovered.len(),
        );
        let (g, d) = battlenet::scan_battlenet(&active_drives);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_riot {
        emit(
            "Scanning Riot Games",
            "Reading Riot product settings",
            0.63,
            discovered.len(),
        );
        let (g, d) = riot::scan_riot(&active_drives);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_xbox {
        emit(
            "Scanning Xbox / Store",
            "Checking .GamingRoot and MicrosoftGame.Config",
            0.70,
            discovered.len(),
        );
        let (g, d) = xbox::scan_xbox(&active_drives);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_other_launchers {
        emit(
            "Scanning Other Launchers",
            "Checking itch.io, Amazon, Minecraft, Rockstar, ViceLauncher & ports",
            0.77,
            discovered.len(),
        );
        let (g, d) = other_launchers::scan_other_launchers(&active_drives);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_emulators {
        emit(
            "Scanning Emulators & ROMs",
            "Checking RetroArch, Dolphin, PCSX2, RPCS3, Switch",
            0.85,
            discovered.len(),
        );
        let (g, d) = emulators::scan_emulators(&active_drives, &cfg.custom_scan_dirs);
        discovered.extend(g);
        owned_dirs.extend(d);
    }

    if cfg.scan_standalone {
        let drive_list = active_drives
            .iter()
            .map(|d| d.letter.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        emit(
            "Smart Standalone Scan",
            &format!("Analyzing engine fingerprints across {drive_list}"),
            0.92,
            discovered.len(),
        );
        let g = standalone::scan_standalone(&active_drives, &owned_dirs, cfg);
        discovered.extend(g);
    }

    // Enforce excluded_drives across ALL scanners (including registry/ProgramData/AppData sources)
    discovered.retain(|g| {
        g.drive.is_empty() || !drives::is_excluded_drive(&g.drive, &cfg.excluded_drives)
    });

    emit(
        "Merging library",
        "Deduplicating and preserving metadata",
        0.98,
        discovered.len(),
    );
    let merged = dedup::dedup_and_merge_with_offline(previous, discovered, &offline_or_excluded);
    emit(
        "Scan complete",
        &format!("{} games unified", merged.len()),
        1.0,
        merged.len(),
    );

    ScanOutput {
        games: merged,
        drives: all_drives,
        duration_ms: started.elapsed().as_millis(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{GameSource, LaunchAction};

    #[test]
    fn clean_rom_and_folder_titles() {
        assert_eq!(
            emulators::clean_rom_title("Super_Mario_Odyssey (USA) [v1.3]"),
            "Super Mario Odyssey"
        );
        assert_eq!(
            standalone::clean_folder_title("Hollow.Knight.v1.5.78.FitGirl.Repack"),
            "Hollow Knight"
        );
        assert_eq!(
            standalone::clean_folder_title("Cyberpunk_2077 (2023) [GOG]"),
            "Cyberpunk 2077"
        );
    }

    #[test]
    fn dedup_prefers_launcher_and_preserves_user_meta() {
        let prev = vec![GameEntry {
            id: "steam_123".to_string(),
            title: "My Custom Name".to_string(),
            sort_title: "my custom name".to_string(),
            source: GameSource::Steam,
            install_dir: Some(r"D:\SteamLibrary\steamapps\common\Foo".to_string()),
            favorite: true,
            pinned: true,
            playtime_secs: 7200,
            tags: vec!["coop".to_string()],
            user_modified: true,
            ..Default::default()
        }];
        let discovered = vec![
            GameEntry {
                id: "std_999".to_string(),
                title: "Foo".to_string(),
                sort_title: "foo".to_string(),
                source: GameSource::Standalone,
                install_dir: Some(r"D:\SteamLibrary\steamapps\common\Foo".to_string()),
                size_bytes: 5000,
                confidence: 80,
                launch: LaunchAction::Executable {
                    path: r"D:\SteamLibrary\steamapps\common\Foo\foo.exe".to_string(),
                    args: Vec::new(),
                    cwd: None,
                },
                ..Default::default()
            },
            GameEntry {
                id: "steam_123".to_string(),
                title: "Foo Official".to_string(),
                sort_title: "foo official".to_string(),
                source: GameSource::Steam,
                install_dir: Some(r"D:\SteamLibrary\steamapps\common\Foo".to_string()),
                confidence: 100,
                launch: LaunchAction::Uri {
                    uri: "steam://rungameid/123".to_string(),
                },
                ..Default::default()
            },
        ];
        let merged = dedup::dedup_and_merge(&prev, discovered);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].source, GameSource::Steam);
        assert_eq!(merged[0].title, "My Custom Name");
        assert!(merged[0].favorite);
        assert!(merged[0].pinned);
        assert_eq!(merged[0].playtime_secs, 7200);
        assert_eq!(merged[0].size_bytes, 5000);
        assert_eq!(merged[0].tags, vec!["coop".to_string()]);
    }

    #[test]
    fn split_args_handles_quotes() {
        assert_eq!(
            crate::launcher::split_args(r#"-fullscreen --mod="C:\My Mods\hd" -skipintro"#),
            vec!["-fullscreen", "--mod=C:\\My Mods\\hd", "-skipintro"]
        );
    }
}
