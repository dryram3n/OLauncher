<p align="center">
  <a href="https://github.com/dryram3n/OLauncher/releases/latest">
    <img src="assets/banner.png" alt="OLauncher banner" width="100%" />
  </a>
</p>

<p align="center">
  <a href="https://github.com/dryram3n/OLauncher/releases/latest"><img src="assets/links/download.png" alt="Download" height="36" /></a>&nbsp;
  <a href="#what-it-does"><img src="assets/links/features.png" alt="Features" height="36" /></a>&nbsp;
  <a href="#install-and-updates"><img src="assets/links/install.png" alt="Install" height="36" /></a>&nbsp;
  <a href="#shortcuts"><img src="assets/links/shortcuts.png" alt="Shortcuts" height="36" /></a>&nbsp;
  <a href="https://github.com/dryram3n/OLauncher/issues/new"><img src="assets/links/issues.png" alt="Report Bug" height="36" /></a>
</p>

<p align="center">
  <a href="https://github.com/dryram3n/OLauncher/releases/latest"><img src="https://img.shields.io/github/v/release/dryram3n/OLauncher?style=flat-square&label=Release&labelColor=141821&color=253042" alt="Latest release" /></a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-253042?style=flat-square&labelColor=141821" alt="Windows 10/11" />
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-2024-253042?style=flat-square&logo=rust&logoColor=E5AE7C&labelColor=141821" alt="Rust 2024" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-253042?style=flat-square&labelColor=141821" alt="MIT License" /></a>
</p>

<p align="center">
  A lightweight Windows game launcher built in Rust (<code>eframe</code>/<code>egui</code> + <code>wgpu</code>).<br />
  It scans your drives, pulls games from the launchers and emulators you already use, and stays out of the way.
</p>

---

## What it does

- **Finds games across every drive**: Scans fixed and removable drives for Steam, Epic Games (including `.egstore`, Heroic, and Legendary), GOG Galaxy, Ubisoft Connect, EA App / Origin, Battle.net, Riot Games, Xbox / Microsoft Store, itch.io, Amazon Games, Minecraft / Prism Launcher, HoYoPlay, standalone installs, and common emulators (RetroArch, Dolphin, PCSX2, RPCS3, DuckStation, PPSSPP, Cemu, Switch, 3DS, Xenia, mGBA, melonDS, ScummVM).
- **Fills in missing art**: Pulls covers and hero banners from Steam's public CDN (plus an optional SteamGridDB v2 key) and caches them locally in `%APPDATA%\OLauncher\artwork\`.
- **Quick game info (`?`)**: Hit the `?` button on a game card, row, or drawer to see live Steam player counts, minimum and recommended specs checked against your actual PC and free drive space, genres, developer/publisher, release date, Metacritic score, and achievements.
- **Leftover cleanup**: A Revo-style uninstall helper that scans install folders, `AppData`, `Saved Games`, `My Games`, `ProgramData`, temp folders, artwork cache, and uninstall registry keys. You can run the official uninstaller first, deletions go to the Recycle Bin by default, system folders are protected, and nothing is deleted without asking.
- **Big Picture mode (`F11`)**: Fullscreen cover carousel with smooth scrolling, a clock, quick menu overlay, and XInput controller support.
- **Customization & GPU settings**: Choose between Auto, DirectX 12, or Vulkan under `Customize > General`. Includes 6 built-in themes plus unlockables, 10 Windows fonts, custom colors, layout sliders, 9 background shaders, 9 particle effects, 9 cursor shapes, 4 subtle UI sound profiles, Drive Radar, Start with Windows, and JSON library backups.
- **Optional profile & progression**: Tracks playtime, streaks, XP, levels, 323 built-in achievements, and 10 evolving badges (Bronze through Obsidian) that unlock extra themes, fonts, shaders, particles, cursors, and titles. Also reads Steam Web API / local achievement schemas and tracks status for GOG, Epic, Xbox, and RetroArch.

## Install and updates

Grab the latest `OLauncher-Setup-v*.exe` from [GitHub Releases](https://github.com/dryram3n/OLauncher/releases/latest).

- **No admin needed**: Installs per-user to `%LOCALAPPDATA%\Programs\OLauncher\olauncher.exe` (or any folder you pick) with no UAC prompt. The path is saved under `HKCU\Software\OLauncher\InstallPath`.
- **Installer options**: Pick the install folder, choose whether to create Desktop and Start Menu shortcuts, start OLauncher with Windows, and launch it when setup finishes.
- **Already installed?** Running setup again detects the existing copy and offers **Update** when a newer version is available, **Repair** to reinstall the same version, or **Uninstall**. Updates and repairs keep your library, settings, themes, and artwork, and copies made with the older classic installer are taken over cleanly with no duplicate Apps entry. If the installed version is newer than the setup you launched, setup won't downgrade it.
- **Uninstall**: Use Windows Settings > Apps > OLauncher > Uninstall, or run `olauncher.exe --uninstall`. Setup asks before deleting `%APPDATA%\OLauncher`; by default your settings and library are kept.
- **Auto-update**: Installed copies check GitHub Releases at most once every 24 hours on startup (you can toggle this or check manually in `Customize > General > Updates & Version`). Updates download to `%LOCALAPPDATA%\OLauncher\updates`, verify against `SHA256SUMS.txt`, and wait until you click **Install & Restart**.
- **Safe swap**: On restart, a helper waits for OLauncher to close, re-verifies the binary, keeps the old build as `olauncher.exe.bak`, swaps in the new one, and relaunches. Logs go to `%LOCALAPPDATA%\OLauncher\updates\update.log`.
- **Portable zip**: Every release also ships `OLauncher-v*-win64.zip`. Portable builds still check for updates and save the new `olauncher.exe` in the updates folder for you to swap manually.

Patch notes in the update popup come straight from the GitHub Release body.

## CLI flags

- `--scan-json`: Run a headless drive scan and print detected drives and games as JSON.
- `--immersive`: Open straight into Big Picture mode.
- `--profile`: Open straight into the Profile screen.
- `--settings`: Open straight into settings.
- `--uninstall [--silent] [--purge]`: Open the OLauncher uninstaller (`--silent` runs headless, `--purge` also deletes `%APPDATA%\OLauncher`).
- `olauncher-setup.exe --silent [--dir <folder>] [--no-desktop] [--no-start-menu] [--startup] [--launch]`: Run setup headless (installs, or updates/repairs an existing copy).
- `olauncher-setup.exe --silent --uninstall [--purge] [--dir <folder>]`: Run the setup uninstaller headless.

## Shortcuts

| Action | Keyboard | Controller |
| --- | --- | --- |
| Toggle Big Picture mode | `F11` | Select / View |
| Command palette | `Ctrl+K` | `Y` / North |
| Rescan drives | `Ctrl+R` | Quick Menu |
| Open settings | `Ctrl+,` | Quick Menu |
| Move in carousel | `Left` / `Right` / Wheel | D-pad / Left Stick |
| Launch game | `Enter` | `A` / South |
| Favorite game | `F` | `X` / West |
| Switch filter tab | Click | `LB` / `RB` |
| Quick menu (Big Picture) | `Tab` | Start / Menu |
| Back / close overlay | `Esc` | `B` / East |

## Data folder

Everything OLauncher saves locally lives in `%APPDATA%\OLauncher\`:

- `config.json`: GPU backend, theme, font, effects, cursor, audio, scanner, API keys, startup options
- `library.json`: Games, tags, favorites, playtime, custom paths
- `profile.json`: XP, level, streak, achievements, badges
- `game_info_cache.json`: Cached Steam metadata, specs, and player counts
- `themes\*.json`: Saved custom themes
- `artwork\`: Extracted `.exe` icons and cached covers/banners

Staged updates and update logs live in `%LOCALAPPDATA%\OLauncher\updates\`.
