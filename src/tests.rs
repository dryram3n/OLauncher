use crate::launcher::{launch_game, split_args};
use crate::models::{AppConfig, GameEntry, GameSource, LaunchAction, LibraryData, LibraryViewTab};
use crate::scanner::dedup::{canonical_title, dedup_and_merge};
use crate::scanner::drives::{drive_letter_of, is_excluded_drive};
use crate::scanner::ea::extract_xml_tag;
use crate::scanner::emulators::clean_rom_title;
use crate::scanner::standalone::{analyze_candidate_dir, clean_folder_title, is_under_any};
use crate::scanner::steam::{is_noise_exe, parse_vdf};
use crate::scanner::xbox::{attr_value, parse_gaming_root};
use crate::storage::{
    fnv1a_hex, format_bytes, now_epoch, read_json, sanitize_filename, write_json_atomic,
};
use crate::theme::{mix_rgb, parse_hex_color, rgb_to_hex};
use crate::ui::library_view::SidebarStats;
use std::fs;
use std::path::PathBuf;
use tempfile::tempdir;

// ---------------- VDF PARSER ----------------

#[test]
fn vdf_parses_modern_and_legacy_libraryfolders() {
    let modern = "\u{feff}// Steam library folders\n\
\"libraryfolders\"\n\
{\n\
\t\"0\"\n\
\t{\n\
\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\
\t\t\"label\"\t\t\"\"\n\
\t}\n\
\t\"1\"\n\
\t{\n\
\t\t\"path\"\t\t\"F:\\\\SteamLibrary\"\n\
\t\t\"label\"\t\t\"NVMe \\\"Fast\\\"\"\n\
\t}\n\
}";
    let parsed = parse_vdf(modern);
    let libs = parsed.get("LIBRARYFOLDERS").unwrap().as_obj().unwrap();
    assert_eq!(
        libs.get("0").unwrap().get("path").unwrap().as_str(),
        Some("C:\\Program Files (x86)\\Steam")
    );
    assert_eq!(
        libs.get("1").unwrap().get("label").unwrap().as_str(),
        Some("NVMe \"Fast\"")
    );

    let legacy = "\"LibraryFolders\" { \"1\" \"D:\\\\Games\\\\Steam\" }";
    let parsed_legacy = parse_vdf(legacy);
    assert_eq!(
        parsed_legacy
            .get("libraryfolders")
            .unwrap()
            .get("1")
            .unwrap()
            .as_str(),
        Some("D:\\Games\\Steam")
    );
}

#[test]
fn vdf_survives_empty_comments_and_unclosed_braces() {
    assert!(parse_vdf("").as_obj().unwrap().is_empty());
    assert!(
        parse_vdf("// only a comment\n// another")
            .as_obj()
            .unwrap()
            .is_empty()
    );
    let malformed = "\"AppState\" { \"appid\" \"420\" \"name\" \"Test Game";
    let v = parse_vdf(malformed);
    assert_eq!(
        v.get("appstate").unwrap().get("appid").unwrap().as_str(),
        Some("420")
    );
}

// ---------------- XBOX & EA PARSERS ----------------

#[test]
fn xbox_gaming_root_parses_rgbx_and_rejects_corrupt() {
    let td = tempdir().unwrap();
    let valid_path = td.path().join(".GamingRoot");
    let mut bytes = b"RGBX\x01\x00\x00\x00".to_vec();
    for u in "Xbox Games\0".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(&valid_path, bytes).unwrap();
    assert_eq!(
        parse_gaming_root(&valid_path).as_deref(),
        Some("Xbox Games")
    );

    let short_path = td.path().join(".GamingRootShort");
    fs::write(&short_path, b"RGBX").unwrap();
    assert_eq!(parse_gaming_root(&short_path), None);

    let empty_rel = td.path().join(".GamingRootEmpty");
    fs::write(&empty_rel, b"RGBX\x01\x00\x00\x00\x00\x00\x00\x00").unwrap();
    assert_eq!(parse_gaming_root(&empty_rel), None);
}

#[test]
fn xbox_and_ea_xml_extract_entities_and_missing_tags() {
    let xbox_xml = r#"<Game>
        <Identity Name="Studio.AwesomeGame" Version="1.0.0.0" />
        <ShellVisuals DefaultDisplayName="Tom &amp; Jerry&apos;s Quest" SplashScreenImage="Splash.png" />
        <Executable Name="Game.exe" Id="App" />
    </Game>"#;
    assert_eq!(
        attr_value(xbox_xml, "<Identity", "Name").as_deref(),
        Some("Studio.AwesomeGame")
    );
    assert_eq!(
        attr_value(xbox_xml, "<ShellVisuals", "DefaultDisplayName").as_deref(),
        Some("Tom & Jerry's Quest")
    );
    assert_eq!(attr_value(xbox_xml, "<Missing", "Name"), None);

    let ea_xml = r#"<DiPManifest><gameTitle locale="en_US">Mass Effect &quot;LE&quot;</gameTitle><contentID>12345</contentID></DiPManifest>"#;
    assert_eq!(
        extract_xml_tag(ea_xml, "gameTitle locale=\"en_US\"").as_deref(),
        Some("Mass Effect \"LE\"")
    );
    assert_eq!(
        extract_xml_tag(ea_xml, "contentID").as_deref(),
        Some("12345")
    );
    assert_eq!(extract_xml_tag(ea_xml, "unclosed"), None);
}

// ---------------- DRIVES & PATH BOUNDARIES ----------------

#[test]
fn drive_letter_and_exclusion_edge_cases() {
    assert_eq!(
        drive_letter_of(std::path::Path::new(r"f:\SteamLibrary\Foo")),
        "F:"
    );
    assert_eq!(
        drive_letter_of(std::path::Path::new(r"\\server\share\game")),
        "C:"
    );
    assert!(is_excluded_drive("D:", &["d:\\".to_string()]));
    assert!(is_excluded_drive("d:", &[" D: ".to_string()]));
    assert!(!is_excluded_drive("E:", &["D:".to_string()]));
}

#[test]
fn owned_dir_prefix_respects_directory_boundaries() {
    let owned = vec![PathBuf::from(r"E:\Games")];
    assert!(is_under_any(std::path::Path::new(r"E:\Games"), &owned));
    assert!(is_under_any(
        std::path::Path::new(r"e:\games\Bloons"),
        &owned
    ));
    // Must NOT mask sibling directory whose name merely shares a prefix!
    assert!(!is_under_any(
        std::path::Path::new(r"E:\Games2\Indie"),
        &owned
    ));
    assert!(!is_under_any(
        std::path::Path::new(r"E:\GamesBackup\Foo"),
        &owned
    ));
}

// ---------------- TITLE CLEANERS & NOISE ----------------

#[test]
fn title_cleaners_handle_nested_tags_and_preserve_real_names() {
    assert_eq!(
        clean_rom_title("Zelda - Ocarina (USA) (Rev 2) [!]"),
        "Zelda - Ocarina"
    );
    assert_eq!(clean_rom_title("___"), "___");
    assert_eq!(
        clean_rom_title("Final_Fantasy_VII_(Disc 1)_[SLUS-00468]"),
        "Final Fantasy VII"
    );
    assert_eq!(
        clean_folder_title("Elden.Ring.v1.12.FitGirl.Repack"),
        "Elden Ring"
    );
    assert_eq!(clean_folder_title("Hades.v0.9.x64"), "Hades");
    assert_eq!(
        clean_folder_title("Grand Theft Auto V"),
        "Grand Theft Auto V"
    );
    assert_eq!(clean_folder_title("Street Fighter V"), "Street Fighter V");
    assert_eq!(clean_folder_title("Civilization VI"), "Civilization VI");
    assert_eq!(clean_folder_title("v2"), "v2");
}

#[test]
fn noise_exe_filter_matrix() {
    for bad in [
        "unins000",
        "vcredist_x64",
        "vc_redist",
        "dxsetup",
        "unitycrashhandler64",
        "ue4prereqsetup_x64",
        "easyanticheat_eos_setup",
        "crashpad_handler",
        "updater",
        "quicksfv",
    ] {
        assert!(is_noise_exe(bad), "expected noise exe: {bad}");
    }
    for good in [
        "starfield",
        "eldenring",
        "hollow_knight",
        "marvel-win64-shipping",
        "game",
    ] {
        assert!(!is_noise_exe(good), "unexpected noise reject: {good}");
    }
}

// ---------------- STANDALONE SMART DETECTOR FIXTURES ----------------

#[test]
fn standalone_detects_unity_and_picks_real_exe_over_crash_handler() {
    let td = tempdir().unwrap();
    let gdir = td.path().join("CoolUnityGame");
    fs::create_dir_all(gdir.join("CoolUnityGame_Data")).unwrap();
    fs::write(gdir.join("CoolUnityGame_Data/globalgamemanagers"), b"unity").unwrap();
    fs::write(gdir.join("UnityPlayer.dll"), vec![0u8; 64]).unwrap();
    fs::write(gdir.join("UnityCrashHandler64.exe"), vec![0u8; 4096]).unwrap();
    fs::write(gdir.join("CoolUnityGame.exe"), vec![0u8; 2048]).unwrap();

    let res = analyze_candidate_dir(&gdir, false).expect("should detect Unity game");
    assert!(res.score >= 60);
    assert!(res.reason.contains("Unity"));
    assert_eq!(
        res.exe.file_name().and_then(|n| n.to_str()),
        Some("CoolUnityGame.exe")
    );
}

#[test]
fn standalone_detects_unreal_godot_rpgmaker_renpy_gamemaker() {
    let td = tempdir().unwrap();

    // Unreal Engine
    let ue = td.path().join("SpaceUE");
    let win64 = ue.join("SpaceUE/Binaries/Win64");
    fs::create_dir_all(&win64).unwrap();
    fs::write(win64.join("SpaceUE-Win64-Shipping.exe"), vec![0u8; 2048]).unwrap();
    let ue_res = analyze_candidate_dir(&ue, false).expect("Unreal");
    assert!(ue_res.reason.contains("Unreal"));
    assert!(
        ue_res
            .exe
            .to_string_lossy()
            .ends_with("-Win64-Shipping.exe")
    );

    // Godot
    let gd = td.path().join("MyGodot");
    fs::create_dir_all(&gd).unwrap();
    fs::write(gd.join("MyGodot.exe"), vec![0u8; 1024]).unwrap();
    fs::write(gd.join("MyGodot.pck"), b"GDPC\x02\x00\x00\x00").unwrap();
    assert!(
        analyze_candidate_dir(&gd, false)
            .unwrap()
            .reason
            .contains("Godot")
    );

    // RPG Maker
    let rm = td.path().join("QuestRPG");
    fs::create_dir_all(rm.join("www/js")).unwrap();
    fs::write(rm.join("www/js/rpg_core.js"), b"js").unwrap();
    fs::write(rm.join("Game.exe"), vec![0u8; 1024]).unwrap();
    assert!(
        analyze_candidate_dir(&rm, false)
            .unwrap()
            .reason
            .contains("RPG Maker")
    );

    // Ren'Py
    let rp = td.path().join("NovelRP");
    fs::create_dir_all(rp.join("renpy")).unwrap();
    fs::create_dir_all(rp.join("game")).unwrap();
    fs::write(rp.join("game/archive.rpa"), b"rpa").unwrap();
    fs::write(rp.join("NovelRP.exe"), vec![0u8; 1024]).unwrap();
    assert!(
        analyze_candidate_dir(&rp, false)
            .unwrap()
            .reason
            .contains("Ren'Py")
    );

    // GameMaker
    let gm = td.path().join("PixelGM");
    fs::create_dir_all(&gm).unwrap();
    fs::write(gm.join("data.win"), vec![0u8; 1024]).unwrap();
    fs::write(gm.join("PixelGM.exe"), vec![0u8; 1024]).unwrap();
    assert!(
        analyze_candidate_dir(&gm, false)
            .unwrap()
            .reason
            .contains("GameMaker")
    );
}

#[test]
fn standalone_rejects_incomplete_installs_and_dev_repos() {
    let td = tempdir().unwrap();

    // Uninstalled / repack leftover with only unins000.exe + _Redist + game data dir
    let incomplete = td.path().join("HalfInstalled");
    fs::create_dir_all(incomplete.join("game")).unwrap();
    fs::create_dir_all(incomplete.join("_Redist")).unwrap();
    fs::write(incomplete.join("unins000.exe"), vec![0u8; 1024]).unwrap();
    fs::write(incomplete.join("game/data.rpf"), vec![0u8; 1024]).unwrap();
    assert!(analyze_candidate_dir(&incomplete, true).is_none());

    // Rust repo with compiled binary at root
    let rust_repo = td.path().join("MyRustTool");
    fs::create_dir_all(&rust_repo).unwrap();
    fs::write(rust_repo.join("Cargo.toml"), b"[package]").unwrap();
    fs::write(rust_repo.join("tool.exe"), vec![0u8; 4096]).unwrap();
    fs::write(rust_repo.join("SDL2.dll"), vec![0u8; 1024]).unwrap();
    assert!(analyze_candidate_dir(&rust_repo, true).is_none());

    // Unreal source project (.uproject)
    let ue_src = td.path().join("MyUEProject");
    fs::create_dir_all(ue_src.join("Content/Paks")).unwrap();
    fs::write(ue_src.join("MyUEProject.uproject"), b"{}").unwrap();
    fs::write(ue_src.join("Dummy.exe"), vec![0u8; 4096]).unwrap();
    assert!(analyze_candidate_dir(&ue_src, true).is_none());

    // Browser / dev tool exe alone in known game root
    let tool_dir = td.path().join("SomeTool");
    fs::create_dir_all(&tool_dir).unwrap();
    fs::write(tool_dir.join("chrome.exe"), vec![0u8; 4_000_000]).unwrap();
    assert!(analyze_candidate_dir(&tool_dir, true).is_none());
}

// ---------------- DEDUP & METADATA ----------------

#[test]
fn dedup_preserves_custom_entries_and_case_insensitive_paths() {
    assert_eq!(
        canonical_title("The Witcher 3: Wild Hunt!"),
        "thewitcher3wildhunt"
    );
    let custom = GameEntry {
        id: "custom_abc".to_string(),
        title: "Old School Mod".to_string(),
        sort_title: "old school mod".to_string(),
        source: GameSource::Custom,
        exe_path: Some(r"D:\Mods\run.exe".to_string()),
        favorite: true,
        ..Default::default()
    };
    let prev = vec![custom];
    let disc = vec![
        GameEntry {
            id: "steam_1".to_string(),
            title: "Alpha".to_string(),
            sort_title: "alpha".to_string(),
            source: GameSource::Steam,
            install_dir: Some(r"D:\Steam\common\Alpha\".to_string()),
            ..Default::default()
        },
        GameEntry {
            id: "std_1".to_string(),
            title: "Alpha".to_string(),
            sort_title: "alpha".to_string(),
            source: GameSource::Standalone,
            install_dir: Some(r"d:\steam\common\alpha".to_string()),
            size_bytes: 99_999,
            cover_path: Some("cover.png".to_string()),
            ..Default::default()
        },
    ];
    let out = dedup_and_merge(&prev, disc);
    assert_eq!(out.len(), 2);
    let alpha = out.iter().find(|g| g.title == "Alpha").unwrap();
    assert_eq!(alpha.source, GameSource::Steam);
    assert_eq!(alpha.size_bytes, 99_999);
    assert_eq!(alpha.cover_path.as_deref(), Some("cover.png"));
    assert!(out.iter().any(|g| g.id == "custom_abc" && g.favorite));
}

#[test]
fn dedup_keeps_distinct_emulator_roms_sharing_emulator_exe() {
    let disc = vec![
        GameEntry {
            id: "emu_1".to_string(),
            title: "Mario".to_string(),
            sort_title: "mario".to_string(),
            source: GameSource::Emulator,
            exe_path: Some(r"E:\Emu\dolphin.exe".to_string()),
            install_dir: Some(r"E:\ROMs\GC\Mario".to_string()),
            ..Default::default()
        },
        GameEntry {
            id: "emu_2".to_string(),
            title: "Zelda".to_string(),
            sort_title: "zelda".to_string(),
            source: GameSource::Emulator,
            exe_path: Some(r"E:\Emu\dolphin.exe".to_string()),
            install_dir: Some(r"E:\ROMs\GC\Zelda".to_string()),
            ..Default::default()
        },
    ];
    let out = dedup_and_merge(&[], disc);
    assert_eq!(out.len(), 2);
}

// ---------------- STORAGE & THEME ----------------

#[test]
fn storage_atomic_roundtrip_partial_and_corrupt_recovery() {
    let td = tempdir().unwrap();
    let cfg_path = td.path().join("config.json");
    let mut cfg = AppConfig::default();
    cfg.theme.preset_name = "Test Theme".to_string();
    cfg.card_width = 212.0;
    write_json_atomic(&cfg_path, &cfg).unwrap();
    let loaded: AppConfig = read_json(&cfg_path).unwrap();
    assert_eq!(loaded.theme.preset_name, "Test Theme");
    assert_eq!(loaded.card_width, 212.0);
    // Ensure temp file was cleaned up
    assert!(!cfg_path.with_extension("json.tmp").exists());

    // Partial JSON uses serde defaults
    let partial_path = td.path().join("partial.json");
    fs::write(&partial_path, r#"{ "card_width": 160.0 }"#).unwrap();
    let p: AppConfig = read_json(&partial_path).unwrap();
    assert_eq!(p.card_width, 160.0);
    assert_eq!(p.theme.preset_name, "Obsidian Minimal");

    // Corrupt JSON returns None instead of panicking
    let bad_path = td.path().join("bad.json");
    fs::write(&bad_path, "{ not valid json !!!").unwrap();
    assert!(read_json::<LibraryData>(&bad_path).is_none());
}

#[test]
fn storage_helpers_and_filename_sanitization() {
    assert_eq!(
        sanitize_filename(r#"My:Cool/Theme*?"<>|"#),
        "My_Cool_Theme______"
    );
    assert_eq!(sanitize_filename("   "), "untitled");
    assert_eq!(fnv1a_hex("olauncher"), fnv1a_hex("olauncher"));
    assert_ne!(fnv1a_hex("a"), fnv1a_hex("b"));
    assert_eq!(fnv1a_hex("olauncher").len(), 16);
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(1024), "1 KB");
    assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.0 GB");
}

#[test]
fn theme_color_math_edge_cases() {
    assert_eq!(parse_hex_color("#6CE0FF"), Some([108, 224, 255]));
    assert_eq!(parse_hex_color("ff00aa"), Some([255, 0, 170]));
    assert_eq!(parse_hex_color("#FFF"), None);
    assert_eq!(parse_hex_color("GGGGGG"), None);
    assert_eq!(rgb_to_hex([10, 11, 14]), "#0A0B0E");
    assert_eq!(mix_rgb([0, 0, 0], [200, 100, 50], 0.5), [100, 50, 25]);
    assert_eq!(mix_rgb([0, 0, 0], [200, 100, 50], -2.0), [0, 0, 0]);
    assert_eq!(mix_rgb([0, 0, 0], [200, 100, 50], 9.0), [200, 100, 50]);
}

// ---------------- LAUNCHER & MODELS ----------------

#[test]
fn launcher_arg_splitting_and_missing_targets() {
    assert!(split_args("").is_empty());
    assert!(split_args("   \t  ").is_empty());
    assert_eq!(
        split_args(r#"-fullscreen --mod="C:\My Mods\hd" -skipintro"#),
        vec!["-fullscreen", "--mod=C:\\My Mods\\hd", "-skipintro"]
    );
    assert_eq!(split_args("\"unterminated"), vec!["unterminated"]);

    let missing_exe = GameEntry {
        title: "Ghost".to_string(),
        launch: LaunchAction::Executable {
            path: r"Z:\definitely_missing_game_12345.exe".to_string(),
            args: Vec::new(),
            cwd: None,
        },
        ..Default::default()
    };
    assert!(launch_game(&missing_exe).is_err());

    let empty_uri = GameEntry {
        title: "Empty".to_string(),
        launch: LaunchAction::Uri { uri: String::new() },
        ..Default::default()
    };
    assert!(launch_game(&empty_uri).is_err());
}

#[test]
fn game_entry_formatting_boundaries() {
    let now = now_epoch();
    let mut g = GameEntry::default();
    assert_eq!(g.format_playtime(), "Unplayed");
    assert_eq!(g.format_last_played(), "Never");
    assert_eq!(g.format_size(), "Unknown");

    g.last_played_epoch = now.saturating_sub(60);
    assert_eq!(g.format_playtime(), "Played today");
    g.last_played_epoch = now.saturating_sub(86400 + 10);
    assert_eq!(g.format_last_played(), "Yesterday");
    g.last_played_epoch = now.saturating_sub(5 * 86400);
    assert_eq!(g.format_last_played(), "5d ago");
    g.last_played_epoch = now.saturating_sub(65 * 86400);
    assert_eq!(g.format_last_played(), "2mo ago");
    g.last_played_epoch = now.saturating_sub(740 * 86400);
    assert_eq!(g.format_last_played(), "2y ago");

    g.playtime_secs = 25;
    assert_eq!(g.format_playtime(), "< 1m");
    g.playtime_secs = 45 * 60;
    assert_eq!(g.format_playtime(), "45m");
    g.playtime_secs = 2 * 3600;
    assert_eq!(g.format_playtime(), "2h");
    g.playtime_secs = 2 * 3600 + 15 * 60;
    assert_eq!(g.format_playtime(), "2h 15m");

    assert_eq!(GameEntry::normalized_sort_title("The Finals"), "finals");
    assert_eq!(
        GameEntry::normalized_sort_title("A Plague Tale"),
        "plague tale"
    );
    assert_eq!(GameEntry::normalized_sort_title("An Airport"), "airport");
}

// ---------------- SIDEBAR STATS ----------------

#[test]
fn sidebar_stats_excludes_hidden_from_counts() {
    let games = vec![
        GameEntry {
            id: "1".to_string(),
            source: GameSource::Steam,
            drive: "F:".to_string(),
            favorite: true,
            pinned: true,
            last_played_epoch: 100,
            collections: vec!["col_a".to_string()],
            ..Default::default()
        },
        GameEntry {
            id: "2".to_string(),
            source: GameSource::Epic,
            drive: "E:".to_string(),
            hidden: true,
            favorite: true,
            collections: vec!["col_a".to_string()],
            ..Default::default()
        },
    ];
    let st = SidebarStats::compute(&games);
    assert_eq!(st.visible_count, 1);
    assert_eq!(st.hidden_count, 1);
    assert_eq!(st.fav_count, 1);
    assert_eq!(st.pin_count, 1);
    assert_eq!(st.recent_count, 1);
    assert_eq!(st.source_counts.get(&GameSource::Steam), Some(&1));
    assert_eq!(st.source_counts.get(&GameSource::Epic), None);
    assert_eq!(st.collection_counts.get("col_a"), Some(&1));
    assert_eq!(st.drive_counts.get("F:"), Some(&1));
    assert_eq!(st.active_sources, vec![GameSource::Steam]);
    let _ = LibraryViewTab::All;
}

// ---------------- BLIND REVIEW REGRESSION TESTS ----------------

#[test]
fn dedup_keeps_riot_games_and_prism_instances_distinct() {
    let disc = vec![
        GameEntry {
            id: "riot_val".to_string(),
            title: "VALORANT".to_string(),
            sort_title: "valorant".to_string(),
            source: GameSource::Riot,
            exe_path: Some(r"C:\Riot Games\Riot Client\RiotClientServices.exe".to_string()),
            install_dir: Some(r"C:\Riot Games\VALORANT".to_string()),
            ..Default::default()
        },
        GameEntry {
            id: "riot_lol".to_string(),
            title: "League of Legends".to_string(),
            sort_title: "league of legends".to_string(),
            source: GameSource::Riot,
            exe_path: Some(r"C:\Riot Games\Riot Client\RiotClientServices.exe".to_string()),
            install_dir: Some(r"C:\Riot Games\League of Legends".to_string()),
            ..Default::default()
        },
        GameEntry {
            id: "mc_1".to_string(),
            title: "Minecraft: Vanilla".to_string(),
            sort_title: "minecraft: vanilla".to_string(),
            source: GameSource::Minecraft,
            exe_path: Some(r"C:\Prism\prismlauncher.exe".to_string()),
            install_dir: Some(r"C:\Prism\instances\Vanilla".to_string()),
            ..Default::default()
        },
        GameEntry {
            id: "mc_2".to_string(),
            title: "Minecraft: Modded".to_string(),
            sort_title: "minecraft: modded".to_string(),
            source: GameSource::Minecraft,
            exe_path: Some(r"C:\Prism\prismlauncher.exe".to_string()),
            install_dir: Some(r"C:\Prism\instances\Modded".to_string()),
            ..Default::default()
        },
    ];
    let out = dedup_and_merge(&[], disc);
    assert_eq!(out.len(), 4);
}

#[test]
fn dedup_keeps_distinct_standalone_same_cleaned_title_and_retains_offline_drives() {
    let disc = vec![
        GameEntry {
            id: "std_1".to_string(),
            title: "Doom".to_string(),
            sort_title: "doom".to_string(),
            source: GameSource::Standalone,
            drive: "E:".to_string(),
            install_dir: Some(r"E:\Games\Doom (1993)".to_string()),
            exe_path: Some(r"E:\Games\Doom (1993)\doom.exe".to_string()),
            ..Default::default()
        },
        GameEntry {
            id: "std_2".to_string(),
            title: "Doom".to_string(),
            sort_title: "doom".to_string(),
            source: GameSource::Standalone,
            drive: "E:".to_string(),
            install_dir: Some(r"E:\Games\Doom (2016)".to_string()),
            exe_path: Some(r"E:\Games\Doom (2016)\doomx64.exe".to_string()),
            ..Default::default()
        },
    ];
    let merged = dedup_and_merge(&[], disc);
    assert_eq!(merged.len(), 2);

    // Unplugged drive retention marks entry offline instead of dropping metadata
    let prev = vec![GameEntry {
        id: "steam_ext".to_string(),
        title: "External Game".to_string(),
        sort_title: "external game".to_string(),
        source: GameSource::Steam,
        drive: "G:".to_string(),
        favorite: true,
        playtime_secs: 3600,
        ..Default::default()
    }];
    let offline: std::collections::HashSet<String> = ["G:".to_string()].into_iter().collect();
    let kept = crate::scanner::dedup::dedup_and_merge_with_offline(&prev, vec![], &offline);
    assert_eq!(kept.len(), 1);
    assert!(!kept[0].installed);
    assert!(kept[0].favorite);
    assert_eq!(kept[0].playtime_secs, 3600);
}

#[test]
fn unicode_safety_and_uri_allowlist_and_filename_guards() {
    // Non-ASCII 6-byte string must NOT panic parse_hex_color
    assert_eq!(parse_hex_color("中文"), None);
    assert_eq!(parse_hex_color("ééé"), None);

    // Turkish dotted capital I expands byte length under to_lowercase()
    let cleaned = clean_folder_title("İSTANBUL.v1.2.Repack");
    assert!(!cleaned.is_empty());

    // URI scheme allowlist
    assert!(crate::launcher::is_allowed_uri("steam://rungameid/123"));
    assert!(crate::launcher::is_allowed_uri(
        "com.epicgames.launcher://apps/foo"
    ));
    assert!(!crate::launcher::is_allowed_uri(
        "file:///C:/Windows/System32/cmd.exe"
    ));
    assert!(!crate::launcher::is_allowed_uri(
        "ms-msdt:/id PCWDiagnostic"
    ));
    assert!(!crate::launcher::is_allowed_uri("javascript:alert(1)"));
    assert!(!crate::launcher::is_allowed_uri(""));

    // Windows arg quoting
    assert_eq!(crate::launcher::quote_windows_arg("-dx12"), "-dx12");
    assert_eq!(
        crate::launcher::quote_windows_arg(r"C:\My Games\Mod"),
        r#""C:\My Games\Mod""#
    );

    // Reserved names, trailing dots, and non-ASCII collision resistance
    assert!(sanitize_filename("CON").starts_with('_'));
    assert!(sanitize_filename("nul.txt").starts_with('_'));
    assert!(!sanitize_filename("MyTheme...").ends_with('.'));
    assert_ne!(sanitize_filename("日本語"), sanitize_filename("한국어"));
}

#[test]
fn add_game_draft_does_not_double_args() {
    let draft = crate::ui::dialogs::AddGameDraft {
        open: true,
        title: "Test".to_string(),
        exe_path: r"D:\Test\test.exe".to_string(),
        args: "-fullscreen -nosound".to_string(),
        cover_path: String::new(),
        tags: "indie".to_string(),
    };
    let entry = draft.build_entry().unwrap();
    if let LaunchAction::Executable { args, .. } = entry.launch {
        assert!(
            args.is_empty(),
            "launch.args must be empty to avoid duplicating custom_args"
        );
    } else {
        panic!("expected Executable");
    }
    assert_eq!(entry.custom_args, "-fullscreen -nosound");
}

#[test]
fn excluded_dir_boundary_fake_godot_pck_and_deep_vdf() {
    // Exclude E:\Work must NOT skip E:\Workshop
    let excluded = vec![r"E:\Work".to_string()];
    assert!(crate::scanner::standalone::should_skip_dir(
        std::path::Path::new(r"E:\Work\secret"),
        &excluded
    ));
    assert!(!crate::scanner::standalone::should_skip_dir(
        std::path::Path::new(r"E:\Workshop\Game"),
        &excluded
    ));

    // Fake Wwise .pck (missing GDPC magic bytes) must NOT trigger Godot fingerprint
    let td = tempdir().unwrap();
    let fake_gd = td.path().join("AudioTool");
    fs::create_dir_all(&fake_gd).unwrap();
    fs::write(fake_gd.join("tool.exe"), vec![0u8; 1024]).unwrap();
    fs::write(fake_gd.join("sounds.pck"), b"AKPKfakewwise").unwrap();
    assert!(analyze_candidate_dir(&fake_gd, false).is_none());

    // Valid GDPC .pck MUST detect Godot
    let real_gd = td.path().join("RealGodot");
    fs::create_dir_all(&real_gd).unwrap();
    fs::write(real_gd.join("game.exe"), vec![0u8; 1024]).unwrap();
    fs::write(real_gd.join("game.pck"), b"GDPC\x02\x00\x00\x00").unwrap();
    assert!(
        analyze_candidate_dir(&real_gd, false)
            .unwrap()
            .reason
            .contains("Godot")
    );

    // Deeply nested malformed VDF must NOT stack overflow
    let deep = format!("{}{}", "\"a\" { ".repeat(120), "}".repeat(120));
    let _ = parse_vdf(&deep);

    // XML comments & single quotes + numeric entities
    let xml = r#"<!-- <Identity Name="Fake.Comment" /> --><Identity Name='Real.Game' />"#;
    assert_eq!(
        attr_value(xml, "<Identity", "Name").as_deref(),
        Some("Real.Game")
    );
    assert_eq!(
        extract_xml_tag("<t>A &lt; B &gt; C&#39;s &#x27;ok&#x27;</t>", "t").as_deref(),
        Some("A < B > C's 'ok'")
    );
}

// ---------------- NEW FEATURES TESTS (VULKAN, AUDIO, PROGRESSION, CLEANUP, BACKFILL, INFO) ----------------

#[test]
fn config_compat_gpu_backend_and_legacy_sound_aliases() {
    use crate::models::{GpuBackend, SoundProfile};
    let legacy = r#"{ "audio": { "profile": "Obsidian" } }"#;
    let cfg: AppConfig = serde_json::from_str(legacy).unwrap();
    assert_eq!(cfg.audio.profile, SoundProfile::Flat);
    assert_eq!(cfg.gpu_backend, GpuBackend::Auto);

    let legacy_warm = r#"{ "audio": { "profile": "Warm" } }"#;
    let cfg_w: AppConfig = serde_json::from_str(legacy_warm).unwrap();
    assert_eq!(cfg_w.audio.profile, SoundProfile::SoftMatte);

    let vulkan_cfg = r#"{ "gpu_backend": "Vulkan" }"#;
    let cfg_v: AppConfig = serde_json::from_str(vulkan_cfg).unwrap();
    assert_eq!(cfg_v.gpu_backend, GpuBackend::Vulkan);
}

#[test]
fn flat_audio_synthesis_bounds_and_all_cues_non_empty() {
    use crate::audio::{UiSound, synthesize_unit};
    use crate::models::SoundProfile;

    for &profile in SoundProfile::ALL {
        for &sound in UiSound::ALL {
            let pcm = synthesize_unit(sound, profile, 44100);
            assert!(!pcm.is_empty(), "empty pcm for {sound:?}/{profile:?}");
            let peak = pcm.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
            assert!(peak > 0.005, "silent pcm for {sound:?}/{profile:?}");
            assert!(
                peak <= 0.91,
                "clipping pcm ({peak}) for {sound:?}/{profile:?}"
            );
            assert!(pcm.iter().all(|s| s.is_finite()), "NaN/Inf in pcm");
        }
    }
}

#[test]
fn progression_catalog_has_hundreds_of_unique_achievements_and_xp_curve() {
    use crate::progression::{
        BadgeTier, EVOLVING_BADGES, EvalSnapshot, ProfileState, achievement_catalog,
        evaluate_achievements, level_from_xp, total_xp_for_level,
    };

    let cat = achievement_catalog();
    assert!(
        cat.len() >= 250,
        "expected 250+ achievements, got {}",
        cat.len()
    );
    let mut ids = std::collections::HashSet::new();
    for def in cat {
        assert!(
            ids.insert(def.id.as_str()),
            "duplicate achievement id: {}",
            def.id
        );
        assert!(def.target > 0);
        assert!(def.xp_reward > 0);
    }

    // Level curve strictly monotonic
    assert_eq!(level_from_xp(0).level, 1);
    let mut prev_xp = 0;
    for lv in 2..=50 {
        let req = total_xp_for_level(lv);
        assert!(req > prev_xp, "xp curve must increase at level {lv}");
        assert_eq!(level_from_xp(req).level, lv);
        prev_xp = req;
    }

    // Achievement evaluation + badge evolution
    let mut prof = ProfileState::default();
    let cfg = AppConfig::default();
    let games: Vec<GameEntry> = (0..16)
        .map(|i| GameEntry {
            id: format!("g_{i}"),
            title: format!("Game {i}"),
            sort_title: format!("game {i}"),
            source: if i % 2 == 0 {
                GameSource::Steam
            } else {
                GameSource::Epic
            },
            drive: if i % 2 == 0 {
                "E:".to_string()
            } else {
                "F:".to_string()
            },
            playtime_secs: 7200,
            favorite: i < 3,
            cover_path: Some("c.png".to_string()),
            ..Default::default()
        })
        .collect();
    let out = evaluate_achievements(&mut prof, &games, &cfg, 0);
    assert!(!out.newly_unlocked.is_empty());
    assert!(prof.xp > 0);

    let snap = EvalSnapshot::build(&prof, &games, &cfg, 0);
    let collector = EVOLVING_BADGES
        .iter()
        .find(|b| b.id == "collector")
        .unwrap();
    let (tier, val, _, _) = snap.badge_status(collector);
    assert_eq!(val, 16);
    assert_eq!(tier, BadgeTier::Silver);
}

#[test]
fn streak_calculation_handles_consecutive_same_day_and_reset() {
    use crate::progression::{ProfileState, day_delta, record_daily_login};

    assert_eq!(day_delta("2026-12-30", "2026-12-31"), Some(1));
    assert_eq!(day_delta("2026-12-31", "2027-01-01"), Some(1));
    assert_eq!(day_delta("2026-02-28", "2026-03-01"), Some(1));

    let mut p = ProfileState::default();
    let (xp1, st1, inc1) = record_daily_login(&mut p, "2026-05-01");
    assert!(xp1 > 0 && st1 == 1 && !inc1);

    // Same day gives zero duplicate XP
    let (xp_dup, st_dup, _) = record_daily_login(&mut p, "2026-05-01");
    assert_eq!(xp_dup, 0);
    assert_eq!(st_dup, 1);

    // Next consecutive day increments streak
    let (xp2, st2, inc2) = record_daily_login(&mut p, "2026-05-02");
    assert!(xp2 > xp1 && st2 == 2 && inc2);

    // Gap resets current streak but keeps best_streak
    let (_, st3, inc3) = record_daily_login(&mut p, "2026-05-05");
    assert_eq!(st3, 1);
    assert!(!inc3);
    assert_eq!(p.best_streak, 2);
}

#[test]
fn cleanup_safety_validator_blocks_os_roots_and_containers() {
    use crate::cleanup::is_safe_to_delete;
    let ol_root = std::path::Path::new(r"C:\Users\alice\AppData\Roaming\OLauncher");

    for bad in [
        r"C:\",
        r"E:\",
        r"C:\Windows",
        r"C:\Windows\System32",
        r"C:\Program Files",
        r"C:\Program Files (x86)",
        r"C:\Program Files\Steam",
        r"C:\Users\alice",
        r"C:\Users\alice\Documents",
        r"C:\Users\alice\Desktop",
        r"E:\Games",
        r"F:\SteamLibrary",
        r"C:\Users\alice\AppData\Roaming\OLauncher",
        r"C:\Users\alice\AppData\Roaming\OLauncher\config.json",
        r"E:\Games\..\..\Windows",
    ] {
        assert!(
            !is_safe_to_delete(std::path::Path::new(bad), ol_root),
            "must block: {bad}"
        );
    }

    for good in [
        r"E:\Games\MyCoolGame",
        r"F:\SteamLibrary\steamapps\common\Hades",
        r"C:\Users\alice\AppData\Roaming\MyCoolGame",
        r"C:\Users\alice\AppData\Roaming\OLauncher\artwork\cov_1.png",
    ] {
        assert!(
            is_safe_to_delete(std::path::Path::new(good), ol_root),
            "should allow: {good}"
        );
    }
}

#[test]
fn backfill_title_similarity_and_game_info_spec_fit() {
    use crate::backfill::{normalize_title, title_similarity};
    use crate::game_info::{
        CachedGameInfo, HardwareProfile, compute_adjusted_fit, estimate_gpu_tier, parse_ram_gb,
        parse_storage_gb, strip_html_to_text,
    };

    assert_eq!(
        normalize_title("The Witcher 3: Definitive Edition"),
        "witcher 3"
    );
    assert!(
        title_similarity(
            &normalize_title("Cyberpunk 2077"),
            &normalize_title("Cyberpunk 2077")
        ) == 1.0
    );
    assert!(
        title_similarity(
            &normalize_title("Cyberpunk 2077"),
            &normalize_title("Portal 2")
        ) < 0.2
    );

    let html = "<strong>Minimum:</strong><br><ul><li><strong>Memory:</strong> 16 GB RAM</li><li><strong>Graphics:</strong> NVIDIA GTX 1060</li><li><strong>Storage:</strong> 70 GB available space</li></ul>";
    let clean = strip_html_to_text(html);
    assert!(clean.contains("Memory: 16 GB RAM"));
    assert_eq!(parse_ram_gb(&clean), Some(16));
    assert_eq!(parse_storage_gb(&clean), Some(70));
    assert!(estimate_gpu_tier("NVIDIA GeForce RTX 5070 Ti") > estimate_gpu_tier("GTX 1060"));

    let hw = HardwareProfile {
        gpu_name: "NVIDIA GeForce RTX 5070 Ti".to_string(),
        gpu_tier: 9,
        cpu_name: "Intel Core".to_string(),
        cpu_cores: 16,
        ram_gb: 32,
        os_name: "Windows 11".to_string(),
    };
    let info = CachedGameInfo {
        raw_min_text: clean.clone(),
        raw_rec_text: "Memory: 16 GB RAM\nGraphics: RTX 2060\nStorage: 70 GB available space"
            .to_string(),
        ..Default::default()
    };
    let game = GameEntry {
        drive: "F:".to_string(),
        ..Default::default()
    };
    let fit = compute_adjusted_fit(&hw, &info, &game, &[]);
    assert_eq!(fit.verdict, "Exceeds Recommended");
}

#[test]
fn unlock_gating_respects_level_streak_and_achievements() {
    use crate::models::{CursorShape, ParticleStyle, ShaderStyle};
    use crate::progression::{
        cursor_requirement, font_requirement, particle_requirement, shader_requirement,
        theme_requirement,
    };

    assert!(theme_requirement("Obsidian Minimal").is_met(1, 0, 0));
    assert!(!theme_requirement("Midnight Sakura").is_met(1, 0, 0));
    assert!(theme_requirement("Midnight Sakura").is_met(3, 0, 0));
    assert!(!theme_requirement("Obsidian Gold").is_met(50, 3, 200));
    assert!(theme_requirement("Obsidian Gold").is_met(1, 7, 0));
    assert!(!theme_requirement("Nebula Glass").is_met(50, 10, 49));
    assert!(theme_requirement("Nebula Glass").is_met(1, 0, 50));

    assert!(!font_requirement("consolas").is_met(5, 0, 0));
    assert!(font_requirement("consolas").is_met(12, 0, 0));
    assert!(!shader_requirement(ShaderStyle::VoidPulse).is_met(2, 0, 0));
    assert!(shader_requirement(ShaderStyle::VoidPulse).is_met(6, 0, 0));
    assert!(!particle_requirement(ParticleStyle::Snow).is_met(2, 0, 0));
    assert!(particle_requirement(ParticleStyle::Snow).is_met(4, 0, 0));
    assert!(!cursor_requirement(CursorShape::Orb).is_met(5, 0, 0));
    assert!(cursor_requirement(CursorShape::Orb).is_met(17, 0, 0));
}

#[test]
fn net_guards_vanity_extraction_cache_freshness_and_vram_rejection() {
    use crate::achievements_sync::extract_vanity_or_id;
    use crate::game_info::{CachedGameInfo, parse_ram_gb};

    // Non-HTTPS URLs must be rejected immediately
    assert!(crate::net::get_json("http://example.com/api", None).is_err());
    assert!(crate::net::download_bytes("file:///C:/Windows/win.ini", 1024).is_err());

    // Steam profile URL & vanity extraction
    assert_eq!(
        extract_vanity_or_id("https://steamcommunity.com/profiles/76561198000000001/"),
        "76561198000000001"
    );
    assert_eq!(
        extract_vanity_or_id("https://steamcommunity.com/id/my_cool_name/"),
        "my_cool_name"
    );
    assert_eq!(
        extract_vanity_or_id("76561198000000001"),
        "76561198000000001"
    );

    // Failed empty cache entries must NOT be considered fresh
    let failed = CachedGameInfo {
        fetched_epoch: 1000,
        fetch_ok: false,
        ..Default::default()
    };
    assert!(!failed.is_fresh(1010));
    let ok = CachedGameInfo {
        fetched_epoch: 1000,
        fetch_ok: true,
        ..Default::default()
    };
    assert!(ok.is_fresh(1100));
    assert!(!ok.is_fresh(1300));

    // VRAM / Graphics lines must NOT be misparsed as system RAM
    let vram_only = "Graphics: NVIDIA RTX 4060 8 GB VRAM\nFrame rate: 60 fps";
    assert_eq!(parse_ram_gb(vram_only), None);
    let real_ram = "Graphics: RTX 4060 8 GB VRAM\nMemory: 32 GB RAM";
    assert_eq!(parse_ram_gb(real_ram), Some(32));
}

#[test]
#[ignore = "live network check against Steam public & configured Web API"]
fn live_steam_api_smoke() {
    use crate::achievements_sync::{detect_local_steam_id64, sync_external_achievements};
    use crate::game_info::fetch_game_info;
    use crate::storage::StoragePaths;

    let sample = GameEntry {
        id: "steam_2767030".to_string(),
        title: "Marvel Rivals".to_string(),
        sort_title: "marvel rivals".to_string(),
        source: GameSource::Steam,
        source_id: Some("2767030".to_string()),
        ..Default::default()
    };

    let info = fetch_game_info(&sample, None);
    println!(
        "LIVE INFO: ok={} players={:?} min={} rec={} ach={:?} note={}",
        info.fetch_ok,
        info.current_players,
        info.min_specs.len(),
        info.rec_specs.len(),
        info.total_achievements,
        info.source_note
    );
    assert!(
        info.fetch_ok,
        "expected live Steam Store fetch to succeed: {}",
        info.source_note
    );
    assert!(
        info.current_players.is_some(),
        "expected live current player count"
    );
    assert!(!info.min_specs.is_empty(), "expected minimum PC specs");
    assert!(!info.rec_specs.is_empty(), "expected recommended PC specs");

    let detected_id = detect_local_steam_id64();
    println!("DETECTED LOCAL STEAMID64: {:?}", detected_id);

    let paths = StoragePaths::resolve();
    let cfg = paths.load_config();
    if !cfg.steam_web_api_key.trim().is_empty() {
        let lib = paths.load_library();
        let sync =
            sync_external_achievements(&lib.games, &cfg.steam_web_api_key, &cfg.steam_id_64, &[]);
        for st in &sync.statuses {
            println!("SYNC [{}]: {}", st.source, st.status);
        }
        println!(
            "SYNC PLAYTIME: installed_matched={} uninstalled_hrs={:.1} owned={}",
            sync.steam_playtime_by_appid.len(),
            sync.steam_uninstalled_playtime_secs as f64 / 3600.0,
            sync.steam_owned_count
        );
        assert!(
            !sync.games.is_empty(),
            "expected Steam Web API achievements to sync"
        );
        assert!(
            sync.steam_owned_count > 0,
            "expected owned Steam games playtime to sync"
        );
    }
}

#[test]
fn pcgamingwiki_wikitext_parsing_and_title_cleanup() {
    use crate::game_info::{
        clean_query_title, clean_wikitext, parse_pcgamingwiki_wikitext, parse_ram_gb,
        parse_storage_gb,
    };

    assert_eq!(
        clean_query_title("Grand Theft Auto VI (ViceLauncher)"),
        "Grand Theft Auto VI"
    );
    assert_eq!(clean_query_title("Minecraft: All The Mods 10"), "Minecraft");
    assert_eq!(clean_query_title("Valorant (Standalone)"), "Valorant");
    assert_eq!(
        clean_wikitext(
            "TPM 2.0{{note|Windows 11 only.}} and [[Wikipedia:SSE4|SSE4.2]]<ref name=\"a\"/>"
        ),
        "TPM 2.0 (Windows 11 only.) and SSE4.2"
    );

    let sample_wt = r#"
{{Infobox game
|developers =
{{Infobox game/row/developer|Riot Games}}
|publishers =
{{Infobox game/row/publisher|Riot Games}}
|release dates =
{{Infobox game/row/date|Windows|June 2, 2020}}
|reception =
{{Infobox game/row/reception|Metacritic|valorant|80}}
|taxonomy =
{{Infobox game/row/taxonomy/monetization|free-to-play}}
{{Infobox game/row/taxonomy/modes|Multiplayer}}
{{Infobox game/row/taxonomy/genres|Shooter, Tactical}}
}}
{{System requirements
|OSfamily = Windows
|minOS    = 10 (2004), 11
|minCPU   = Intel Core i3-540
|minCPU2  = AMD Athlon 200GE
|minRAM   = 4 GB
|minHD    = 35 GB
|minGPU   = Intel HD Graphics 4000
|minGPU2  = AMD Radeon R5 220
|minVRAM  = 1GB
|minDX    = 11
|recOS    = 11
|recCPU   = Intel Core i5-7300U
|recRAM   = 16 GB
|recHD    = 35 GB
|recGPU   = Nvidia GeForce GTX 1050 Ti
|recVRAM  = 4 GB
}}
"#;

    let parsed = parse_pcgamingwiki_wikitext(sample_wt);
    assert_eq!(parsed.developers, vec!["Riot Games".to_string()]);
    assert_eq!(parsed.publishers, vec!["Riot Games".to_string()]);
    assert_eq!(parsed.release_date, "June 2, 2020");
    assert_eq!(parsed.metacritic, Some(80));
    assert_eq!(parsed.price_label, "Free to Play");
    assert!(parsed.genres.contains(&"Shooter".to_string()));
    assert!(
        parsed
            .min_specs
            .iter()
            .any(|l| l.contains("Intel Core i3-540 / AMD Athlon 200GE"))
    );
    assert!(parsed.rec_specs.iter().any(|l| l.contains("16 GB")));

    let min_joined = parsed.min_specs.join("\n");
    let rec_joined = parsed.rec_specs.join("\n");
    assert_eq!(parse_ram_gb(&min_joined), Some(4));
    assert_eq!(parse_ram_gb(&rec_joined), Some(16));
    assert_eq!(parse_storage_gb(&min_joined), Some(35));
}

#[test]
fn vicelauncher_and_nested_exe_root_detection() {
    use crate::scanner::other_launchers::detect_vicelauncher_dir;
    use crate::scanner::standalone::resolve_game_root_from_exe;

    let tmp = tempdir().unwrap();
    let root = tmp.path().join("GTA6");
    fs::create_dir_all(root.join("Game").join("Grand Theft Auto VI")).unwrap();
    fs::write(root.join("ViceLauncher.exe"), b"MZdummy").unwrap();
    fs::write(root.join("runners.json"), b"[]").unwrap();
    fs::write(root.join("logo.png"), b"PNG").unwrap();

    let entry = detect_vicelauncher_dir(&root).expect("should detect ViceLauncher");
    assert_eq!(entry.title, "Grand Theft Auto VI");
    assert_eq!(entry.platform_tag.as_deref(), Some("ViceLauncher"));
    assert!(entry.icon_path.is_some());
    assert!(entry.confidence >= 90);

    // Nested binary paths should resolve up to the true game folder
    let nested = std::path::Path::new(r"E:\CustomFolder\Anno 1800\Bin\Win64\Anno1800.exe");
    let resolved = resolve_game_root_from_exe(nested).unwrap();
    assert_eq!(
        resolved.file_name().and_then(|n| n.to_str()),
        Some("Anno 1800")
    );
}

#[test]
#[ignore = "live network check for free non-Steam game info (PCGamingWiki + Wikipedia)"]
fn live_non_steam_game_info_smoke() {
    use crate::game_info::fetch_game_info;

    for title in ["Valorant", "Fortnite", "Grand Theft Auto VI"] {
        let sample = GameEntry {
            id: format!("test_{title}"),
            title: title.to_string(),
            sort_title: title.to_ascii_lowercase(),
            source: GameSource::Standalone,
            ..Default::default()
        };
        let info = fetch_game_info(&sample, None);
        println!(
            "NON-STEAM [{}]: ok={} desc_len={} min={} rec={} devs={:?} note={}",
            title,
            info.fetch_ok,
            info.description.len(),
            info.min_specs.len(),
            info.rec_specs.len(),
            info.developers,
            info.source_note
        );
        assert!(
            info.fetch_ok,
            "expected live fetch for {title} to succeed: {}",
            info.source_note
        );
        assert!(
            !info.description.is_empty(),
            "expected description for {title}"
        );
        if title == "Valorant" || title == "Fortnite" {
            assert!(
                !info.min_specs.is_empty(),
                "expected PCGamingWiki min specs for {title}"
            );
        }
    }
}

#[test]
fn v3_drive_radar_relocate_validation_and_theme_bundle() {
    use crate::artwork::boost_accent_rgb;
    use crate::game_info::estimate_time_to_beat;
    use crate::models::{AppConfig, DriveInfo, ThemeBundle};
    use crate::progression::{
        EvalSnapshot, ProfileState, export_profile_card_png, recent_days_heatmap,
        record_play_session,
    };
    use crate::relocate::{DUST_MIN_BYTES, build_drive_radar, validate_relocate};
    use crate::ui::overlays::{RouletteMood, filter_roulette_pool};

    let drives = vec![
        DriveInfo {
            letter: "C:".to_string(),
            root: "C:\\".to_string(),
            label: "OS".to_string(),
            total_bytes: 500 * 1024 * 1024 * 1024,
            free_bytes: 100 * 1024 * 1024 * 1024,
            is_removable: false,
        },
        DriveInfo {
            letter: "E:".to_string(),
            root: "E:\\".to_string(),
            label: "Games".to_string(),
            total_bytes: 1000 * 1024 * 1024 * 1024,
            free_bytes: 400 * 1024 * 1024 * 1024,
            is_removable: false,
        },
    ];
    let games = vec![
        GameEntry {
            id: "g1".to_string(),
            title: "Dusty AAA".to_string(),
            source: GameSource::Steam,
            drive: "C:".to_string(),
            size_bytes: DUST_MIN_BYTES + 10_000_000_000,
            installed: true,
            last_played_epoch: 0,
            ..Default::default()
        },
        GameEntry {
            id: "g2".to_string(),
            title: "Quick Indie".to_string(),
            source: GameSource::Standalone,
            drive: "E:".to_string(),
            size_bytes: 2 * 1024 * 1024 * 1024,
            installed: true,
            favorite: true,
            ..Default::default()
        },
    ];

    let radar = build_drive_radar(&drives, &games);
    assert_eq!(radar.drives.len(), 2);
    assert_eq!(radar.dust_collectors.len(), 1);
    assert_eq!(radar.dust_collectors[0].game_id, "g1");

    // Refuses relocating without install dir or protected roots
    assert!(
        validate_relocate(
            &games[0],
            &drives[1],
            std::path::Path::new(r"C:\Users\alice\AppData\Roaming\OLauncher")
        )
        .is_err()
    );

    // Roulette mood filters
    let favs = filter_roulette_pool(&games, RouletteMood::Favorites);
    assert_eq!(favs.len(), 1);
    assert_eq!(favs[0].id, "g2");

    // ThemeBundle strips API keys and roundtrips style cleanly
    let mut cfg = AppConfig {
        steam_web_api_key: "SUPER_SECRET_KEY".to_string(),
        ..Default::default()
    };
    cfg.theme.accent = [255, 88, 140];
    let bundle = ThemeBundle::from_config("Neon Test".to_string(), &cfg);
    let json = serde_json::to_string(&bundle).unwrap();
    assert!(!json.contains("SUPER_SECRET_KEY"));
    let mut friend_cfg = AppConfig::default();
    bundle.apply_to_config(&mut friend_cfg);
    assert_eq!(friend_cfg.theme.accent, [255, 88, 140]);

    // Heatmap + Session log + PNG Profile Card export
    let mut prof = ProfileState::default();
    record_play_session(&mut prof, "Quick Indie", 1000, 3600, 240);
    assert_eq!(prof.recent_sessions.len(), 1);
    let hm = recent_days_heatmap(&prof, 30);
    assert_eq!(hm.len(), 30);

    let snap = EvalSnapshot::build(&prof, &games, &cfg, 0);
    let tmp = tempdir().unwrap();
    let card_path = tmp.path().join("profile_card.png");
    export_profile_card_png(
        &card_path,
        &prof,
        &snap,
        &games,
        cfg.theme.accent,
        cfg.theme.accent_secondary,
    )
    .expect("profile card PNG should export");
    assert!(card_path.is_file());
    assert!(fs::metadata(&card_path).unwrap().len() > 2000);

    // Time to beat + adaptive palette boost
    let ttb = estimate_time_to_beat(
        &["RPG".to_string()],
        &["Single-player".to_string()],
        80 * 1024 * 1024 * 1024,
    )
    .unwrap();
    assert!(ttb.main_hours >= 30);
    let boosted = boost_accent_rgb([20, 24, 30]);
    assert!(boosted[2] > 120);
}

#[test]
fn updater_version_ordering_and_checksum_parsing() {
    use crate::updater::{Version, is_sha256_hex, parse_sha256sums, sha256_hex};

    assert_eq!(Version::parse("v0.1.0"), Version::parse("0.1.0"));
    assert!(Version::parse("1.2.3").unwrap() > Version::parse("1.2.2").unwrap());
    assert!(Version::parse("1.10.0").unwrap() > Version::parse("1.9.9").unwrap());
    assert!(Version::parse("2.0.0").unwrap() > Version::parse("1.99.99").unwrap());
    assert!(Version::parse("1.0.0").unwrap() > Version::parse("1.0.0-beta.1").unwrap());
    assert_eq!(Version::parse("1.0.0-rc.1"), Version::parse("1.0.0-rc.1"));
    assert!(Version::parse("not-a-version").is_none());
    assert!(Version::parse("1.2.3.4").is_none());

    let hash = sha256_hex(b"olauncher");
    assert!(is_sha256_hex(&hash));
    assert_eq!(
        hash,
        "92d0b7b1893c4a3a115dc81fa8f2173a956038cd87e052a31e5132036840cde8"
    );

    let sums = format!(
        "0000000000000000000000000000000000000000000000000000000000000000  other.exe\n{hash} *olauncher.exe\n"
    );
    assert_eq!(parse_sha256sums(&sums, "olauncher.exe"), Some(hash.clone()));
    assert_eq!(parse_sha256sums(&sums, "missing.exe"), None);
    assert_eq!(parse_sha256sums("\nmalformed\n", "olauncher.exe"), None);
}

#[test]
fn updater_release_json_requires_https_exe_and_checksum() {
    use crate::updater::parse_release_json;
    use serde_json::json;

    let good_hash = "a".repeat(64);
    let payload = json!({
        "tag_name": "v0.2.0",
        "body": "Notes",
        "html_url": "https://github.com/dryram3n/OLauncher/releases/tag/v0.2.0",
        "draft": false,
        "prerelease": false,
        "assets": [
            {
                "name": "olauncher.exe",
                "browser_download_url": "https://github.com/dryram3n/OLauncher/releases/download/v0.2.0/olauncher.exe",
                "size": 1234,
                "digest": format!("sha256:{good_hash}")
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": "https://github.com/dryram3n/OLauncher/releases/download/v0.2.0/SHA256SUMS.txt"
            }
        ]
    });
    let rel = parse_release_json(&payload).unwrap();
    assert_eq!(rel.version.to_string(), "0.2.0");
    assert_eq!(rel.exe_sha256.as_deref(), Some(good_hash.as_str()));
    assert_eq!(rel.exe_size, Some(1234));
    assert!(rel.checksum_url.is_some());

    // Falls back to SHA256SUMS.txt when GitHub asset digest is absent.
    let mut no_digest = payload.clone();
    no_digest["assets"][0]
        .as_object_mut()
        .unwrap()
        .remove("digest");
    assert!(parse_release_json(&no_digest).is_ok());

    // No digest and no checksum file must be rejected.
    let mut insecure = no_digest.clone();
    insecure["assets"].as_array_mut().unwrap().pop();
    assert!(parse_release_json(&insecure).is_err());

    // Non-HTTPS asset URL is rejected.
    let mut http_exe = payload.clone();
    http_exe["assets"][0]["browser_download_url"] = json!("http://example.com/olauncher.exe");
    assert!(parse_release_json(&http_exe).is_err());

    // Missing exe asset is rejected.
    let mut no_exe = payload.clone();
    no_exe["assets"].as_array_mut().unwrap().remove(0);
    assert!(parse_release_json(&no_exe).is_err());

    // Drafts and pre-releases are never offered as updates.
    let mut draft = payload.clone();
    draft["draft"] = json!(true);
    assert!(parse_release_json(&draft).is_err());
    let mut pre = payload;
    pre["prerelease"] = json!(true);
    assert!(parse_release_json(&pre).is_err());
}

#[test]
fn updater_patch_notes_markdown_is_cleaned_for_display() {
    use crate::updater::{ReleaseNoteBlock, parse_release_notes};

    let notes = "<!-- hidden release template -->\n\
## What's New\n\
\n\
- **Faster scanning** with [improved detection](https://example.com) and `code` markers\n\
* Fixed a crash on startup\n\
\n\
### Fixes\n\
1. Improved *auto-update* reliability\n\
2. Polished the update popup\n\
\n\
Plain paragraph with __emphasis__ and <https://example.com>.\n\
\n\
---\n\
**Full Changelog**: https://github.com/example/repo/compare/v1...v2\n";

    let blocks = parse_release_notes(notes);
    assert_eq!(
        blocks,
        vec![
            ReleaseNoteBlock::Heading("What's New".to_string()),
            ReleaseNoteBlock::Bullet(
                "Faster scanning with improved detection and code markers".to_string()
            ),
            ReleaseNoteBlock::Bullet("Fixed a crash on startup".to_string()),
            ReleaseNoteBlock::Heading("Fixes".to_string()),
            ReleaseNoteBlock::Bullet("Improved auto-update reliability".to_string()),
            ReleaseNoteBlock::Bullet("Polished the update popup".to_string()),
            ReleaseNoteBlock::Paragraph(
                "Plain paragraph with emphasis and https://example.com.".to_string()
            ),
        ]
    );
    assert!(parse_release_notes("").is_empty());
    assert!(parse_release_notes("**Full Changelog**: https://example.com").is_empty());
    assert!(parse_release_notes("<!-- only a comment -->").is_empty());
}

#[test]
#[ignore = "live network check against the published GitHub release"]
fn live_updater_release_api_smoke() {
    use crate::updater::{Version, fetch_latest_release, is_sha256_hex, parse_release_notes};

    let release = fetch_latest_release().expect("latest GitHub release should parse");
    assert!(release.version >= Version::current());
    assert!(release.exe_url.starts_with("https://"));
    assert!(
        release.exe_sha256.as_deref().is_some_and(is_sha256_hex) || release.checksum_url.is_some()
    );
    assert!(
        !parse_release_notes(&release.notes).is_empty(),
        "published release should include displayable patch notes"
    );
}

#[test]
fn audit_security_and_boundary_regressions() {
    use crate::achievements_sync::extract_vanity_or_id;
    use crate::audio::{UiSound, synthesize_unit};
    use crate::cleanup::{
        is_safe_to_delete, is_valid_hkcu_uninstall_subkey, parse_uninstaller_command,
    };
    use crate::game_info::{
        estimate_gpu_tier_opt, parse_ram_gb, parse_storage_gb, strip_html_to_text,
    };
    use crate::launcher::{
        is_allowed_uri, quote_windows_arg, sanitize_shortcut_name, split_args, validate_aumid,
    };
    use crate::models::SoundProfile;
    use crate::progression::{ProfileState, day_delta, record_daily_login};
    use crate::relocate::rebase_path_ci;
    use crate::scanner::drives::{drive_letter_of, is_excluded_drive};
    use crate::scanner::xbox::attr_value;
    use crate::storage::{read_json_with_backup, sanitize_filename};
    use crate::updater::{parse_release_json, parse_sha256sums};
    use std::path::Path;

    // Cleanup path boundary, UNC, verbatim, and empty root guards
    let ol = Path::new(r"C:\Users\alice\AppData\Roaming\OLauncher");
    assert!(is_safe_to_delete(Path::new(r"E:\Games\Hades"), Path::new("")));
    assert!(!is_safe_to_delete(Path::new(r"C:\Windows"), Path::new("")));
    assert!(!is_safe_to_delete(Path::new(r"E:\Games\..\Windows\System32"), ol));
    assert!(!is_safe_to_delete(Path::new(r"\\server\share\game"), ol));
    assert!(!is_safe_to_delete(Path::new(r"\\?\C:\Windows"), ol));
    assert!(!is_safe_to_delete(ol, ol));
    assert!(is_safe_to_delete(&ol.join("artwork").join("a.png"), ol));
    assert!(is_valid_hkcu_uninstall_subkey(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\MyGame_is1"
    ));
    assert!(!is_valid_hkcu_uninstall_subkey(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\.."
    ));
    assert!(!is_valid_hkcu_uninstall_subkey("MyGame_is1"));
    assert!(parse_uninstaller_command("").is_none());
    let (uexe, uargs) =
        parse_uninstaller_command(r#""C:\NonExistent\unins000.exe" /SILENT"#).unwrap();
    assert_eq!(uexe, r"C:\NonExistent\unins000.exe");
    assert_eq!(uargs, vec!["/SILENT"]);

    // Case-insensitive component-aware relocate rebase
    assert_eq!(
        rebase_path_ci(
            Path::new(r"c:\games\hades\Content\Hades.exe"),
            Path::new(r"C:\Games\Hades"),
            Path::new(r"E:\OLauncher\Hades"),
        )
        .as_deref(),
        Some(Path::new(r"E:\OLauncher\Hades\Content\Hades.exe"))
    );
    assert!(
        rebase_path_ci(
            Path::new(r"C:\Games\Hades2\Hades2.exe"),
            Path::new(r"C:\Games\Hades"),
            Path::new(r"E:\OLauncher\Hades"),
        )
        .is_none()
    );

    // Launcher args, URI, AUMID, quoting, and shortcut name guards
    assert_eq!(
        split_args(r#"-a "" -b "say \"hi\"""#),
        vec!["-a", "", "-b", r#"say "hi""#]
    );
    assert_eq!(quote_windows_arg(r"C:\foo bar\"), r#""C:\foo bar\\""#);
    assert!(!is_allowed_uri(" steam://rungameid/10"));
    assert!(!is_allowed_uri("steam://rungameid/10\n"));
    assert!(!is_allowed_uri("steam://"));
    assert!(is_allowed_uri("steam://rungameid/10"));
    assert!(validate_aumid("Microsoft.HaloInfinite_8wekyb3d8bbwe!Game").is_ok());
    assert!(validate_aumid("Evil!App;rm").is_err());
    assert!(validate_aumid("a..b!c").is_err());
    assert_eq!(sanitize_shortcut_name("CON. ."), "_CON");
    assert_eq!(sanitize_shortcut_name("   "), "untitled");

    // Updater BOM + binary marker + host allowlist
    let h = "b".repeat(64);
    assert_eq!(
        parse_sha256sums(&format!("\u{feff}{h} *./olauncher.exe\r\n"), "olauncher.exe"),
        Some(h.clone())
    );
    let evil_json = serde_json::json!({
        "tag_name": "v9.9.9",
        "draft": false,
        "prerelease": false,
        "assets": [{
            "name": "olauncher.exe",
            "browser_download_url": "https://evil.example/olauncher.exe",
            "digest": format!("sha256:{h}")
        }]
    });
    assert!(parse_release_json(&evil_json).is_err());

    // Storage corrupt backup & deterministic punctuation sanitization
    let td = tempdir().unwrap();
    let bad = td.path().join("cfg.json");
    fs::write(&bad, "{bad json").unwrap();
    assert!(read_json_with_backup::<AppConfig>(&bad).is_none());
    assert!(
        fs::read_dir(td.path())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".corrupt."))
    );
    assert!(sanitize_filename("???").starts_with("item_"));

    // Game info HTML, single-line storage TB parsing, GPU tier fallback
    let txt = strip_html_to_text(
        "OS: 64-bit, Memory: 16 GB RAM, Storage: 1.5 TB, Note: a < b &#8212; ok",
    );
    assert!(txt.contains("a < b"));
    assert!(!txt.contains('\u{2014}'));
    assert_eq!(parse_ram_gb(&txt), Some(16));
    assert_eq!(parse_storage_gb(&txt), Some(1536));
    assert_eq!(estimate_gpu_tier_opt("Voodoo 3 3000"), None);
    assert!(estimate_gpu_tier_opt("RTX 4070").is_some());

    // Vanity URL stripping, XML tag boundary, drive normalization, backward clock, wheel audio
    assert_eq!(
        extract_vanity_or_id("https://steamcommunity.com/id/cool_user/?tab=all#top"),
        "cool_user"
    );
    assert_eq!(
        attr_value(
            r#"<ExecutableList Name="Wrong" /><Executable Name="Right.exe" />"#,
            "<Executable",
            "Name"
        )
        .as_deref(),
        Some("Right.exe")
    );
    assert_eq!(drive_letter_of(Path::new(r"\\?\E:\Games")), "E:");
    assert!(is_excluded_drive("D:", &["D".to_string()]));
    let mut p = ProfileState::default();
    record_daily_login(&mut p, "2026-06-10");
    let (xp, streak, inc) = record_daily_login(&mut p, "2026-06-08");
    assert_eq!((xp, streak, inc), (0, 1, false));
    assert_eq!(day_delta("2026-06-10", "2026-06-08"), Some(-2));
    for cue in [UiSound::WheelTick, UiSound::WheelWin] {
        let pcm = synthesize_unit(cue, SoundProfile::Flat, 44100);
        assert!(!pcm.is_empty() && pcm.iter().all(|s| s.is_finite()));
    }
}
