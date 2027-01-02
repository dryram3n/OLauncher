# OLauncher Dev Notes

## 2027-01-02 - Deep Audit, UI/UX Split, Blender 3D Assets, Overlay Overhaul, & Goal 5/6 Features

- **Decision (Settings split)**: Separated operational controls (`ActivePage::AppSettings`, `src/ui/app_settings_view.rs`, Gear icon, `Ctrl+,`) from visual customization (`ActivePage::Settings`, `src/ui/settings_view.rs`). Keep Goal 5 controls inside existing views (sidebar, detail drawer, Profile Studio tabs, Drive Radar) with zero extra top-bar pills.
- **Decision (Save Vault integrity)**: Same-second snapshots with identical file counts collided on `snap_{ts}_{count}`. Fixed with a process-local `AtomicU64` sequence (`SNAP_SEQ`) in `src/save_vault.rs`. Restore always verifies all SHA-256 blobs first, takes a pre-restore safety backup, and only then atomically replaces live files.
- **Gotcha (Rust 2024 + eframe 0.38.1)**:
  - `gen` is a reserved keyword in Rust 2024 (renamed in `src/artwork.rs`).
  - Use `egui::Id::unique(...)` instead of deprecated `egui::Id::new(...)`.
  - Use `ctx.egui_wants_keyboard_input()` instead of `ctx.wants_keyboard_input()`.
  - `Mesh::colored_vertex(pos, color)` takes 2 args; rotated UV sprites push `egui::epaint::Vertex { pos, uv, color }`.
  - `panic = "abort"` is enabled in release builds: never use unchecked `.unwrap()`, arbitrary UTF-8 byte slicing, or `Instant::now() - Duration`.
- **Gotcha (Windows Overlay Telemetry)**:
  - Must use `PdhAddEnglishCounterW` (not localized `PdhAddCounterW`) so GPU counters work on non-English Windows installs.
  - Frame Generation rows in PresentMon can report `MsBetweenPresents == NA`; fall back to `MsUntilDisplayed` (`displayed_idx`).
  - Crosshair overlay must stay `enabled: false` by default and live on a separate click-through layered window.
  - Call `GdiFlush()` before direct DIB pixel passes and guard null GDI DCs.
  - `parse_storage_gb` previously matched the first number on a single-line spec string (e.g. RAM size instead of Storage size); always slice from the storage keyword offset.
- **Gotcha (Blender 5.3.1 headless WebP sprites)**:
  - Executable: `C:\Users\dx300\Tools\Blender\blender-5.3.1-windows-x64\blender.exe`.
  - Emissive strengths >= `2.0` blow out to pure white under Cycles Standard view transform; keep emissive strength in `0.45..0.85` and visually inspect every rendered sprite.
  - All 11 embedded sprites total `78,368 bytes` (`76.5 KB`, well under the `500 KB` budget).
- **Gotcha (PowerShell 5.1)**: Use `;` instead of `&&` or `||`, and avoid `2>&1` around `cargo` when warnings trigger `NativeCommandError` wrappers.
- **Where things live**:
  - `src/save_vault.rs`, `src/orchestrator.rs`, `src/smart_collections.rs`, `src/journal.rs`, `src/config_lab.rs` (Goal 5 backends).
  - `src/ui/app_settings_view.rs` (Settings & Updates), `src/ui/settings_view.rs` (Customize Studio).
  - `src/ui/blender_assets.rs`, `src/ui/roulette_view.rs` (3D physics wheel), `src/ui/rewind_view.rs` (Rewind + PNG export).
  - `tools/blender/*.py` (headless Blender generators), `assets/models/` (`.blend`/`.glb`), `assets/roulette/` + `assets/emblems/` (embedded WebP sprites).
  - `docs/AUDIT_NOTES.md` (full audit and feature summary).
- **How to run / test / verify**:
  - `cargo test`
  - `cargo clippy --all-targets`
  - `cargo build --release --bin olauncher`
  - `cargo build --release --bin olauncher-setup`
  - Em/en dash scan: `Select-String -Pattern "[\u2013\u2014]"`
