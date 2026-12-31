# OLauncher

A low-footprint, GPU-accelerated unified game launcher built in pure Rust (`eframe`/`egui` + `wgpu` DX12 & Vulkan).

## Highlights

- **Vulkan & DirectX 12 GPU backends**: Select `Auto (DX12 / Vulkan)`, `DirectX 12`, or `Vulkan` in Customize > General with live active adapter readout.
- **Unified multi-drive scanner**: Dynamically enumerates every fixed and removable drive and detects games across Steam, Epic Games (including `.egstore` and Heroic/Legendary), GOG Galaxy, Ubisoft Connect, EA App / Origin, Battle.net, Riot Games, Xbox / Microsoft Store (`.GamingRoot` + `MicrosoftGame.Config`), itch.io, Amazon Games, Minecraft / Prism Launcher, HoYoPlay, emulators and ROM libraries (RetroArch `.lpl`, Dolphin, PCSX2, RPCS3, DuckStation, PPSSPP, Cemu, Switch, 3DS, Xenia, mGBA, melonDS, ScummVM), plus a smart parallel standalone detector with noise rejection.
- **Automatic artwork backfill**: Backfills missing covers and hero banners via Steam public CDN (`library_600x900.jpg` / `library_hero.jpg`), Steam Store search matching for non-Steam titles, and optional SteamGridDB v2 fallback, cached locally in `%APPDATA%\OLauncher\artwork\`.
- **Game Intel (`?`) inspector**: Small `?` button on cards, rows, Spotlight, Immersive mode, and the Detail drawer opens live Steam current player counts, cleaned Minimum & Recommended PC specs, an Adjusted-for-Your-PC fit estimate probed from your real GPU/CPU/RAM/OS and install drive free space, genres, dev/publisher, release date, Metacritic score, and achievements preview.
- **Profile, Levels, 323+ Achievements, Evolving Badges & Unlocks**: Tracks total playtime hours, daily check-in streaks, XP earned from launching/playing games, daily opens, scans, curation, cleanups, art backfills, and customization. Features 323 built-in achievements, 10 evolving badges (`Bronze` -> `Silver` -> `Gold` -> `Platinum` -> `Obsidian`), cross-launcher achievement combining (Steam Web API + local schema detection, plus honest GOG/Epic/Xbox/RetroArch status), and locked unlockables (12 themes, 8 fonts, 3 shaders, 3 particle styles, 3 cursors, and profile titles).
- **Revo-style Game Cleanup**: Safe leftover scanner across install folders, `%APPDATA%`, `%LOCALAPPDATA%`, `LocalLow`, `Saved Games`, `Documents\My Games`, `ProgramData`, `%TEMP%`, OLauncher artwork cache, and `Uninstall` registry keys. Defaults to Recycle Bin (`SHFileOperationW`), supports optional official uninstaller launch first, strictly protects OS/drive/user/container roots, and requires explicit user confirmation.
- **Customization Studio & General Settings**: 6 core + 12 unlockable themes, 10 Windows fonts (unlockable), custom color pickers, layout sliders, 9 WGSL shader modes, 9 CPU particle styles, 9 custom animated cursor shapes, startup view, Start with Windows toggle, offline drive visibility, low-motion idle mode, library JSON backup/restore, and scan health summary.
- **Immersive Big Picture Mode (`F11`)**: Fullscreen hero-tinted cover carousel with smooth spring scrolling, mouse-wheel glide, local clock, quick menu overlay, and XInput controller support (`gilrs`).
- **Flat UI procedural audio**: Minimal, matte, dry micro-clicks and tactile cues across 4 profiles (`Flat UI`, `Soft Matte`, `Tactile Key`, `Crisp Minimal`) and 17 distinct sound cues (including Toggle, Filter, Modal Open/Close, Achievement, Level Up, Scan Complete, Error, Cleanup, and Streak) via `rodio`.

## Install and Automatic Updates

Download the latest `OLauncher-Setup-v*.exe` from [GitHub Releases](https://github.com/dryram3n/OLauncher/releases).

- **Per-user install**: installs to `%LOCALAPPDATA%\Programs\OLauncher\olauncher.exe` with no admin rights or UAC prompt. Choose a custom folder in the installer if you prefer; OLauncher records it under `HKCU\Software\OLauncher\InstallPath`.
- **Automatic checks**: installed builds check GitHub Releases on startup at most once every 24 hours (toggle under Customize > General > Updates & Version). Manual **Check for Updates** is always available there.
- **Background download and verify**: updates download to `%LOCALAPPDATA%\OLauncher\updates`, are checked against the release SHA-256 digest / `SHA256SUMS.txt`, and prompt **Install & Restart** when ready.
- **Safe swap and rollback**: on restart a small helper waits for OLauncher to exit, verifies the staged executable again, keeps the previous build as `olauncher.exe.bak`, swaps in the new build, and relaunches. Details are logged to `%LOCALAPPDATA%\OLauncher\updates\update.log`.
- **Portable zip**: still available on every release as `OLauncher-v*-win64.zip`. Portable builds check for updates and download the new `olauncher.exe` to the updates folder for manual replacement.

Release notes shown in the in-app update popup come from the GitHub Release body. Add a curated `release-notes/vX.Y.Z.md` file to control them exactly; otherwise the workflow generates clean bullet notes from commits since the previous tag.

Releases are built and published automatically by `.github/workflows/release.yml` when a `v*` tag matching `Cargo.toml` is pushed:

```powershell
# Bump version in Cargo.toml, refresh Cargo.lock, commit, then tag:
cargo check
git commit -am "Release v0.1.1"
git tag v0.1.1
git push origin main v0.1.1
```

## Build and Run

```powershell
cargo build --release
.\target\release\olauncher.exe
```

Run tests:

```powershell
cargo test
```

## CLI Flags

- `--scan-json`: Run a headless multi-drive scan and print detected drives and games as JSON.
- `--immersive`: Launch straight into Immersive Big Picture Mode.
- `--profile`: Launch straight into Profile & Progression.
- `--settings`: Launch straight into the Customization Studio.

## Keyboard and Controller Shortcuts

| Action | Keyboard | Controller |
| --- | --- | --- |
| Toggle Immersive Mode | `F11` | Select / View |
| Command Palette | `Ctrl+K` | `Y` / North |
| Rescan All Drives | `Ctrl+R` | Quick Menu |
| Customization Studio | `Ctrl+,` | Quick Menu |
| Navigate Carousel | `Left` / `Right` / Wheel | D-pad / Left Stick |
| Launch Focused Game | `Enter` | `A` / South |
| Favorite Focused Game | `F` | `X` / West |
| Cycle Filter Tab | Click pills | `LB` / `RB` |
| Quick Menu (Immersive) | `Tab` | Start / Menu |
| Back / Exit Overlay | `Esc` | `B` / East |

## Data Location

Configuration, unified library state, progression profile, cached game intel, custom themes, and artwork are stored atomically in `%APPDATA%\OLauncher\`:

- `config.json`: GPU backend, font, theme, effects, cursor, audio, scanner, API keys, startup settings
- `library.json`: Unified game entries, tags, favorites, playtime, custom paths
- `profile.json`: XP, levels, daily streak, 323 built-in achievements, evolving badges, combined launcher achievements
- `game_info_cache.json`: Cached Steam Store metadata, specs, and live player snapshots
- `themes\*.json`: Saved user theme presets
- `artwork\`: Cached extracted `.exe` icons, backfilled art, and optional SteamGridDB art

Downloaded update staging files and logs live in `%LOCALAPPDATA%\OLauncher\updates\`.
