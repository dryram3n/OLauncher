use crate::models::{GameEntry, LaunchAction, RunningGame};
use crate::storage::{now_epoch, sanitize_filename};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Instant;

const ALLOWED_URI_SCHEMES: &[&str] = &[
    "steam",
    "com.epicgames.launcher",
    "heroic",
    "goggalaxy",
    "uplay",
    "origin2",
    "battlenet",
    "riotclient",
];

pub struct ActiveProcess {
    pub info: RunningGame,
    pub child: Option<Child>,
    pub started_at: Instant,
    pub is_uri_handoff: bool,
}

pub fn split_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in raw.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ' ' | '\t' if !in_quotes => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

pub fn is_allowed_uri(uri: &str) -> bool {
    let Some((scheme, _)) = uri.split_once("://") else {
        return false;
    };
    let s = scheme.trim().to_ascii_lowercase();
    !s.is_empty() && ALLOWED_URI_SCHEMES.contains(&s.as_str())
}

pub fn quote_windows_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    if !arg.chars().any(|c| matches!(c, ' ' | '\t' | '"')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    for ch in arg.chars() {
        if ch == '"' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

pub fn url_encode_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn launch_game(game: &GameEntry) -> Result<ActiveProcess, String> {
    let extra_args = split_args(&game.custom_args);
    let override_cwd = (!game.custom_cwd.trim().is_empty()).then(|| game.custom_cwd.trim());

    match &game.launch {
        LaunchAction::Executable { path, args, cwd } => {
            if !Path::new(path).exists() {
                return Err(format!("Executable not found: {path}"));
            }
            // Handle Windows .lnk shortcut targets cleanly instead of passing them to CreateProcess
            if path.to_ascii_lowercase().ends_with(".lnk") {
                open::that(path)
                    .map_err(|e| format!("Failed opening shortcut '{}': {e}", game.title))?;
                return Ok(ActiveProcess {
                    info: RunningGame {
                        game_id: game.id.clone(),
                        title: game.title.clone(),
                        pid: None,
                        started_epoch: now_epoch(),
                    },
                    child: None,
                    started_at: Instant::now(),
                    is_uri_handoff: true,
                });
            }
            let mut cmd = Command::new(path);
            cmd.args(args);
            cmd.args(&extra_args);
            if let Some(dir) = override_cwd.or(cwd.as_deref()) {
                if Path::new(dir).is_dir() {
                    cmd.current_dir(dir);
                }
            } else if let Some(parent) = Path::new(path).parent() {
                cmd.current_dir(parent);
            }
            let child = cmd
                .spawn()
                .map_err(|e| format!("Failed launching '{}': {e}", game.title))?;
            let pid = child.id();
            Ok(ActiveProcess {
                info: RunningGame {
                    game_id: game.id.clone(),
                    title: game.title.clone(),
                    pid: Some(pid),
                    started_epoch: now_epoch(),
                },
                child: Some(child),
                started_at: Instant::now(),
                is_uri_handoff: false,
            })
        }
        LaunchAction::EmulatorRom {
            emulator_exe,
            args,
            cwd,
            ..
        } => {
            if !Path::new(emulator_exe).exists() {
                return Err(format!("Emulator not found: {emulator_exe}"));
            }
            let mut cmd = Command::new(emulator_exe);
            cmd.args(args);
            cmd.args(&extra_args);
            if let Some(dir) = override_cwd.or(cwd.as_deref())
                && Path::new(dir).is_dir()
            {
                cmd.current_dir(dir);
            }
            let child = cmd
                .spawn()
                .map_err(|e| format!("Failed launching emulator for '{}': {e}", game.title))?;
            let pid = child.id();
            Ok(ActiveProcess {
                info: RunningGame {
                    game_id: game.id.clone(),
                    title: game.title.clone(),
                    pid: Some(pid),
                    started_epoch: now_epoch(),
                },
                child: Some(child),
                started_at: Instant::now(),
                is_uri_handoff: false,
            })
        }
        LaunchAction::Uri { uri } => {
            if uri.is_empty() {
                return Err("Empty launch URI".to_string());
            }
            if !is_allowed_uri(uri) {
                return Err(format!("Blocked unsupported URI scheme: '{uri}'"));
            }
            open::that(uri).map_err(|e| format!("Failed opening URI '{uri}': {e}"))?;
            Ok(ActiveProcess {
                info: RunningGame {
                    game_id: game.id.clone(),
                    title: game.title.clone(),
                    pid: None,
                    started_epoch: now_epoch(),
                },
                child: None,
                started_at: Instant::now(),
                is_uri_handoff: true,
            })
        }
        LaunchAction::ShellApp { aumid } => {
            if aumid.trim().is_empty()
                || aumid.contains('"')
                || aumid.contains(';')
                || aumid.contains('&')
                || aumid.contains('\n')
                || aumid.contains('\r')
            {
                return Err("Invalid Store app identifier.".to_string());
            }
            let target = format!("shell:AppsFolder\\{}", aumid.trim());
            Command::new("explorer.exe")
                .arg(&target)
                .spawn()
                .map_err(|e| format!("Failed launching Store app '{aumid}': {e}"))?;
            Ok(ActiveProcess {
                info: RunningGame {
                    game_id: game.id.clone(),
                    title: game.title.clone(),
                    pid: None,
                    started_epoch: now_epoch(),
                },
                child: None,
                started_at: Instant::now(),
                is_uri_handoff: true,
            })
        }
    }
}

pub fn open_install_folder(game: &GameEntry) -> Result<(), String> {
    let Some(folder) = game.primary_folder() else {
        return Err("No install folder recorded for this game.".to_string());
    };
    if !folder.exists() {
        return Err(format!("Folder does not exist: {}", folder.display()));
    }
    open::that(&folder).map_err(|e| format!("Failed opening folder: {e}"))
}

#[cfg(windows)]
fn resolve_desktop_dir() -> Result<PathBuf, String> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath};

    unsafe {
        let mut raw_ptr: *mut u16 = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_Desktop, 0, std::ptr::null_mut(), &mut raw_ptr);
        if hr == 0 && !raw_ptr.is_null() {
            let mut len = 0usize;
            while *raw_ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(raw_ptr, len);
            let path = PathBuf::from(String::from_utf16_lossy(slice));
            CoTaskMemFree(raw_ptr as *const _);
            if path.is_dir() {
                return Ok(path);
            }
        }
    }
    let home = std::env::var("USERPROFILE").map_err(|_| "USERPROFILE not set".to_string())?;
    Ok(PathBuf::from(home).join("Desktop"))
}

#[cfg(not(windows))]
fn resolve_desktop_dir() -> Result<PathBuf, String> {
    Err("Desktop shortcuts are only supported on Windows.".to_string())
}

pub fn create_desktop_shortcut(game: &GameEntry) -> Result<String, String> {
    let desktop = resolve_desktop_dir()?;
    let safe_name = sanitize_filename(&game.title).replace('_', " ");
    let lnk_path = desktop.join(format!("{}.lnk", safe_name.trim()));
    let extra_args = split_args(&game.custom_args);
    let override_cwd =
        (!game.custom_cwd.trim().is_empty()).then(|| game.custom_cwd.trim().to_string());

    let (target, all_args, cwd, icon) = match &game.launch {
        LaunchAction::Executable { path, args, cwd } => {
            let mut combined = args.clone();
            combined.extend(extra_args);
            (
                path.clone(),
                combined
                    .iter()
                    .map(|a| quote_windows_arg(a))
                    .collect::<Vec<_>>()
                    .join(" "),
                override_cwd.or_else(|| cwd.clone()).unwrap_or_default(),
                path.clone(),
            )
        }
        LaunchAction::EmulatorRom {
            emulator_exe,
            args,
            cwd,
            ..
        } => {
            let mut combined = args.clone();
            combined.extend(extra_args);
            (
                emulator_exe.clone(),
                combined
                    .iter()
                    .map(|a| quote_windows_arg(a))
                    .collect::<Vec<_>>()
                    .join(" "),
                override_cwd.or_else(|| cwd.clone()).unwrap_or_default(),
                emulator_exe.clone(),
            )
        }
        LaunchAction::Uri { uri } => {
            if !is_allowed_uri(uri) {
                return Err(format!("Blocked unsupported URI scheme: '{uri}'"));
            }
            (
                "explorer.exe".to_string(),
                quote_windows_arg(uri),
                String::new(),
                game.exe_path.clone().unwrap_or_default(),
            )
        }
        LaunchAction::ShellApp { aumid } => (
            "explorer.exe".to_string(),
            quote_windows_arg(&format!("shell:AppsFolder\\{}", aumid.trim())),
            String::new(),
            game.exe_path.clone().unwrap_or_default(),
        ),
    };

    // Pass every dynamic value via environment variables (zero PowerShell string interpolation,
    // immune to ASCII and Unicode curly-quote breakout injection!) and suppress console flash.
    let script = "\
$ws = New-Object -ComObject WScript.Shell; \
$sc = $ws.CreateShortcut($env:OL_LNK_PATH); \
$sc.TargetPath = $env:OL_TARGET; \
$sc.Arguments = $env:OL_ARGS; \
if ($env:OL_CWD -ne '') { $sc.WorkingDirectory = $env:OL_CWD }; \
if ($env:OL_ICON -ne '') { $sc.IconLocation = $env:OL_ICON }; \
$sc.Save()";

    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        script,
    ])
    .env("OL_LNK_PATH", &lnk_path)
    .env("OL_TARGET", &target)
    .env("OL_ARGS", &all_args)
    .env("OL_CWD", &cwd)
    .env("OL_ICON", &icon);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let status = cmd
        .status()
        .map_err(|e| format!("Failed creating shortcut: {e}"))?;
    if status.success() {
        Ok(lnk_path.to_string_lossy().to_string())
    } else {
        Err("PowerShell shortcut creation returned error.".to_string())
    }
}
