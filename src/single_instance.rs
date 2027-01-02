//! Single-instance guard for the OLauncher GUI.
//!
//! The first GUI process owns a per-session named mutex. Any later launch finds the first
//! instance's hidden tray window, asks it to show itself (or enter Immersive mode), and exits.
//! This makes "close to tray, then click the Start menu shortcut again" restore the existing
//! window instead of spawning a second copy.

pub enum Instance {
    /// This process is the primary instance. Keep the guard alive for the process lifetime.
    Primary(#[allow(dead_code)] Guard),
    /// An existing instance was woken; this process should exit.
    Forwarded,
}

pub struct Guard {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Drop for Guard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.handle) };
        }
    }
}

#[cfg(windows)]
pub fn acquire(immersive: bool) -> Instance {
    use crate::tray::{TRAY_WINDOW_CLASS, WM_WAKE_IMMERSIVE, WM_WAKE_SHOW};
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, PostMessageW,
    };

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    // `Local\` scopes the mutex to the current logon session (correct for fast user switching
    // and multiple Remote Desktop sessions).
    let name = wide("Local\\OLauncher.Gui.SingleInstance");
    let (handle, already_running) = unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        let err = GetLastError();
        let exists = (!h.is_null() && err == ERROR_ALREADY_EXISTS)
            || (h.is_null() && err == ERROR_ACCESS_DENIED);
        (h, exists)
    };

    if !already_running {
        return Instance::Primary(Guard { handle });
    }

    // The first instance may still be starting up; wait for its tray window to appear.
    let class = wide(TRAY_WINDOW_CLASS);
    for _ in 0..60 {
        let hwnd = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        if !hwnd.is_null() {
            let posted = unsafe {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                // We were just launched by the user, so we hold foreground rights; hand them
                // to the first instance so its window can actually come to the front.
                if pid != 0 {
                    AllowSetForegroundWindow(pid);
                }
                let msg = if immersive {
                    WM_WAKE_IMMERSIVE
                } else {
                    WM_WAKE_SHOW
                };
                PostMessageW(hwnd, msg, 0, 0) != 0
            };
            if posted {
                if !handle.is_null() {
                    unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) };
                }
                return Instance::Forwarded;
            }
            // Existing instance may be closing right now; re-attempt mutex ownership briefly.
            let retry_h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
            if !retry_h.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
                if !handle.is_null() {
                    unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) };
                }
                return Instance::Primary(Guard { handle: retry_h });
            }
            if !retry_h.is_null() {
                unsafe { windows_sys::Win32::Foundation::CloseHandle(retry_h) };
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    // The mutex is held but no tray window ever appeared (hung or half-dead instance).
    // Run normally rather than silently doing nothing.
    Instance::Primary(Guard { handle })
}

#[cfg(not(windows))]
pub fn acquire(_immersive: bool) -> Instance {
    Instance::Primary(Guard {})
}
