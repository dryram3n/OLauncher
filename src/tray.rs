use crossbeam_channel::{Receiver, Sender, unbounded};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub enum TrayCommand {
    Show,
    Immersive,
    LaunchGame(String),
    Rescan,
    Quit,
}

#[derive(Debug, Clone)]
pub struct TrayQuickGame {
    pub id: String,
    pub title: String,
}

pub struct TrayController {
    pub rx: Receiver<TrayCommand>,
    quick_games: Arc<Mutex<Vec<TrayQuickGame>>>,
    #[cfg(windows)]
    hwnd_raw: Arc<std::sync::atomic::AtomicIsize>,
}

impl TrayController {
    pub fn start(hotkey_enabled: bool, repaint_ctx: Option<eframe::egui::Context>) -> Self {
        let (tx, rx) = unbounded();
        let quick_games = Arc::new(Mutex::new(Vec::new()));
        #[cfg(windows)]
        let hwnd_raw = Arc::new(std::sync::atomic::AtomicIsize::new(0));

        #[cfg(windows)]
        {
            let qg = quick_games.clone();
            let hr = hwnd_raw.clone();
            std::thread::spawn(move || {
                run_win32_tray_loop(tx, qg, hr, hotkey_enabled, repaint_ctx);
            });
        }
        #[cfg(not(windows))]
        {
            let _ = (tx, hotkey_enabled, repaint_ctx);
        }

        Self {
            rx,
            quick_games,
            #[cfg(windows)]
            hwnd_raw,
        }
    }

    pub fn set_quick_games(&self, games: Vec<TrayQuickGame>) {
        if let Ok(mut guard) = self.quick_games.lock() {
            *guard = games.into_iter().take(5).collect();
        }
    }

    pub fn shutdown(&self) {
        #[cfg(windows)]
        {
            use std::sync::atomic::Ordering;
            let h = self.hwnd_raw.load(Ordering::Relaxed);
            if h != 0 {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                        h as windows_sys::Win32::Foundation::HWND,
                        windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                        0,
                        0,
                    );
                }
            }
        }
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Request Windows to trim OLauncher's working set when entering Sleep Mode (hidden/minimized).
pub fn trim_working_set() {
    #[cfg(windows)]
    unsafe {
        let proc = windows_sys::Win32::System::Threading::GetCurrentProcess();
        let _ = windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet(proc);
    }
}

#[cfg(windows)]
mod win32_impl {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
    };
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const WM_TRAY_ICON: u32 = WM_APP + 42;
    const HOTKEY_ID: i32 = 1;
    const VK_G: u32 = 0x47;

    const CMD_SHOW: usize = 1001;
    const CMD_IMMERSIVE: usize = 1002;
    const CMD_RESCAN: usize = 1003;
    const CMD_QUIT: usize = 1004;
    const CMD_GAME_BASE: usize = 2000;

    struct TrayState {
        tx: Sender<TrayCommand>,
        quick_games: Arc<Mutex<Vec<TrayQuickGame>>>,
        repaint_ctx: Option<eframe::egui::Context>,
    }

    fn wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn send_cmd(state: &TrayState, cmd: TrayCommand) {
        let _ = state.tx.send(cmd);
        if let Some(ref ctx) = state.repaint_ctx {
            ctx.request_repaint();
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut TrayState;
        if ptr.is_null() {
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        let state = unsafe { &*ptr };

        match msg {
            WM_HOTKEY => {
                if wparam as i32 == HOTKEY_ID {
                    send_cmd(state, TrayCommand::Show);
                }
                0
            }
            WM_TRAY_ICON => {
                let ev = (lparam & 0xFFFF) as u32;
                if ev == WM_LBUTTONDBLCLK || ev == WM_LBUTTONUP {
                    send_cmd(state, TrayCommand::Show);
                } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                    unsafe { show_context_menu(hwnd, state) };
                }
                0
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                match id {
                    CMD_SHOW => send_cmd(state, TrayCommand::Show),
                    CMD_IMMERSIVE => send_cmd(state, TrayCommand::Immersive),
                    CMD_RESCAN => send_cmd(state, TrayCommand::Rescan),
                    CMD_QUIT => send_cmd(state, TrayCommand::Quit),
                    n if (CMD_GAME_BASE..CMD_GAME_BASE + 16).contains(&n) => {
                        let idx = n - CMD_GAME_BASE;
                        if let Ok(guard) = state.quick_games.lock()
                            && let Some(g) = guard.get(idx)
                        {
                            send_cmd(state, TrayCommand::LaunchGame(g.id.clone()));
                        }
                    }
                    _ => {}
                }
                0
            }
            WM_CLOSE => {
                unsafe { DestroyWindow(hwnd) };
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    unsafe fn show_context_menu(hwnd: HWND, state: &TrayState) {
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return;
        }
        let show_lbl = wide_null("Show OLauncher  (Ctrl+Shift+G)");
        let imm_lbl = wide_null("Open Immersive Mode");
        let rescan_lbl = wide_null("Rescan Library");
        let quit_lbl = wide_null("Quit OLauncher");

        unsafe {
            AppendMenuW(menu, MF_STRING, CMD_SHOW, show_lbl.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_IMMERSIVE, imm_lbl.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        }

        if let Ok(guard) = state.quick_games.lock()
            && !guard.is_empty()
        {
            for (i, g) in guard.iter().take(5).enumerate() {
                let lbl = wide_null(&format!("Play: {}", g.title));
                unsafe {
                    AppendMenuW(menu, MF_STRING, CMD_GAME_BASE + i, lbl.as_ptr());
                }
            }
            unsafe {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            }
        }

        unsafe {
            AppendMenuW(menu, MF_STRING, CMD_RESCAN, rescan_lbl.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_QUIT, quit_lbl.as_ptr());

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                pt.x,
                pt.y,
                0,
                hwnd,
                std::ptr::null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
        }
    }

    pub fn run_win32_tray_loop(
        tx: Sender<TrayCommand>,
        quick_games: Arc<Mutex<Vec<TrayQuickGame>>>,
        hwnd_out: Arc<AtomicIsize>,
        hotkey_enabled: bool,
        repaint_ctx: Option<eframe::egui::Context>,
    ) {
        unsafe {
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name = wide_null("OLauncherTrayHiddenWnd");

            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            hwnd_out.store(hwnd as isize, Ordering::Relaxed);

            let state = Box::new(TrayState {
                tx,
                quick_games,
                repaint_ctx,
            });
            let state_ptr = Box::into_raw(state);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

            // Load embedded app icon (resource ID 1 from winresource) or fallback to standard icon
            #[allow(clippy::manual_dangling_ptr)]
            let hicon = LoadImageW(
                hinstance,
                1usize as *const u16,
                IMAGE_ICON,
                16,
                16,
                LR_DEFAULTCOLOR,
            );
            let final_icon = if !hicon.is_null() {
                hicon
            } else {
                LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
            };

            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY_ICON;
            nid.hIcon = final_icon;
            let tip = wide_null("OLauncher - Unified Game Launcher");
            for (i, ch) in tip.iter().take(nid.szTip.len() - 1).enumerate() {
                nid.szTip[i] = *ch;
            }
            Shell_NotifyIconW(NIM_ADD, &nid);

            if hotkey_enabled {
                RegisterHotKey(
                    hwnd,
                    HOTKEY_ID,
                    MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                    VK_G,
                );
            }

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if hotkey_enabled {
                UnregisterHotKey(hwnd, HOTKEY_ID);
            }
            Shell_NotifyIconW(NIM_DELETE, &nid);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = Box::from_raw(state_ptr);
        }
    }
}

#[cfg(windows)]
use win32_impl::run_win32_tray_loop;
