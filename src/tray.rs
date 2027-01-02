use crossbeam_channel::{Receiver, Sender, unbounded};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub enum TrayCommand {
    Show,
    Immersive,
    ToggleOverlay,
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
    hotkey_spec: Arc<AtomicU32>,
    hotkey_ok: Arc<AtomicBool>,
    shutdown_requested: Arc<AtomicBool>,
    #[cfg(windows)]
    hwnd_raw: Arc<AtomicIsize>,
}

impl TrayController {
    pub fn start(
        hotkey_enabled: bool,
        hotkey: &str,
        repaint_ctx: Option<eframe::egui::Context>,
    ) -> Self {
        let initial_spec = if hotkey_enabled {
            crate::hotkey::pack_hotkey(hotkey)
        } else {
            0
        };
        let hotkey_spec = Arc::new(AtomicU32::new(initial_spec));
        let hotkey_ok = Arc::new(AtomicBool::new(!hotkey_enabled || initial_spec == 0));
        let shutdown_requested = Arc::new(AtomicBool::new(false));
        let (tx, rx) = unbounded();
        let quick_games = Arc::new(Mutex::new(Vec::new()));
        #[cfg(windows)]
        let hwnd_raw = Arc::new(AtomicIsize::new(0));

        #[cfg(windows)]
        {
            let qg = quick_games.clone();
            let hr = hwnd_raw.clone();
            let hs = hotkey_spec.clone();
            let ho = hotkey_ok.clone();
            let sr = shutdown_requested.clone();
            std::thread::spawn(move || {
                run_win32_tray_loop(tx, qg, hr, hs, ho, sr, repaint_ctx);
            });
        }
        #[cfg(not(windows))]
        {
            let _ = (tx, repaint_ctx);
        }

        Self {
            rx,
            quick_games,
            hotkey_spec,
            hotkey_ok,
            shutdown_requested,
            #[cfg(windows)]
            hwnd_raw,
        }
    }

    pub fn hotkey_ok(&self) -> bool {
        self.hotkey_ok.load(Ordering::Acquire)
    }

    pub fn set_quick_games(&self, games: Vec<TrayQuickGame>) {
        if let Ok(mut guard) = self.quick_games.lock() {
            *guard = games.into_iter().take(5).collect();
        }
    }

    /// Change the summon hotkey at runtime (no restart needed).
    pub fn set_hotkey(&self, enabled: bool, hotkey: &str) {
        let packed = if enabled {
            crate::hotkey::pack_hotkey(hotkey)
        } else {
            0
        };
        if self.hotkey_spec.swap(packed, Ordering::SeqCst) == packed {
            return;
        }
        #[cfg(windows)]
        {
            let h = self.hwnd_raw.load(Ordering::Acquire);
            if h != 0 {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                        h as windows_sys::Win32::Foundation::HWND,
                        WM_REAPPLY_HOTKEY,
                        0,
                        0,
                    );
                }
            }
        }
    }

    pub fn shutdown(&self) {
        self.shutdown_requested.store(true, Ordering::SeqCst);
        #[cfg(windows)]
        {
            let h = self.hwnd_raw.swap(0, Ordering::SeqCst);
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

/// Class name of the hidden tray window; also used by the single-instance guard to find us.
pub const TRAY_WINDOW_CLASS: &str = "OLauncherTrayHiddenWnd";
/// Posted by a second launch to ask this instance to show its window.
pub const WM_WAKE_SHOW: u32 = 0x8000 + 43; // WM_APP + 43
/// Internal: re-register the summon hotkey from `TrayState::hotkey_spec`.
pub const WM_REAPPLY_HOTKEY: u32 = 0x8000 + 45; // WM_APP + 45
/// Posted by a second `--immersive` launch.
pub const WM_WAKE_IMMERSIVE: u32 = 0x8000 + 44; // WM_APP + 44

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
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    };
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION,
        NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const WM_TRAY_ICON: u32 = WM_APP + 42;
    const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
    const HOTKEY_ID: i32 = 1;

    fn apply_hotkey(hwnd: HWND, state: &TrayState) {
        unsafe {
            UnregisterHotKey(hwnd, HOTKEY_ID);
            let p = state.hotkey_spec.load(Ordering::Acquire);
            if p != 0 {
                let ok = RegisterHotKey(hwnd, HOTKEY_ID, (p >> 8) | MOD_NOREPEAT, p & 0xFF) != 0;
                state.hotkey_ok.store(ok, Ordering::Release);
            } else {
                state.hotkey_ok.store(false, Ordering::Release);
            }
        }
    }

    const CMD_SHOW: usize = 1001;
    const CMD_IMMERSIVE: usize = 1002;
    const CMD_OVERLAY: usize = 1005;
    const CMD_RESCAN: usize = 1003;
    const CMD_QUIT: usize = 1004;
    const CMD_GAME_BASE: usize = 2000;

    struct TrayState {
        tx: Sender<TrayCommand>,
        quick_games: Arc<Mutex<Vec<TrayQuickGame>>>,
        hwnd_out: Arc<AtomicIsize>,
        hotkey_spec: Arc<AtomicU32>,
        hotkey_ok: Arc<AtomicBool>,
        repaint_ctx: Option<eframe::egui::Context>,
        /// Registered "TaskbarCreated" message, broadcast when Explorer (re)starts.
        taskbar_created_msg: u32,
        nid: NOTIFYICONDATAW,
    }

    /// Adds the tray icon and opts into the modern (v4) callback protocol.
    unsafe fn add_tray_icon(nid: &mut NOTIFYICONDATAW) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, nid);
            if Shell_NotifyIconW(NIM_ADD, nid) != 0 {
                nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, nid);
            }
        }
    }

    /// Menu labels treat `&` as a mnemonic prefix; escape it so game titles render verbatim.
    fn menu_safe(s: &str) -> String {
        s.replace('&', "&&")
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
            m if m == state.taskbar_created_msg && m != 0 => {
                let mut nid = state.nid;
                unsafe { add_tray_icon(&mut nid) };
                0
            }
            WM_WAKE_SHOW => {
                send_cmd(state, TrayCommand::Show);
                0
            }
            WM_WAKE_IMMERSIVE => {
                send_cmd(state, TrayCommand::Immersive);
                0
            }
            WM_REAPPLY_HOTKEY => {
                apply_hotkey(hwnd, state);
                0
            }
            WM_HOTKEY => {
                if wparam as i32 == HOTKEY_ID {
                    send_cmd(state, TrayCommand::Show);
                }
                0
            }
            WM_TRAY_ICON => {
                // NOTIFYICON_VERSION_4: event in LOWORD(lparam); fall back to WM_RBUTTONUP if legacy.
                let ev = (lparam & 0xFFFF) as u32;
                if ev == NIN_SELECT || ev == NIN_KEYSELECT || ev == WM_LBUTTONDBLCLK {
                    send_cmd(state, TrayCommand::Show);
                } else if ev == WM_CONTEXTMENU || ev == WM_RBUTTONUP {
                    unsafe { show_context_menu(hwnd, state) };
                }
                0
            }
            WM_CLOSE => {
                unsafe { DestroyWindow(hwnd) };
                0
            }
            WM_DESTROY => {
                state.hwnd_out.store(0, Ordering::SeqCst);
                unsafe {
                    UnregisterHotKey(hwnd, HOTKEY_ID);
                    let nid = state.nid;
                    Shell_NotifyIconW(NIM_DELETE, &nid);
                    PostQuitMessage(0);
                }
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
        let show_lbl = wide_null("Show OLauncher");
        let imm_lbl = wide_null("Open Immersive Mode");
        let overlay_lbl = wide_null("Toggle Overlay");
        let rescan_lbl = wide_null("Rescan Library");
        let quit_lbl = wide_null("Quit OLauncher");

        unsafe {
            AppendMenuW(menu, MF_STRING, CMD_SHOW, show_lbl.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_IMMERSIVE, imm_lbl.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_OVERLAY, overlay_lbl.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        }

        // Snapshot quick games locally so background rescans cannot cause a TOCTOU mismatch
        let snapshot: Vec<TrayQuickGame> = state
            .quick_games
            .lock()
            .map(|g| g.iter().take(5).cloned().collect())
            .unwrap_or_default();
        if !snapshot.is_empty() {
            for (i, g) in snapshot.iter().enumerate() {
                let lbl = wide_null(&format!("Play: {}", menu_safe(&g.title)));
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
            let cmd = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                0,
                hwnd,
                std::ptr::null(),
            ) as usize;
            if IsWindow(hwnd) != 0 {
                PostMessageW(hwnd, WM_NULL, 0, 0);
            }
            DestroyMenu(menu);

            match cmd {
                CMD_SHOW => send_cmd(state, TrayCommand::Show),
                CMD_IMMERSIVE => send_cmd(state, TrayCommand::Immersive),
                CMD_OVERLAY => send_cmd(state, TrayCommand::ToggleOverlay),
                CMD_RESCAN => send_cmd(state, TrayCommand::Rescan),
                CMD_QUIT => send_cmd(state, TrayCommand::Quit),
                n if (CMD_GAME_BASE..CMD_GAME_BASE + snapshot.len()).contains(&n) => {
                    let g = &snapshot[n - CMD_GAME_BASE];
                    send_cmd(state, TrayCommand::LaunchGame(g.id.clone()));
                }
                _ => {}
            }
        }
    }

    pub fn run_win32_tray_loop(
        tx: Sender<TrayCommand>,
        quick_games: Arc<Mutex<Vec<TrayQuickGame>>>,
        hwnd_out: Arc<AtomicIsize>,
        hotkey_spec: Arc<AtomicU32>,
        hotkey_ok: Arc<AtomicBool>,
        shutdown_requested: Arc<AtomicBool>,
        repaint_ctx: Option<eframe::egui::Context>,
    ) {
        unsafe {
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name = wide_null(TRAY_WINDOW_CLASS);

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

            #[allow(clippy::manual_dangling_ptr)]
            let hicon = LoadImageW(
                hinstance,
                1usize as *const u16,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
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
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            nid.uCallbackMessage = WM_TRAY_ICON;
            nid.hIcon = final_icon;
            let tip = wide_null("OLauncher - Unified Game Launcher");
            for (i, ch) in tip.iter().take(nid.szTip.len() - 1).enumerate() {
                nid.szTip[i] = *ch;
            }

            let taskbar_msg = RegisterWindowMessageW(wide_null("TaskbarCreated").as_ptr());
            let mut state = Box::new(TrayState {
                tx,
                quick_games,
                hwnd_out: hwnd_out.clone(),
                hotkey_spec,
                hotkey_ok,
                repaint_ctx,
                taskbar_created_msg: taskbar_msg,
                nid,
            });
            // Set GWLP_USERDATA BEFORE any blocking Shell_NotifyIconW RPC or publishing hwnd_out
            let state_ptr: *mut TrayState = &mut *state;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

            add_tray_icon(&mut state.nid);
            apply_hotkey(hwnd, &state);

            hwnd_out.store(hwnd as isize, Ordering::SeqCst);
            if shutdown_requested.load(Ordering::SeqCst) {
                DestroyWindow(hwnd);
            } else {
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            // If GetMessageW exited via error (-1) rather than WM_DESTROY, destroy cleanly now
            if hwnd_out.swap(0, Ordering::SeqCst) != 0 && IsWindow(hwnd) != 0 {
                DestroyWindow(hwnd);
            }
            if !hicon.is_null() {
                DestroyIcon(hicon);
            }
            drop(state);
            UnregisterClassW(class_name.as_ptr(), hinstance);
        }
    }
}

#[cfg(windows)]
use win32_impl::run_win32_tray_loop;
