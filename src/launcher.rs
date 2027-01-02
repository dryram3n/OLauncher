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
    pub install_dir: Option<String>,
    pub exe_name: Option<String>,
    pub last_pid_poll: Instant,
    pub latched_pid: bool,
    pub boosted_power: bool,
    pub companion_child: Option<Child>,
}

fn game_exe_hint(game: &GameEntry) -> Option<String> {
    game.exe_path.as_deref().and_then(|p| {
        Path::new(p)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
    })
}

#[cfg(windows)]
pub fn is_process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    const STILL_ACTIVE: u32 = 259;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == STILL_ACTIVE
    }
}

#[cfg(not(windows))]
pub fn is_process_alive(_pid: u32) -> bool {
    false
}

/// Find a running game process matching `install_dir` (preferred) or `exe_name`, skipping
/// known launcher clients and OLauncher itself. Used to latch onto URI / Store game launches.
#[cfg(windows)]
pub fn find_running_game_pid(install_dir: Option<&str>, exe_name: Option<&str>) -> Option<u32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::K32EnumProcesses;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    const EXCLUDED_EXES: &[&str] = &[
        "olauncher.exe",
        "olauncher-setup.exe",
        "explorer.exe",
        "steam.exe",
        "steamwebhelper.exe",
        "steamservice.exe",
        "epicgameslauncher.exe",
        "epicwebhelper.exe",
        "galaxyclient.exe",
        "upc.exe",
        "eadesktop.exe",
        "origin.exe",
        "battle.net.exe",
        "riotclientservices.exe",
        "riotclientux.exe",
        "crashhandler.exe",
        "crashreporter.exe",
        "unitycrashhandler64.exe",
        "easyanticheat_launcher.exe",
        "beclient.exe",
    ];

    let norm_dir = install_dir
        .map(|d| {
            d.trim()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase()
        })
        .filter(|d| d.len() >= 4);
    let norm_exe = exe_name
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty() && !EXCLUDED_EXES.contains(&e.as_str()));

    if norm_dir.is_none() && norm_exe.is_none() {
        return None;
    }

    let self_pid = std::process::id();
    let mut pids = vec![0u32; 2048];
    let mut bytes_returned: u32 = 0;
    let ok = unsafe {
        K32EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * std::mem::size_of::<u32>()) as u32,
            &mut bytes_returned,
        )
    };
    if ok == 0 {
        return None;
    }
    let count = (bytes_returned as usize / std::mem::size_of::<u32>()).min(pids.len());
    let mut exe_match: Option<u32> = None;
    let mut buf = [0u16; 1024];

    for &pid in &pids[..count] {
        if pid == 0 || pid == self_pid {
            continue;
        }
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h.is_null() {
            continue;
        }
        let mut len = buf.len() as u32;
        let qok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) };
        unsafe { CloseHandle(h) };
        if qok == 0 || len == 0 {
            continue;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize])
            .replace('/', "\\")
            .to_ascii_lowercase();
        let fname = Path::new(&full)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if fname.is_empty() || EXCLUDED_EXES.contains(&fname) {
            continue;
        }
        if let Some(ref dir) = norm_dir
            && (full.starts_with(&format!("{dir}\\")) || full == *dir)
        {
            return Some(pid);
        }
        if exe_match.is_none()
            && let Some(ref target_exe) = norm_exe
            && fname == target_exe
        {
            exe_match = Some(pid);
        }
    }
    exe_match
}

#[cfg(not(windows))]
pub fn find_running_game_pid(_install_dir: Option<&str>, _exe_name: Option<&str>) -> Option<u32> {
    None
}

pub fn powershell_exe() -> PathBuf {
    let root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("WINDIR"))
        .unwrap_or_else(|_| r"C:\Windows".to_string());
    let candidate = PathBuf::from(root)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    if candidate.is_file() {
        candidate
    } else {
        PathBuf::from("powershell.exe")
    }
}

pub fn explorer_exe() -> PathBuf {
    let root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("WINDIR"))
        .unwrap_or_else(|_| r"C:\Windows".to_string());
    let candidate = PathBuf::from(root).join("explorer.exe");
    if candidate.is_file() {
        candidate
    } else {
        PathBuf::from("explorer.exe")
    }
}

pub fn split_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut had_token = false;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' if chars.peek() == Some(&'"') => {
                chars.next();
                current.push('"');
                had_token = true;
            }
            '"' => {
                in_quotes = !in_quotes;
                had_token = true;
            }
            ' ' | '\t' | '\r' | '\n' if !in_quotes => {
                if had_token {
                    args.push(std::mem::take(&mut current));
                    had_token = false;
                }
            }
            _ => {
                current.push(ch);
                had_token = true;
            }
        }
    }
    if had_token {
        args.push(current);
    }
    args
}

pub fn is_allowed_uri(uri: &str) -> bool {
    if uri.is_empty()
        || uri != uri.trim()
        || uri.chars().any(|c| c.is_control())
    {
        return false;
    }
    let Some((scheme, rest)) = uri.split_once("://") else {
        return false;
    };
    if rest.trim().is_empty() {
        return false;
    }
    let s = scheme.to_ascii_lowercase();
    !s.is_empty() && ALLOWED_URI_SCHEMES.contains(&s.as_str())
}

pub fn validate_aumid(aumid: &str) -> Result<&str, String> {
    let trimmed = aumid.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '!' | '{' | '}'))
    {
        return Err("Invalid Store app identifier.".to_string());
    }
    Ok(trimmed)
}

/// Proper Win32 `CommandLineToArgvW` quoting: doubles backslash runs before `"` and trailing `\`.
pub fn quote_windows_arg(arg: &str) -> String {
    let cleaned: String = arg
        .chars()
        .filter(|c| !matches!(c, '\0' | '\r' | '\n'))
        .collect();
    if cleaned.is_empty() {
        return "\"\"".to_string();
    }
    if !cleaned.chars().any(|c| matches!(c, ' ' | '\t' | '"')) {
        return cleaned;
    }
    let mut out = String::with_capacity(cleaned.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in cleaned.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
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

pub fn resolve_effective_cwd(override_cwd: Option<&str>, action_cwd: Option<&str>, exe_path: &str) -> Option<PathBuf> {
    override_cwd
        .or(action_cwd)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
        .or_else(|| {
            Path::new(exe_path)
                .parent()
                .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
                .map(Path::to_path_buf)
        })
}

pub fn launch_game(game: &GameEntry) -> Result<ActiveProcess, String> {
    let extra_args = split_args(&game.custom_args);
    let override_cwd = (!game.custom_cwd.trim().is_empty()).then(|| game.custom_cwd.trim());

    // Honor active launch variant globally (Library cards, Spotlight, Immersive, Roulette, Palette, Tray)
    if let Some(idx) = game.active_variant
        && let Some(v) = game.launch_variants.get(idx)
        && !v.exe_path.trim().is_empty()
    {
        return launch_variant_entry(game, &v.exe_path, &v.args, &v.cwd);
    }

    match &game.launch {
        LaunchAction::Executable { path, args, cwd } => {
            if !Path::new(path).is_file() {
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
                    install_dir: game.install_dir.clone(),
                    exe_name: game_exe_hint(game),
                    last_pid_poll: Instant::now(),
                    latched_pid: false,
                    boosted_power: false,
                    companion_child: None,
                });
            }
            let mut cmd = Command::new(path);
            cmd.args(args);
            cmd.args(&extra_args);
            if let Some(dir) = resolve_effective_cwd(override_cwd, cwd.as_deref(), path) {
                cmd.current_dir(dir);
            }
            crate::orchestrator::apply_env_vars(&mut cmd, &game.launch_profile.env_vars);
            let child = cmd
                .spawn()
                .map_err(|e| format!("Failed launching '{}': {e}", game.title))?;
            let _ = crate::orchestrator::apply_child_priority(
                &child,
                game.launch_profile.process_priority,
            );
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
                install_dir: game.install_dir.clone(),
                exe_name: game_exe_hint(game),
                last_pid_poll: Instant::now(),
                latched_pid: false,
                boosted_power: false,
                companion_child: None,
            })
        }
        LaunchAction::EmulatorRom {
            emulator_exe,
            args,
            cwd,
            ..
        } => {
            if !Path::new(emulator_exe).is_file() {
                return Err(format!("Emulator not found: {emulator_exe}"));
            }
            let mut cmd = Command::new(emulator_exe);
            cmd.args(args);
            cmd.args(&extra_args);
            if let Some(dir) = resolve_effective_cwd(override_cwd, cwd.as_deref(), emulator_exe) {
                cmd.current_dir(dir);
            }
            crate::orchestrator::apply_env_vars(&mut cmd, &game.launch_profile.env_vars);
            let child = cmd
                .spawn()
                .map_err(|e| format!("Failed launching emulator for '{}': {e}", game.title))?;
            let _ = crate::orchestrator::apply_child_priority(
                &child,
                game.launch_profile.process_priority,
            );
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
                install_dir: game.install_dir.clone(),
                exe_name: Path::new(emulator_exe)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string()),
                last_pid_poll: Instant::now(),
                latched_pid: false,
                boosted_power: false,
                companion_child: None,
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
                install_dir: game.install_dir.clone(),
                exe_name: game_exe_hint(game),
                last_pid_poll: Instant::now(),
                latched_pid: false,
                boosted_power: false,
                companion_child: None,
            })
        }
        LaunchAction::ShellApp { aumid } => {
            let safe_aumid = validate_aumid(aumid)?;
            let target = format!("shell:AppsFolder\\{safe_aumid}");
            Command::new(explorer_exe())
                .arg(&target)
                .spawn()
                .map_err(|e| format!("Failed launching Store app '{safe_aumid}': {e}"))?;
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
                install_dir: game.install_dir.clone(),
                exe_name: game_exe_hint(game),
                last_pid_poll: Instant::now(),
                latched_pid: false,
                boosted_power: false,
                companion_child: None,
            })
        }
    }
}

pub fn launch_variant_entry(
    game: &GameEntry,
    exe_path: &str,
    variant_args: &str,
    variant_cwd: &str,
) -> Result<ActiveProcess, String> {
    if !Path::new(exe_path).is_file() {
        return Err(format!("Variant executable not found: {exe_path}"));
    }
    let mut cmd = Command::new(exe_path);
    cmd.args(split_args(variant_args));
    cmd.args(split_args(&game.custom_args));
    let override_cwd = (!variant_cwd.trim().is_empty())
        .then_some(variant_cwd.trim())
        .or_else(|| (!game.custom_cwd.trim().is_empty()).then_some(game.custom_cwd.trim()));
    if let Some(dir) = resolve_effective_cwd(override_cwd, None, exe_path) {
        cmd.current_dir(dir);
    }
    crate::orchestrator::apply_env_vars(&mut cmd, &game.launch_profile.env_vars);
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed launching variant for '{}': {e}", game.title))?;
    let _ = crate::orchestrator::apply_child_priority(
        &child,
        game.launch_profile.process_priority,
    );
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
        install_dir: game.install_dir.clone(),
        exe_name: Path::new(exe_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string()),
        last_pid_poll: Instant::now(),
        latched_pid: false,
        boosted_power: false,
        companion_child: None,
    })
}

pub fn open_install_folder(game: &GameEntry) -> Result<(), String> {
    let Some(folder) = game.primary_folder() else {
        return Err("No install folder recorded for this game.".to_string());
    };
    if !folder.is_dir() {
        return Err(format!("Folder does not exist: {}", folder.display()));
    }
    open::that(&folder).map_err(|e| format!("Failed opening folder: {e}"))
}

#[cfg(windows)]
fn resolve_desktop_dir() -> Result<PathBuf, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath};

    unsafe {
        let mut raw_ptr: *mut u16 = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_Desktop, 0, std::ptr::null_mut(), &mut raw_ptr);
        let path_opt = if hr >= 0 && !raw_ptr.is_null() {
            let mut len = 0usize;
            while *raw_ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(raw_ptr, len);
            Some(PathBuf::from(OsString::from_wide(slice)))
        } else {
            None
        };
        if !raw_ptr.is_null() {
            CoTaskMemFree(raw_ptr as *const _);
        }
        if let Some(path) = path_opt
            && path.is_dir()
        {
            return Ok(path);
        }
    }
    let home = std::env::var("USERPROFILE").map_err(|_| "USERPROFILE not set".to_string())?;
    Ok(PathBuf::from(home).join("Desktop"))
}

#[cfg(not(windows))]
fn resolve_desktop_dir() -> Result<PathBuf, String> {
    Err("Desktop shortcuts are only supported on Windows.".to_string())
}

pub fn sanitize_shortcut_name(title: &str) -> String {
    let raw = sanitize_filename(title);
    let spaced = raw.replace('_', " ");
    let trimmed = spaced.trim().trim_end_matches(['.', ' ']).to_string();
    if trimmed.is_empty() {
        return "OLauncher Game".to_string();
    }
    let upper = trimmed.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or(&upper);
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if RESERVED.contains(&stem) {
        format!("_{trimmed}")
    } else {
        trimmed
    }
}

pub fn create_desktop_shortcut(game: &GameEntry) -> Result<String, String> {
    let desktop = resolve_desktop_dir()?;
    let safe_name = sanitize_shortcut_name(&game.title);
    let lnk_path = desktop.join(format!("{safe_name}.lnk"));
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
                explorer_exe().to_string_lossy().to_string(),
                quote_windows_arg(uri),
                String::new(),
                game.exe_path.clone().unwrap_or_default(),
            )
        }
        LaunchAction::ShellApp { aumid } => {
            let safe_aumid = validate_aumid(aumid)?;
            (
                explorer_exe().to_string_lossy().to_string(),
                quote_windows_arg(&format!("shell:AppsFolder\\{safe_aumid}")),
                String::new(),
                game.exe_path.clone().unwrap_or_default(),
            )
        }
    };

    let icon_loc = if icon.is_empty() {
        String::new()
    } else if icon.contains(',') {
        icon
    } else {
        format!("{icon},0")
    };

    // Pass every dynamic value via environment variables (zero PowerShell string interpolation)
    let script = "\
$ErrorActionPreference = 'Stop'; \
$ws = New-Object -ComObject WScript.Shell; \
$sc = $ws.CreateShortcut($env:OL_LNK_PATH); \
$sc.TargetPath = $env:OL_TARGET; \
$sc.Arguments = $env:OL_ARGS; \
if ($env:OL_CWD -ne '') { $sc.WorkingDirectory = $env:OL_CWD }; \
if ($env:OL_ICON -ne '') { $sc.IconLocation = $env:OL_ICON }; \
$sc.Save()";

    let mut cmd = Command::new(powershell_exe());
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
    .env("OL_ICON", &icon_loc)
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let status = cmd
        .status()
        .map_err(|e| format!("Failed creating shortcut: {e}"))?;
    if status.success() && lnk_path.is_file() {
        Ok(lnk_path.to_string_lossy().to_string())
    } else {
        Err("PowerShell shortcut creation returned error.".to_string())
    }
}
