# OLauncher Deep Audit & Upgrade Notes

Date: 2027-01-02
Scope: Goals 1 through 6 (Security/Bug Audit, UI/UX & Settings Split, Blender 3D Roulette & Emblems, Overlay Beta Overhaul, 5 Expansive Features, OLauncher Rewind & Floating Game Logos)

## Goal 1: Deep Audit, Fixes, & Ephemeral Probe Tests

### High-Impact Fixes Applied
- **Path & Registry Safety**: Hardened filename sanitization, Windows reserved device name handling (`CON`, `PRN`, `AUX`, `NUL`, etc.), owned-directory prefix boundary checks, and HKCU uninstall subkey validation.
- **Rust 2024 Compatibility**: Renamed reserved keyword `gen` to `cur_gen` in `src/artwork.rs`.
- **Network & Sync Guards**: Added shared `AtomicBool` early abort on `InvalidKey`/`PrivateProfile` in `src/achievements_sync.rs`, stripped `?`/`#` fragments in vanity URL extraction, and tightened `<5`-char token matching in `src/captures.rs`.
- **Scanner & Game Info Fixes**:
  - `src/scanner/steam.rs`: skip `library_hero_blur`, validate icon extensions, reject empty normalized stems.
  - `src/scanner/emulators.rs`: added RetroArch core DLL lookup for folder-scanned ROMs.
  - `src/game_info.rs`: added `known_appid` digit guard, fixed `strip_prefix`/`strip_suffix` chaining in `extract_fixbox_desc` and `parse_template_kv`, ASCII case-insensitive `{{system requirements` match, and fixed single-line `parse_storage_gb` to slice from the storage keyword offset (previously `"Memory: 16 GB RAM, Storage: 1.5 TB"` returned `Some(16)` instead of `Some(1536)`).
- **Captures Discovery**: Replaced hardcoded user paths with registry Steam roots and `SHGetKnownFolderPath` for Videos/Pictures.
- **Release Panic Safety**: Avoided unchecked indexing and arbitrary UTF-8 byte slicing under `panic = "abort"`.

### Ephemeral Probe Tests (Run & Deleted)
- Created `src/audit_probe_tests.rs` with 3 targeted probes:
  - `probe_scanner_edge_cases`
  - `probe_cleanup_and_relocate_edge_cases`
  - `probe_launcher_net_updater_storage_audio`
- Caught and fixed the real single-line `parse_storage_gb` bug in `src/game_info.rs`.
- Passed 3/3, then deleted `src/audit_probe_tests.rs` and removed its module declaration from `src/main.rs`.
- Added permanent regression test `audit_security_and_boundary_regressions` in `src/tests.rs`.

## Goal 2: UI/UX Polish & Dedicated Settings Split

- Split app management (`ActivePage::AppSettings`, `src/ui/app_settings_view.rs`, accessible via right-side geometric `Gear` button with update dot and `Ctrl+,`) from visual theming (`ActivePage::Settings`, `src/ui/settings_view.rs` "Customize Studio"):
  - **Settings & Updates**: Updates & About (with Blender 3D `BrandEmblem`, release notes, portable `Open Updates Folder`), General & Startup, Hotkeys & Input (live registration status pills + collision warning + shortcut table), Scanner & Integrations (per-field `Reveal` toggles, Enter-to-add, locked during active scan), System & Diagnostics (GPU backend, hardware profile, Style Pack export/import, 2-step confirms for Clear Art Cache & Reset Profile).
  - **Customize Studio**: Theme, Layout (commit-on-release UI Scale draft), Effects (`low_motion_idle`), Cursor (sliders disabled when `System` + test pad), Audio (soundboard disabled when muted).
- Added `CursorIcon::PointingHand` hover feedback across cards, icon buttons, pills, command palette rows, and unlock chips.
- Global hotkey capture suppression (`hotkey::is_capturing_hotkey(ctx)`) blocks shortcuts and `Esc` while rebinding keys.
- Polished Command Palette (`src/ui/overlays.rs`): added `Open Settings & Updates`, scroll-to-selected, hover highlight, and search box focus.
- Library & Spotlight (`src/ui/library_view.rs`): wired `theme.surface_opacity`, expanded Spotlight clip bounds so metadata never clips, and added floating transparent game logos.
- Detail Drawer (`src/ui/detail_drawer.rs`): wrapped action buttons, added variant delete button with safe `active_variant` index adjustment, URI/Store CLI args hint, async captures/auto-variants discovery on background thread, and `"Set Logo..."` picker.
- Profile Studio (`src/ui/profile_view.rs`): heatmap hover tooltips + `Less..More` legend, clickable unlocked reward chips jumping to the corresponding Customize tab, 40/page pagination for Achievements, and Blender 3D badge tier medallions.
- Drive Radar (`src/ui/drive_radar_view.rs`): cached `DriveRadarSnapshot`, reset stale target drive when matching source drive, and added deduplicated Save Vault storage summary.
- Immersive Mode (`src/ui/immersive_view.rs`): wrapped Quick Menu in `ScrollArea::vertical()`, added `Library Filter` switcher, `"Toggle Overlay HUD"`, and fixed `quit_app` to set `allow_real_quit = true`.
- Desktop keyboard/gamepad navigation: wired `NavEvent::Up`, `NavEvent::Down`, `NavEvent::PagePrev`, and `NavEvent::PageNext`.

## Goal 3: Blender 3D Spinning Roulette Wheel & Emblems

- Authored headless Blender 5.3.1 scripts (`tools/blender/generate_roulette_wheel.py`, `tools/blender/generate_emblems.py`) using Cycles CPU with transparent film, exported `.blend`/`.glb` to `assets/models/`, and rendered RGBA WebP sprites.
- Visually inspected every sprite and iterated to remove grain from `wheel_sheen.webp` and emissive white clipping on `olauncher_emblem.webp` and tier medallions (kept emissive strength in `0.45..0.85`).
- Total embedded asset size: `78,368 bytes` (`76.5 KB`), well under the `500 KB` budget.
- Built `src/ui/blender_assets.rs` (lazy decode + `clear_cache()` wired to True Sleep Mode + pivot-accurate 4-vertex rotated `egui::Mesh`).
- Rebuilt Roulette in `src/ui/roulette_view.rs` as a physics-driven wheel with spring-damper top pointer clapper, exact angle-to-winner alignment (unit-tested), drag-flick/click/`Space` spin, celebratory sparks, audio cues, source/mood filters (`PlayNext` connected to `config.play_next_queue`), cover art, and `Veto & Re-Spin`.
- Removed dead legacy `RouletteState`/`RouletteAction`/`render_roulette_modal` from `src/ui/overlays.rs` (kept `RouletteMood` & `filter_roulette_pool` for tests).

## Goal 4: Overlay (Beta) Audit & Overhaul

- Fixed `PresentMon` Frame Generation `MsBetweenPresents == NA` fallback, extended stall window to 3500ms, scoped `"framegeneration"` detection to avoid false positives, and switched to atomic `PresentMon.exe.old` swaps.
- Replaced hardcoded telemetry strings with user `config.hotkey`, added `CpuMonitor` (`GetSystemTimes`), `PdhGpuMonitor` using locale-independent `PdhAddEnglishCounterW`, VRAM usage, local clock, session timer, pinned note, and `OverlayPreset::Strip` horizontal bar mode.
- Added opt-in `OverlayCrosshairConfig` (**strictly `enabled: false` by default**) rendered on a second click-through layered window.
- Added DPI scaling (`GetDpiForMonitor` via `shcore.dll`), `FontSet` caching, `GdiFlush()` before DIB pixel pass, null DC guards, UTF-8 safe `flush_lines`, `mode_utf16` 1-byte latch fix, ETW access denied latch (stops 15s respawn loop), anti-cheat single module scan per tracked game PID (`scan_game_modules`), `hide_when_unfocused`, 90s URI PID discovery with lifetime latching (`src/launcher.rs`), and idle sleep throttling (`200ms` hidden / `50ms` visible).
- Rebuilt `src/ui/overlay_view.rs` into 4 clean sub-tabs (`QuickSetup`, `HudBuilder`, `Telemetry`, `TipsLookups`) with FSE/Borderless banner, ETW permissions card, live Strip/vertical preview, crosshair controls, and searchable cached game picker.

## Goal 5: 5 Expansive Features (Reviewer-Verified: Neon Medium)

All 5 features were implemented with `APPROVE WITH CHANGES` reviewer safeguards integrated and zero top-bar bloat:
1. **Local Save-Game Vault (`src/save_vault.rs`)**: Content-addressed SHA-256 blobs + manifests, 256 MB / 5,000-file caps, symlink/reparse/protected-root guards, running-game guard, verify-before-restore with mandatory pre-restore safety backup, optional sync directory, and 2s delayed post-exit auto-backups on a background thread. Fixed same-second snapshot ID collision using atomic sequence counter `SNAP_SEQ`.
2. **Per-Game Launch Orchestrator (`src/orchestrator.rs`)**: OS env var blocklist, direct `.exe` companion validation (UNC blocked unless confirmed, no shell scripts), `SetPriorityClass` on spawned `Child` handles, graceful `WM_CLOSE` companion close, and crash-safe ref-counted `powrprof.dll` High-Performance power plan switching with startup recovery (`power_state.json`).
3. **Smart Playlists & Play Next Queue (`src/smart_collections.rs`)**: `CompletionStatus`, 1-5 star ratings, optional HLTB hours override, rule-based `SmartPlaylist` (max 12 rules, 4 starter playlists), evaluated inside `refresh_caches()` (never per frame), automatic pruning of deleted IDs from `play_next_queue`, sidebar sections, Rule Builder modal, and direct Roulette `Play Next` integration.
4. **Play Session Journal & Analytics (`src/journal.rs`)**: `sessions.json` capped at 5,000 entries, records sessions `>= 60s` (or `>= 30s` with notes), attaches FPS/1% lows only when `sample_count >= 120`, reuses `game.notes` for `"Where I Left Off"`, renders weekly/day-of-week charts in `ProfileTab::Journal`, and provides privacy-safe CSV/JSON exports omitting paths and SteamIDs.
5. **Safe Game Config / INI Lab (`src/config_lab.rs`)**: Async discovery (depth 3, max 30 files), symlink/binary/UTF-16/1 MB guards, line-preserving INI/CFG patcher preserving comments, ordering, blank lines, and CRLF endings, inline diff preview, verified `.olauncher.bak` backup before writes, and 1-click rollback.

## Goal 6: OLauncher Rewind, Floating Game Logos, & 3D Badge Medallions

- **OLauncher Rewind (`src/ui/rewind_view.rs`, `ProfileTab::Rewind`)**: Interactive showcase with Blender 3D `BrandEmblem`, deterministic archetype classifier (`Fresh Explorer` empty fallback, `Marathon Runner`, `Launcher Nomad`, `Genre Sampler`, `Single-Title Devotee`, `Curated Tactician`), top games bar chart, source breakdown, and 960x540 PNG Rewind Card export.
- **Floating Transparent Game Logos**: Wired `art.get_logo(game)` with soft dark rounded scrims in both the Library Hero Spotlight banner and Immersive Mode, plus `"Set Logo..."` picker in the Detail Drawer.
- **3D Badge Tier Medallions**: Rendered Blender 3D Bronze/Silver/Gold/Platinum/Obsidian medallions on unlocked evolving badges in Profile Studio.
