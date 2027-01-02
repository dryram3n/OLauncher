//! Per-game Launch Orchestrator with safe env var filtering, process priority on spawned
//! Child handles, crash-safe ref-counted Windows power plan switching, and companion apps.

use crate::storage::{read_json, write_json_atomic};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

const BLOCKED_ENV_KEYS: &[&str] = &[
    "COMSPEC",
    "SYSTEMROOT",
    "WINDIR",
    "PATHEXT",
    "PATH",
    "SYSTEMDRIVE",
    "PROGRAMDATA",
    "PROGRAMFILES",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProcessPriority {
    #[default]
    Normal,
    AboveNormal,
    High,
}

impl ProcessPriority {
    pub const ALL: &'static [ProcessPriority] = &[
        ProcessPriority::Normal,
        ProcessPriority::AboveNormal,
        ProcessPriority::High,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ProcessPriority::Normal => "Normal",
            ProcessPriority::AboveNormal => "Above Normal",
            ProcessPriority::High => "High",
        }
    }

    #[cfg(windows)]
    pub fn win32_flag(self) -> u32 {
        match self {
            ProcessPriority::Normal => 0x0000_0020,
            ProcessPriority::AboveNormal => 0x0000_8000,
            ProcessPriority::High => 0x0000_0080,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LaunchProfile {
    pub env_vars: Vec<(String, String)>,
    pub process_priority: ProcessPriority,
    pub high_perf_power_plan: bool,
    pub pre_launch_exe: String,
    pub pre_launch_args: String,
    pub post_exit_exe: String,
    pub post_exit_args: String,
    pub kill_companion_on_exit: bool,
    pub allow_unc_companion: bool,
}

impl LaunchProfile {
    pub fn is_default(&self) -> bool {
        self.env_vars.is_empty()
            && self.process_priority == ProcessPriority::Normal
            && !self.high_perf_power_plan
            && self.pre_launch_exe.trim().is_empty()
            && self.post_exit_exe.trim().is_empty()
    }

    pub fn preset_competitive() -> Self {
        Self {
            process_priority: ProcessPriority::High,
            high_perf_power_plan: true,
            ..Default::default()
        }
    }

    pub fn preset_balanced() -> Self {
        Self {
            process_priority: ProcessPriority::AboveNormal,
            high_perf_power_plan: false,
            ..Default::default()
        }
    }

    pub fn preset_silent() -> Self {
        Self::default()
    }
}

pub fn is_blocked_env_key(key: &str) -> bool {
    let up = key.trim().to_ascii_uppercase();
    up.is_empty() || up.contains('=') || up.contains('\0') || BLOCKED_ENV_KEYS.contains(&up.as_str())
}

pub fn validate_companion_exe(raw: &str, allow_unc: bool) -> Result<PathBuf, String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Companion executable path is empty.".to_string());
    }
    if trimmed.starts_with(r"\\") && !allow_unc {
        return Err("UNC network companion paths are blocked unless explicitly confirmed.".to_string());
    }
    let p = PathBuf::from(trimmed);
    if !p.is_file() {
        return Err(format!("Companion executable not found: {}", p.display()));
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext != "exe" {
        return Err("Companion path must point to a .exe file directly (no shell scripts).".to_string());
    }
    Ok(p)
}

pub fn apply_env_vars(cmd: &mut Command, env_vars: &[(String, String)]) -> usize {
    let mut applied = 0usize;
    for (k, v) in env_vars {
        let key = k.trim();
        if !is_blocked_env_key(key) && !v.contains('\0') {
            cmd.env(key, v);
            applied += 1;
        }
    }
    applied
}

#[cfg(windows)]
pub fn apply_child_priority(child: &Child, priority: ProcessPriority) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::SetPriorityClass;
    if priority == ProcessPriority::Normal {
        return Ok(());
    }
    let ok = unsafe { SetPriorityClass(child.as_raw_handle() as _, priority.win32_flag()) };
    if ok != 0 {
        Ok(())
    } else {
        Err("Could not adjust process priority for launched game.".to_string())
    }
}

#[cfg(not(windows))]
pub fn apply_child_priority(_child: &Child, _priority: ProcessPriority) -> Result<(), String> {
    Ok(())
}

pub fn spawn_companion(exe: &str, args: &str, allow_unc: bool) -> Result<Child, String> {
    let path = validate_companion_exe(exe, allow_unc)?;
    let mut cmd = Command::new(&path);
    cmd.args(crate::launcher::split_args(args));
    if let Some(parent) = path.parent() {
        cmd.current_dir(parent);
    }
    cmd.spawn()
        .map_err(|e| format!("Failed launching companion '{}': {e}", path.display()))
}

#[cfg(windows)]
pub fn close_companion_gracefully(child: &mut Child) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
    };
    let pid = child.id();
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        let target = lparam as u32;
        let mut wp = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut wp);
            if wp == target {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        1
    }
    unsafe {
        EnumWindows(Some(cb), pid as LPARAM);
    }
    for _ in 0..10 {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(windows))]
pub fn close_companion_gracefully(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

// ---------------- Crash-safe ref-counted Windows power plan switching ----------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PowerStateFile {
    pub original_guid: Option<[u8; 16]>,
    pub active_count: u32,
}

fn power_state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("power_state.json")
}

// Windows built-in High Performance power scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c
#[cfg(windows)]
const HIGH_PERF_GUID_BYTES: [u8; 16] = [
    0xda, 0x7f, 0x5e, 0x8c, 0xbf, 0xe8, 0x96, 0x4a, 0x9a, 0x85, 0xa6, 0xe2, 0x3a, 0x8c, 0x63, 0x5c,
];

#[cfg(windows)]
fn get_active_power_scheme() -> Option<[u8; 16]> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    type PowerGetActiveSchemeFn = unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut [u8; 16]) -> u32;
    let wide: Vec<u16> = "powrprof.dll\0".encode_utf16().collect();
    unsafe {
        let lib = LoadLibraryW(wide.as_ptr());
        if lib.is_null() {
            return None;
        }
        let proc = GetProcAddress(lib, c"PowerGetActiveScheme".as_ptr().cast())?;
        let f: PowerGetActiveSchemeFn = std::mem::transmute(proc);
        let mut ptr: *mut [u8; 16] = std::ptr::null_mut();
        if f(std::ptr::null_mut(), &mut ptr) == 0 && !ptr.is_null() {
            let g = *ptr;
            CoTaskMemFree(ptr.cast());
            Some(g)
        } else {
            None
        }
    }
}

#[cfg(windows)]
fn set_active_power_scheme(guid: &[u8; 16]) -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    type PowerSetActiveSchemeFn = unsafe extern "system" fn(*mut std::ffi::c_void, *const [u8; 16]) -> u32;
    let wide: Vec<u16> = "powrprof.dll\0".encode_utf16().collect();
    unsafe {
        let lib = LoadLibraryW(wide.as_ptr());
        if lib.is_null() {
            return false;
        }
        let Some(proc) = GetProcAddress(lib, c"PowerSetActiveScheme".as_ptr().cast()) else {
            return false;
        };
        let f: PowerSetActiveSchemeFn = std::mem::transmute(proc);
        f(std::ptr::null_mut(), guid) == 0
    }
}

pub fn enter_boost_power_plan(data_dir: &Path) {
    let mut state: PowerStateFile = read_json(&power_state_path(data_dir)).unwrap_or_default();
    #[cfg(windows)]
    {
        if state.active_count == 0
            && let Some(orig) = get_active_power_scheme()
        {
            state.original_guid = Some(orig);
            let _ = set_active_power_scheme(&HIGH_PERF_GUID_BYTES);
        }
    }
    state.active_count = state.active_count.saturating_add(1);
    let _ = write_json_atomic(&power_state_path(data_dir), &state);
}

pub fn leave_boost_power_plan(data_dir: &Path) {
    let mut state: PowerStateFile = read_json(&power_state_path(data_dir)).unwrap_or_default();
    if state.active_count <= 1 {
        #[cfg(windows)]
        if let Some(orig) = state.original_guid {
            let _ = set_active_power_scheme(&orig);
        }
        state.active_count = 0;
        state.original_guid = None;
    } else {
        state.active_count -= 1;
    }
    let _ = write_json_atomic(&power_state_path(data_dir), &state);
}

/// Call once on launcher startup to restore a power scheme left active by a crash.
pub fn recover_power_plan_on_startup(data_dir: &Path) {
    let path = power_state_path(data_dir);
    let Some(state) = read_json::<PowerStateFile>(&path) else {
        return;
    };
    if state.original_guid.is_some() || state.active_count > 0 {
        #[cfg(windows)]
        if let Some(orig) = state.original_guid {
            let _ = set_active_power_scheme(&orig);
        }
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn orchestrator_blocks_os_env_and_unc_and_roundtrips_power_state() {
        assert!(is_blocked_env_key("PATH"));
        assert!(is_blocked_env_key("comspec"));
        assert!(is_blocked_env_key("SystemRoot"));
        assert!(is_blocked_env_key("WINDIR"));
        assert!(is_blocked_env_key("PATHEXT"));
        assert!(!is_blocked_env_key("DXVK_HUD"));

        assert!(validate_companion_exe(r"\\evil\share\tool.exe", false).is_err());
        assert!(validate_companion_exe(r"C:\Missing\script.bat", false).is_err());
        assert_eq!(
            LaunchProfile::preset_competitive().process_priority,
            ProcessPriority::High
        );

        let td = tempdir().unwrap();
        let st = PowerStateFile {
            original_guid: Some([1u8; 16]),
            active_count: 2,
        };
        write_json_atomic(&power_state_path(td.path()), &st).unwrap();
        let back: PowerStateFile = read_json(&power_state_path(td.path())).unwrap();
        assert_eq!(back.active_count, 2);
        assert_eq!(back.original_guid, Some([1u8; 16]));
    }
}
