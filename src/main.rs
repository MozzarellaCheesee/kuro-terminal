#![windows_subsystem = "windows"]

mod config;
mod conpty;
mod graphics;
mod handoff;
mod jumplist;
mod layout;
mod renderer;
mod suggest;
mod terminal;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use alacritty_terminal::selection::SelectionType;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_AUTO, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO,
    MonitorFromPoint, MonitorFromWindow, ScreenToClient, ValidateRect,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW,
    FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GWLP_USERDATA, GetClientRect,
    GetMessageW, GetWindowLongPtrW, GetWindowRect, HICON, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT,
    HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, IMAGE_ICON,
    IsZoomed, KillTimer, LR_SHARED, LoadCursorW, LoadIconW, LoadImageW, MINMAXINFO, MSG,
    NCCALCSIZE_PARAMS, PostMessageW, PostQuitMessage, RegisterClassExW, SW_MINIMIZE, SW_SHOW,
    SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, WM_APP, WM_CHAR, WM_CREATE, WM_DESTROY, WM_DPICHANGED,
    WM_DROPFILES, WM_ENTERSIZEMOVE, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_KEYDOWN,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_PAINT, WM_RBUTTONDOWN, WM_SETFOCUS,
    WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::{PCWSTR, PWSTR};

use config::{ACCENT_SWATCHES, BackdropMode, Config, ThemePalette};
use handoff::{HandoffServer, HandoffSession, WM_KURO_HANDOFF};
use layout::{SplitDir, TabManager};
use renderer::{OverlayState, Renderer, TITLEBAR_H, UiHit};
use suggest::SuggestEngine;
use terminal::{SearchMatch, TerminalPane, encode_virtual_key};

const WM_KURO_WAKE: u32 = WM_APP + 1;
const WM_KURO_CONFIG_RELOAD: u32 = WM_APP + 2;
const TIMER_BLINK: usize = 1;
const TIMER_PRUNE: usize = 2;
const TIMER_ANIM: usize = 3;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn pick_wallpaper_file(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let filter: Vec<u16> = "Images (*.png;*.jpg;*.jpeg;*.webp)\0*.png;*.jpg;*.jpeg;*.webp\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide("Select Kuro Wallpaper");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = String::from_utf16_lossy(&buf[..len]);
            if !path.is_empty() {
                return Some(path);
            }
        }
        None
    }
}

fn set_reg_sz(subkey: &str, name: Option<&str>, val: &str) -> bool {
    unsafe {
        let sub_w = to_wide(subkey);
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return false;
        }
        let val_w = to_wide(val);
        let bytes = std::slice::from_raw_parts(val_w.as_ptr() as *const u8, val_w.len() * 2);
        let name_w = name.map(to_wide);
        let ok = RegSetValueExW(
            hkey,
            name_w.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr())),
            None,
            REG_SZ,
            Some(bytes),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok
    }
}

fn install_context_menu() {
    let Ok(exe) = std::env::current_exe() else { return };
    let exe_str = exe.to_string_lossy();
    let icon_val = format!(r#""{}",0"#, exe_str);
    let cmd_val = format!(r#""{}" --cwd "%V""#, exe_str);
    for base in [
        r"Software\Classes\Directory\Background\shell\Kuro",
        r"Software\Classes\Directory\shell\Kuro",
    ] {
        let _ = set_reg_sz(base, None, "Open Kuro here");
        let _ = set_reg_sz(base, Some("Icon"), &icon_val);
        let _ = set_reg_sz(&format!(r"{}\command", base), None, &cmd_val);
    }
}

fn uninstall_context_menu() {
    unsafe {
        for base in [
            r"Software\Classes\Directory\Background\shell\Kuro",
            r"Software\Classes\Directory\shell\Kuro",
        ] {
            let w = to_wide(base);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()));
        }
    }
}

fn key_down(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    unsafe { (GetKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

fn get_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return None;
        }
        let res = (|| {
            let h = GetClipboardData(13 /* CF_UNICODETEXT */).ok()?;
            let ptr = GlobalLock(windows::Win32::Foundation::HGLOBAL(h.0)) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            let _ = GlobalUnlock(windows::Win32::Foundation::HGLOBAL(h.0));
            Some(s)
        })();
        let _ = CloseClipboard();
        res
    }
}

fn set_clipboard_text(hwnd: HWND, text: &str) {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(13 /* CF_UNICODETEXT */, Some(windows::Win32::Foundation::HANDLE(hmem.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

fn apply_dwm_style(hwnd: HWND, backdrop: BackdropMode) {
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32) as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const _) as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        let sb: DWM_SYSTEMBACKDROP_TYPE = match backdrop {
            BackdropMode::Acrylic => DWMSBT_TRANSIENTWINDOW,
            BackdropMode::Mica => DWMSBT_MAINWINDOW,
            BackdropMode::Tabbed => DWMSBT_TABBEDWINDOW,
            BackdropMode::Solid => DWMSBT_NONE,
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&sb as *const _) as *const _,
            std::mem::size_of_val(&sb) as u32,
        );
        let _ = (DWMSBT_AUTO, COLORREF(0));
    }
}

fn set_window_corners(hwnd: HWND, rounded: bool) {
    unsafe {
        let corner = if rounded { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const _) as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
    }
}

#[derive(Clone, Copy)]
struct WinRectAnim {
    from: RECT,
    to: RECT,
    start: Instant,
    dur_secs: f32,
    target_max: bool,
}

fn lerp_rect(a: RECT, b: RECT, t: f32) -> RECT {
    let e = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    let mix = |x: i32, y: i32| (x as f32 + (y - x) as f32 * e).round() as i32;
    RECT {
        left: mix(a.left, b.left),
        top: mix(a.top, b.top),
        right: mix(a.right, b.right),
        bottom: mix(a.bottom, b.bottom),
    }
}

#[derive(Clone)]
enum PaletteAction {
    NewTab(Option<String>),
    Split(SplitDir),
    OpenSearch,
    ToggleDrawer,
    RenameTab,
    Theme(usize),
    Backdrop(BackdropMode),
    ClearScreen,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    OpenConfig,
}

fn build_palette_entries(cfg: &Config, query: &str) -> Vec<(String, String, PaletteAction)> {
    let mut all = vec![
        ("New Tab (Default Shell)".into(), "Ctrl+Shift+T".into(), PaletteAction::NewTab(None)),
        ("Split Pane Right".into(), "Alt+Shift+D".into(), PaletteAction::Split(SplitDir::Horizontal)),
        ("Split Pane Down".into(), "Alt+Shift+S".into(), PaletteAction::Split(SplitDir::Vertical)),
        ("Find in Scrollback".into(), "Ctrl+Shift+F".into(), PaletteAction::OpenSearch),
        ("Toggle Customization Drawer".into(), "Ctrl+,".into(), PaletteAction::ToggleDrawer),
        ("Rename Active Tab".into(), "DblClick Tab".into(), PaletteAction::RenameTab),
        ("Clear Screen".into(), "Ctrl+L".into(), PaletteAction::ClearScreen),
        ("Zoom In".into(), "Ctrl+=".into(), PaletteAction::ZoomIn),
        ("Zoom Out".into(), "Ctrl+-".into(), PaletteAction::ZoomOut),
        ("Reset Font Size".into(), "Ctrl+0".into(), PaletteAction::ZoomReset),
        ("Edit config.toml".into(), "".into(), PaletteAction::OpenConfig),
    ];
    for prof in &cfg.profiles {
        all.push((
            format!("New Tab: {}", prof.name),
            "Shell".into(),
            PaletteAction::NewTab(Some(prof.name.clone())),
        ));
    }
    for (idx, preset) in ThemePalette::presets().iter().enumerate() {
        all.push((format!("Theme: {}", preset.name), "Theme".into(), PaletteAction::Theme(idx)));
    }
    for mode in BackdropMode::ALL {
        all.push((
            format!("Backdrop: {}", mode.label()),
            "Glass".into(),
            PaletteAction::Backdrop(mode),
        ));
    }
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|(label, shortcut, _)| {
            label.to_ascii_lowercase().contains(&q) || shortcut.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

struct AppState {
    hwnd: HWND,
    cfg: Config,
    renderer: Renderer,
    tabs: TabManager,
    suggest: SuggestEngine,
    drawer_open: bool,
    is_maximized: bool,
    normal_rect: Option<RECT>,
    win_anim: Option<WinRectAnim>,
    in_size_move: bool,
    renaming_tab: Option<(usize, String)>,
    search_open: bool,
    search_query: String,
    search_matches: Vec<SearchMatch>,
    search_active: usize,
    palette_open: bool,
    palette_query: String,
    palette_selected: usize,
    last_click_time: Instant,
    last_click_pos: (f32, f32),
    click_streak: u8,
    hover_hit: UiHit,
    selecting: bool,
    cursor_visible: bool,
    window_focused: bool,
    anim_running: bool,
    wake_pending: Arc<AtomicBool>,
    pending_surrogate: Option<u16>,
    handoff_rx: Receiver<HandoffSession>,
    _handoff_server: Option<HandoffServer>,
    _watcher: Option<RecommendedWatcher>,
    bench_start: Option<Instant>,
    bench_done: bool,
}

impl AppState {
    fn wake_fn(&self) -> Arc<dyn Fn() + Send + Sync> {
        let hwnd_raw = self.hwnd.0 as usize;
        let pending = self.wake_pending.clone();
        Arc::new(move || {
            if !pending.swap(true, Ordering::AcqRel) {
                unsafe {
                    let _ = PostMessageW(Some(HWND(hwnd_raw as *mut _)), WM_KURO_WAKE, WPARAM(0), LPARAM(0));
                }
            }
        })
    }

    fn request_paint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn current_ghost_suffix(&self) -> Option<String> {
        let prefix = self.tabs.active_pane()?.current_command_prefix()?;
        self.suggest.predict(&prefix).map(|s| s.to_string())
    }

    fn run_search(&mut self) {
        if let Some(p) = self.tabs.active_pane() {
            self.search_matches = p.search_scrollback(&self.search_query);
            self.search_active = 0;
            if let Some(first) = self.search_matches.first() {
                p.scroll_to_line(first.line);
            }
        } else {
            self.search_matches.clear();
            self.search_active = 0;
        }
        self.request_paint();
    }

    fn step_search(&mut self, delta: isize) {
        let n = self.search_matches.len();
        if n == 0 {
            return;
        }
        self.search_active = ((self.search_active as isize + delta).rem_euclid(n as isize)) as usize;
        if let (Some(p), Some(hit)) = (self.tabs.active_pane(), self.search_matches.get(self.search_active)) {
            p.scroll_to_line(hit.line);
        }
        self.request_paint();
    }

    fn close_search(&mut self) {
        self.search_open = false;
        self.search_matches.clear();
        self.search_active = 0;
        self.request_paint();
    }

    fn execute_palette_idx(&mut self, idx: usize) {
        let entries = build_palette_entries(&self.cfg, &self.palette_query);
        self.palette_open = false;
        self.palette_query.clear();
        self.palette_selected = 0;
        if let Some((_, _, action)) = entries.into_iter().nth(idx) {
            match action {
                PaletteAction::NewTab(prof) => self.spawn_tab(prof.as_deref(), None),
                PaletteAction::Split(dir) => self.split_pane(dir),
                PaletteAction::OpenSearch => {
                    self.search_open = true;
                    self.run_search();
                }
                PaletteAction::ToggleDrawer => {
                    self.drawer_open = !self.drawer_open;
                    self.sync_pane_sizes();
                }
                PaletteAction::RenameTab => {
                    let cur = self.tabs.active_tab;
                    self.renaming_tab = Some((cur, self.tabs.tab_title(cur)));
                }
                PaletteAction::Theme(i) => {
                    if let Some(p) = ThemePalette::presets().get(i) {
                        self.cfg.theme = p.name.clone();
                        self.cfg.accent_override.clear();
                        self.cfg.custom_palette = None;
                        self.apply_config_change(true);
                    }
                }
                PaletteAction::Backdrop(mode) => {
                    self.cfg.backdrop = mode;
                    self.apply_config_change(true);
                }
                PaletteAction::ClearScreen => {
                    if let Some(p) = self.tabs.active_pane() {
                        p.pty.write_bytes(b"\x0c");
                    }
                }
                PaletteAction::ZoomIn => {
                    self.cfg.font_size = (self.cfg.font_size + 0.5).min(26.0);
                    self.apply_config_change(true);
                }
                PaletteAction::ZoomOut => {
                    self.cfg.font_size = (self.cfg.font_size - 0.5).max(8.0);
                    self.apply_config_change(true);
                }
                PaletteAction::ZoomReset => {
                    self.cfg.font_size = 11.5;
                    self.apply_config_change(true);
                }
                PaletteAction::OpenConfig => {
                    let _ = std::process::Command::new("notepad.exe").arg(Config::config_path()).spawn();
                }
            }
        }
        self.request_paint();
    }

    fn open_external(&self, target: &str) {
        unsafe {
            let op = to_wide("open");
            let file = to_wide(target);
            ShellExecuteW(Some(self.hwnd), PCWSTR(op.as_ptr()), PCWSTR(file.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        }
    }

    fn flash_taskbar(&self) {
        unsafe {
            let fi = FLASHWINFO {
                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                hwnd: self.hwnd,
                dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
                uCount: 3,
                dwTimeout: 0,
            };
            let _ = FlashWindowEx(&fi);
        }
    }

    fn handle_dropped_files(&mut self, hdrop: HDROP) {
        unsafe {
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            let mut parts = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; len as usize + 1];
                let n = DragQueryFileW(hdrop, i, Some(&mut buf));
                if n > 0 {
                    let path = String::from_utf16_lossy(&buf[..n as usize]);
                    if path.contains(' ') {
                        parts.push(format!("\"{}\"", path));
                    } else {
                        parts.push(path);
                    }
                }
            }
            DragFinish(hdrop);
            if !parts.is_empty() {
                if let Some(p) = self.tabs.active_pane() {
                    p.paste_text(&parts.join(" "));
                }
                self.request_paint();
            }
        }
    }

    fn save_window_geometry(&mut self) {
        unsafe {
            let r = if self.is_maximized {
                self.normal_rect
            } else {
                let mut cur = RECT::default();
                if GetWindowRect(self.hwnd, &mut cur).is_ok() {
                    Some(cur)
                } else {
                    None
                }
            };
            if let Some(r) = r {
                let w = r.right - r.left;
                let h = r.bottom - r.top;
                if w >= 500 && h >= 300 {
                    self.cfg.window_x = Some(r.left);
                    self.cfg.window_y = Some(r.top);
                    self.cfg.window_w = Some(w);
                    self.cfg.window_h = Some(h);
                    let _ = self.cfg.save();
                }
            }
        }
    }

    fn grid_dims_for(&self, rect: layout::RectF) -> (usize, usize) {
        let w = (rect.w - self.cfg.padding_x * 2.0).max(self.renderer.cell_w * 4.0);
        let h = (rect.h - self.cfg.padding_y * 2.0).max(self.renderer.cell_h * 2.0);
        let cols = (w / self.renderer.cell_w).floor().max(4.0) as usize;
        let rows = (h / self.renderer.cell_h).floor().max(2.0) as usize;
        (cols, rows)
    }

    fn spawn_tab(&mut self, profile_name: Option<&str>, cwd_override: Option<&str>) {
        let prof = self.cfg.resolve_profile(profile_name);
        let area = self.renderer.terminal_area(self.drawer_open);
        let (cols, rows) = self.grid_dims_for(area);
        let id = self.tabs.alloc_id();
        let cwd = cwd_override.or(prof.cwd.as_deref());
        if let Ok(pane) = TerminalPane::spawn(
            id,
            prof.name.clone(),
            &prof.command,
            cwd,
            cols,
            rows,
            self.renderer.cell_w,
            self.renderer.cell_h,
            self.wake_fn(),
        ) {
            self.tabs.add_tab(pane);
            self.request_paint();
        }
    }

    fn split_pane(&mut self, dir: SplitDir) {
        let prof = self.cfg.resolve_profile(None);
        let area = self.renderer.terminal_area(self.drawer_open);
        let active_rect = self
            .tabs
            .active_pane_id()
            .and_then(|aid| self.tabs.active_layout(area).into_iter().find(|(id, _)| *id == aid).map(|(_, r)| r))
            .unwrap_or(area);
        let child_rect = match dir {
            SplitDir::Vertical => layout::RectF {
                w: ((active_rect.w - 2.0) * 0.5).max(40.0),
                ..active_rect
            },
            SplitDir::Horizontal => layout::RectF {
                h: ((active_rect.h - 2.0) * 0.5).max(40.0),
                ..active_rect
            },
        };
        let (cols, rows) = self.grid_dims_for(child_rect);
        let id = self.tabs.alloc_id();
        if let Ok(pane) = TerminalPane::spawn(
            id,
            prof.name.clone(),
            &prof.command,
            prof.cwd.as_deref(),
            cols,
            rows,
            self.renderer.cell_w,
            self.renderer.cell_h,
            self.wake_fn(),
        ) {
            self.tabs.split_active(pane, dir);
            self.sync_pane_sizes();
            self.request_paint();
        }
    }

    fn sync_pane_sizes(&mut self) {
        self.sync_pane_sizes_with_pty(true);
    }

    fn sync_pane_sizes_with_pty(&mut self, notify_pty: bool) {
        let area = self.renderer.terminal_area(self.drawer_open);
        let rects = self.tabs.all_layouts(area);
        let cw = self.renderer.cell_w;
        let ch = self.renderer.cell_h;
        for (id, rect) in rects {
            let (cols, rows) = self.grid_dims_for(rect);
            if let Some(p) = self.tabs.panes.get_mut(&id) {
                p.resize(cols, rows, cw, ch, notify_pty);
            }
        }
    }

    fn toggle_maximize_smooth(&mut self) {
        unsafe {
            let mut cur = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut cur);
            let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let work = if GetMonitorInfoW(mon, &mut mi).as_bool() {
                mi.rcWork
            } else {
                RECT { left: 0, top: 0, right: 1920, bottom: 1040 }
            };

            let target_max = !self.is_maximized;
            let to = if target_max {
                self.normal_rect = Some(cur);
                work
            } else {
                let fallback = RECT {
                    left: work.left + 120,
                    top: work.top + 80,
                    right: (work.right - 120).max(work.left + 900),
                    bottom: (work.bottom - 80).max(work.top + 600),
                };
                self.normal_rect.unwrap_or(fallback)
            };

            self.is_maximized = target_max;
            if !target_max {
                set_window_corners(self.hwnd, true);
            }
            self.win_anim = Some(WinRectAnim {
                from: cur,
                to,
                start: Instant::now(),
                dur_secs: 0.18,
                target_max,
            });
            if !self.anim_running {
                let _ = SetTimer(Some(self.hwnd), TIMER_ANIM, 15, None);
                self.anim_running = true;
            }
            self.request_paint();
        }
    }

    fn step_win_anim(&mut self) {
        let Some(anim) = self.win_anim else { return };
        let t = (anim.start.elapsed().as_secs_f32() / anim.dur_secs).clamp(0.0, 1.0);
        let r = lerp_rect(anim.from, anim.to, t);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                r.left,
                r.top,
                (r.right - r.left).max(400),
                (r.bottom - r.top).max(260),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if t >= 1.0 {
            self.win_anim = None;
            set_window_corners(self.hwnd, !anim.target_max);
            self.sync_pane_sizes_with_pty(true);
            self.request_paint();
        }
    }

    fn drain_handoffs(&mut self) {
        while let Ok(sess) = self.handoff_rx.try_recv() {
            let area = self.renderer.terminal_area(self.drawer_open);
            let (cols, rows) = self.grid_dims_for(area);
            let id = self.tabs.alloc_id();
            if let Ok(pane) = TerminalPane::from_handoff(
                id,
                sess.title,
                sess.in_write,
                sess.out_read,
                sess.signal,
                sess.reference,
                sess.server,
                sess.client,
                cols,
                rows,
                self.renderer.cell_w,
                self.renderer.cell_h,
                self.wake_fn(),
            ) {
                self.tabs.add_tab(pane);
                self.sync_pane_sizes();
                self.request_paint();
            }
        }
    }

    fn apply_config_change(&mut self, save: bool) {
        self.cfg.sanitize();
        if save {
            let _ = self.cfg.save();
        }
        apply_dwm_style(self.hwnd, self.cfg.backdrop);
        self.renderer.update_fonts(&self.cfg);
        self.sync_pane_sizes();
        self.request_paint();
    }

    fn px_to_dip(&self, px: i32, py: i32) -> (f32, f32) {
        let scale = (self.renderer.dpi / 96.0).max(1.0);
        (px as f32 / scale, py as f32 / scale)
    }

    fn dip_to_cell(&self, pane_rect: layout::RectF, dip_x: f32, dip_y: f32) -> (usize, usize) {
        let col = ((dip_x - pane_rect.x - self.cfg.padding_x) / self.renderer.cell_w).floor().max(0.0) as usize;
        let row = ((dip_y - pane_rect.y - self.cfg.padding_y) / self.renderer.cell_h).floor().max(0.0) as usize;
        (col, row)
    }

    fn handle_click(&mut self, dip_x: f32, dip_y: f32) {
        let hit = self.renderer.hit_test(dip_x, dip_y);
        match hit {
            UiHit::Tab(i) => {
                if i < self.tabs.tabs.len() {
                    self.tabs.active_tab = i;
                    self.sync_pane_sizes();
                    self.request_paint();
                }
            }
            UiHit::TabClose(i) => {
                if !self.tabs.close_tab(i) {
                    unsafe { PostQuitMessage(0) };
                    return;
                }
                self.sync_pane_sizes();
                self.request_paint();
            }
            UiHit::NewTab => self.spawn_tab(None, None),
            UiHit::ProfileChip(pi) => {
                if let Some(p) = self.cfg.profiles.get(pi).cloned() {
                    self.spawn_tab(Some(&p.name), None);
                }
            }
            UiHit::SplitPane => self.split_pane(SplitDir::Horizontal),
            UiHit::ToggleSettings => {
                self.drawer_open = !self.drawer_open;
                self.request_paint();
            }
            UiHit::WinMin => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            UiHit::WinMax => self.toggle_maximize_smooth(),
            UiHit::WinClose => unsafe {
                PostQuitMessage(0);
            },
            UiHit::DrawerTheme(idx) => {
                let presets = ThemePalette::presets();
                if let Some(p) = presets.get(idx) {
                    self.cfg.theme = p.name.clone();
                    self.cfg.accent_override.clear();
                    self.cfg.custom_palette = None;
                    self.apply_config_change(true);
                }
            }
            UiHit::DrawerAccent(idx) => {
                if let Some(&hex) = ACCENT_SWATCHES.get(idx) {
                    self.cfg.accent_override = hex.to_string();
                    self.apply_config_change(true);
                }
            }
            UiHit::DrawerAccentReset => {
                self.cfg.accent_override.clear();
                self.apply_config_change(true);
            }
            UiHit::DrawerBackdrop(idx) => {
                if let Some(&b) = BackdropMode::ALL.get(idx) {
                    self.cfg.backdrop = b;
                    self.apply_config_change(true);
                }
            }
            UiHit::DrawerOpacityMinus => {
                self.cfg.opacity = (self.cfg.opacity - 0.04).max(0.35);
                self.apply_config_change(true);
            }
            UiHit::DrawerOpacityPlus => {
                self.cfg.opacity = (self.cfg.opacity + 0.04).min(1.0);
                self.apply_config_change(true);
            }
            UiHit::DrawerFontMinus => {
                self.cfg.font_size = (self.cfg.font_size - 0.5).max(8.0);
                self.apply_config_change(true);
            }
            UiHit::DrawerFontPlus => {
                self.cfg.font_size = (self.cfg.font_size + 0.5).min(26.0);
                self.apply_config_change(true);
            }
            UiHit::DrawerPaddingMinus => {
                self.cfg.padding_x = (self.cfg.padding_x - 2.0).max(4.0);
                self.cfg.padding_y = (self.cfg.padding_y - 2.0).max(4.0);
                self.apply_config_change(true);
            }
            UiHit::DrawerPaddingPlus => {
                self.cfg.padding_x = (self.cfg.padding_x + 2.0).min(48.0);
                self.cfg.padding_y = (self.cfg.padding_y + 2.0).min(48.0);
                self.apply_config_change(true);
            }
            UiHit::DrawerWallpaperPick => {
                if let Some(path) = pick_wallpaper_file(self.hwnd) {
                    self.cfg.background_image = path;
                    if self.cfg.background_image_opacity < 0.05 {
                        self.cfg.background_image_opacity = 0.22;
                    }
                    self.apply_config_change(true);
                }
            }
            UiHit::DrawerWallpaperClear => {
                self.cfg.background_image.clear();
                self.apply_config_change(true);
            }
            UiHit::DrawerBgOpacityMinus => {
                self.cfg.background_image_opacity = (self.cfg.background_image_opacity - 0.05).max(0.0);
                self.apply_config_change(true);
            }
            UiHit::DrawerBgOpacityPlus => {
                self.cfg.background_image_opacity = (self.cfg.background_image_opacity + 0.05).min(0.85);
                self.apply_config_change(true);
            }
            UiHit::DrawerCursorStyle => {
                self.cfg.cursor_style = self.cfg.cursor_style.next();
                self.apply_config_change(true);
            }
            UiHit::DrawerCursorGlow => {
                self.cfg.cursor_glow = !self.cfg.cursor_glow;
                self.apply_config_change(true);
            }
            UiHit::DrawerDefaultShell(idx) => {
                if let Some(p) = self.cfg.profiles.get(idx) {
                    self.cfg.default_profile = p.name.clone();
                    self.apply_config_change(true);
                }
            }
            UiHit::DrawerOpenConfig => {
                let p = Config::config_path();
                let _ = std::process::Command::new("notepad.exe").arg(p).spawn();
            }
            UiHit::SearchPrev => self.step_search(-1),
            UiHit::SearchNext => self.step_search(1),
            UiHit::SearchClose => self.close_search(),
            UiHit::PaletteBackdrop => {
                self.palette_open = false;
                self.request_paint();
            }
            UiHit::PaletteItem(idx) => self.execute_palette_idx(idx),
            UiHit::Pane(id) => {
                // Commit any active tab rename on outside click
                if let Some((tab_idx, buf)) = self.renaming_tab.take() {
                    self.tabs.set_tab_custom_title(tab_idx, buf);
                }
                if let Some(tab) = self.tabs.tabs.get_mut(self.tabs.active_tab) {
                    tab.active_pane = id;
                }
                let now = Instant::now();
                let dist = (dip_x - self.last_click_pos.0).abs() + (dip_y - self.last_click_pos.1).abs();
                if now.duration_since(self.last_click_time).as_millis() <= 450 && dist <= 8.0 {
                    self.click_streak = (self.click_streak + 1).min(3);
                } else {
                    self.click_streak = 1;
                }
                self.last_click_time = now;
                self.last_click_pos = (dip_x, dip_y);

                let area = self.renderer.terminal_area(self.drawer_open);
                if let Some((_, rect)) = self.tabs.active_layout(area).into_iter().find(|(pid, _)| *pid == id) {
                    let (col, row) = self.dip_to_cell(rect, dip_x, dip_y);
                    if key_down(VK_CONTROL) {
                        if let Some(link) = self.tabs.panes.get(&id).and_then(|p| p.link_at(col, row)) {
                            self.open_external(&link);
                            self.request_paint();
                            return;
                        }
                    }
                    if let Some(pane) = self.tabs.panes.get(&id) {
                        if !pane.send_mouse_sgr(0, col, row, true) {
                            let kind = match self.click_streak {
                                2 => SelectionType::Semantic,
                                3 => SelectionType::Lines,
                                _ => SelectionType::Simple,
                            };
                            pane.start_selection_kind(col, row, kind);
                            self.selecting = true;
                            unsafe { SetCapture(self.hwnd) };
                        }
                    }
                }
                self.request_paint();
            }
            UiHit::DragBar | UiHit::None => {}
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_CREATE {
            return LRESULT(0);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *ptr;

        match msg {
            WM_ERASEBKGND => LRESULT(1),

            WM_NCCALCSIZE => {
                if wparam.0 != 0 {
                    // Frameless custom chrome while preserving maximize screen bounds
                    let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                    if IsZoomed(hwnd).as_bool() {
                        let pad = 7;
                        params.rgrc[0].left += pad;
                        params.rgrc[0].top += pad;
                        params.rgrc[0].right -= pad;
                        params.rgrc[0].bottom -= pad;
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }

            WM_GETMINMAXINFO => {
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                let scale = (state.renderer.dpi / 96.0).max(1.0);
                info.ptMinTrackSize.x = (560.0 * scale) as i32;
                info.ptMinTrackSize.y = (340.0 * scale) as i32;
                LRESULT(0)
            }

            WM_ENTERSIZEMOVE => {
                state.in_size_move = true;
                state.win_anim = None;
                if state.is_maximized {
                    state.is_maximized = false;
                    set_window_corners(hwnd, true);
                }
                LRESULT(0)
            }

            WM_EXITSIZEMOVE => {
                state.in_size_move = false;
                state.sync_pane_sizes_with_pty(true);
                state.request_paint();
                LRESULT(0)
            }

            WM_NCHITTEST => {
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut wr = RECT::default();
                let _ = GetWindowRect(hwnd, &mut wr);
                let scale = (state.renderer.dpi / 96.0).max(1.0);
                let edge = (8.0 * scale).round() as i32;
                let corner = edge * 2;
                if !state.is_maximized && !IsZoomed(hwnd).as_bool() {
                    let left = sx < wr.left + edge;
                    let right = sx >= wr.right - edge;
                    let top = sy < wr.top + edge;
                    let bottom = sy >= wr.bottom - edge;
                    let c_left = sx < wr.left + corner;
                    let c_right = sx >= wr.right - corner;
                    let c_top = sy < wr.top + corner;
                    let c_bottom = sy >= wr.bottom - corner;
                    if (left && c_top) || (top && c_left) {
                        return LRESULT(HTTOPLEFT as isize);
                    }
                    if (right && c_top) || (top && c_right) {
                        return LRESULT(HTTOPRIGHT as isize);
                    }
                    if (left && c_bottom) || (bottom && c_left) {
                        return LRESULT(HTBOTTOMLEFT as isize);
                    }
                    if (right && c_bottom) || (bottom && c_right) {
                        return LRESULT(HTBOTTOMRIGHT as isize);
                    }
                    if left {
                        return LRESULT(HTLEFT as isize);
                    }
                    if right {
                        return LRESULT(HTRIGHT as isize);
                    }
                    if top {
                        return LRESULT(HTTOP as isize);
                    }
                    if bottom {
                        return LRESULT(HTBOTTOM as isize);
                    }
                }
                let mut pt = POINT { x: sx, y: sy };
                let _ = ScreenToClient(hwnd, &mut pt);
                let (dx, dy) = state.px_to_dip(pt.x, pt.y);
                if dy < TITLEBAR_H && matches!(state.renderer.hit_test(dx, dy), UiHit::DragBar | UiHit::None) {
                    return LRESULT(HTCAPTION as isize);
                }
                LRESULT(HTCLIENT as isize)
            }

            WM_NCLBUTTONDBLCLK => {
                if wparam.0 == HTCAPTION as usize {
                    state.toggle_maximize_smooth();
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }

            WM_SIZE => {
                let w = (lparam.0 & 0xFFFF) as u32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                if w > 0 && h > 0 {
                    let dpi = GetDpiForWindow(hwnd).max(96) as f32;
                    state.renderer.resize(w, h, dpi);
                    // Debounce ConPTY SIGWINCH while dragging edge or animating maximize/restore
                    let notify_pty = !state.in_size_move && state.win_anim.is_none();
                    state.sync_pane_sizes_with_pty(notify_pty);
                    state.request_paint();
                }
                LRESULT(0)
            }

            WM_DPICHANGED => {
                let dpi = (wparam.0 & 0xFFFF) as f32;
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                state.renderer.resize((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32, dpi.max(96.0));
                state.sync_pane_sizes();
                state.request_paint();
                LRESULT(0)
            }

            WM_SETFOCUS => {
                state.window_focused = true;
                state.cursor_visible = true;
                state.request_paint();
                LRESULT(0)
            }

            WM_KILLFOCUS => {
                state.window_focused = false;
                state.request_paint();
                LRESULT(0)
            }

            WM_TIMER => {
                if wparam.0 == TIMER_ANIM {
                    state.step_win_anim();
                    state.request_paint();
                } else if wparam.0 == TIMER_BLINK && state.cfg.cursor_blink && state.window_focused {
                    state.cursor_visible = !state.cursor_visible;
                    state.request_paint();
                } else if wparam.0 == TIMER_PRUNE {
                    let (any_alive, any_removed) = state.tabs.prune_dead_panes();
                    if !any_alive {
                        PostQuitMessage(0);
                    } else if any_removed {
                        state.sync_pane_sizes();
                        state.request_paint();
                    }
                }
                LRESULT(0)
            }

            WM_KURO_WAKE => {
                state.wake_pending.store(false, Ordering::Release);
                if !state.window_focused {
                    let any_bell = state.tabs.panes.values().any(|p| p.take_bell());
                    if any_bell {
                        state.flash_taskbar();
                    }
                } else {
                    for p in state.tabs.panes.values() {
                        let _ = p.take_bell();
                    }
                }
                state.request_paint();
                LRESULT(0)
            }

            WM_DROPFILES => {
                state.handle_dropped_files(HDROP(wparam.0 as *mut _));
                LRESULT(0)
            }

            WM_KURO_CONFIG_RELOAD => {
                state.cfg = Config::load_or_create();
                state.apply_config_change(false);
                LRESULT(0)
            }

            WM_KURO_HANDOFF => {
                state.drain_handoffs();
                LRESULT(0)
            }

            WM_MOUSEMOVE => {
                let px = (lparam.0 & 0xFFFF) as i16 as i32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let (dx, dy) = state.px_to_dip(px, py);
                if state.selecting {
                    if let Some(pid) = state.tabs.active_pane_id() {
                        let area = state.renderer.terminal_area(state.drawer_open);
                        if let Some((_, rect)) = state.tabs.active_layout(area).into_iter().find(|(id, _)| *id == pid) {
                            let (col, row) = state.dip_to_cell(rect, dx, dy);
                            if let Some(p) = state.tabs.panes.get(&pid) {
                                p.update_selection(col, row);
                            }
                            state.request_paint();
                        }
                    }
                } else {
                    let hit = state.renderer.hit_test(dx, dy);
                    if hit != state.hover_hit {
                        state.hover_hit = hit;
                        state.request_paint();
                    }
                }
                LRESULT(0)
            }

            WM_LBUTTONDOWN => {
                let px = (lparam.0 & 0xFFFF) as i16 as i32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let (dx, dy) = state.px_to_dip(px, py);
                state.handle_click(dx, dy);
                LRESULT(0)
            }

            WM_LBUTTONDBLCLK => {
                let px = (lparam.0 & 0xFFFF) as i16 as i32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let (dx, dy) = state.px_to_dip(px, py);
                match state.renderer.hit_test(dx, dy) {
                    UiHit::Tab(idx) => {
                        state.renaming_tab = Some((idx, state.tabs.tab_title(idx)));
                        state.request_paint();
                    }
                    UiHit::DragBar | UiHit::None if dy < TITLEBAR_H => {
                        state.toggle_maximize_smooth();
                    }
                    UiHit::Pane(_) => {
                        // CS_DBLCLKS sends WM_LBUTTONDBLCLK on click #2 -> route to handle_click for word selection!
                        state.handle_click(dx, dy);
                    }
                    _ => {}
                }
                LRESULT(0)
            }

            WM_LBUTTONUP => {
                if state.selecting {
                    state.selecting = false;
                    let _ = ReleaseCapture();
                } else {
                    let px = (lparam.0 & 0xFFFF) as i16 as i32;
                    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let (dx, dy) = state.px_to_dip(px, py);
                    if let Some(pid) = state.tabs.active_pane_id() {
                        let area = state.renderer.terminal_area(state.drawer_open);
                        if let Some((_, rect)) = state.tabs.active_layout(area).into_iter().find(|(id, _)| *id == pid) {
                            let (col, row) = state.dip_to_cell(rect, dx, dy);
                            if let Some(p) = state.tabs.panes.get(&pid) {
                                let _ = p.send_mouse_sgr(0, col, row, false);
                            }
                        }
                    }
                }
                LRESULT(0)
            }

            WM_RBUTTONDOWN => {
                // Linux/WT convenience: right-click copies if selected, otherwise pastes clipboard
                if let Some(pane) = state.tabs.active_pane() {
                    if let Some(sel) = pane.selected_text().filter(|s| !s.is_empty()) {
                        set_clipboard_text(hwnd, &sel);
                        pane.clear_selection();
                        state.request_paint();
                    } else if let Some(txt) = get_clipboard_text(hwnd) {
                        pane.paste_text(&txt);
                    }
                }
                LRESULT(0)
            }

            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as u16 as i16) / 120;
                if let Some(pane) = state.tabs.active_pane() {
                    pane.scroll_lines(delta as i32 * 3);
                    state.request_paint();
                }
                LRESULT(0)
            }

            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wparam.0 as u16;
                let ctrl = key_down(VK_CONTROL);
                let shift = key_down(VK_SHIFT);
                let alt = key_down(VK_MENU);

                // Modal 1: Command Palette keyboard control
                if state.palette_open {
                    let count = build_palette_entries(&state.cfg, &state.palette_query).len().min(8);
                    match vk {
                        0x1B => {
                            state.palette_open = false;
                            state.request_paint();
                        }
                        0x0D => state.execute_palette_idx(state.palette_selected),
                        0x26 => {
                            if count > 0 {
                                state.palette_selected = (state.palette_selected + count - 1) % count;
                                state.request_paint();
                            }
                        }
                        0x28 => {
                            if count > 0 {
                                state.palette_selected = (state.palette_selected + 1) % count;
                                state.request_paint();
                            }
                        }
                        0x08 => {
                            state.palette_query.pop();
                            state.palette_selected = 0;
                            state.request_paint();
                        }
                        _ => {}
                    }
                    return LRESULT(0);
                }

                // Modal 2: Inline Tab Rename
                if state.renaming_tab.is_some() {
                    match vk {
                        0x1B => {
                            state.renaming_tab = None;
                            state.request_paint();
                        }
                        0x0D => {
                            if let Some((idx, buf)) = state.renaming_tab.take() {
                                state.tabs.set_tab_custom_title(idx, buf);
                            }
                            state.request_paint();
                        }
                        0x08 => {
                            if let Some((_, ref mut buf)) = state.renaming_tab {
                                buf.pop();
                            }
                            state.request_paint();
                        }
                        _ => {}
                    }
                    return LRESULT(0);
                }

                // Modal 3: Scrollback Search Bar
                if state.search_open {
                    if ctrl && shift && vk == 0x46 {
                        state.close_search();
                        return LRESULT(0);
                    }
                    match vk {
                        0x1B => {
                            state.close_search();
                            return LRESULT(0);
                        }
                        0x0D => {
                            state.step_search(if shift { -1 } else { 1 });
                            return LRESULT(0);
                        }
                        0x08 => {
                            state.search_query.pop();
                            state.run_search();
                            return LRESULT(0);
                        }
                        _ => return LRESULT(0),
                    }
                }

                // App-level shortcuts
                if ctrl && shift {
                    match vk {
                        0x43 => {
                            // Ctrl+Shift+C: Copy
                            if let Some(sel) = state.tabs.active_pane().and_then(|p| p.selected_text()) {
                                set_clipboard_text(hwnd, &sel);
                                if let Some(p) = state.tabs.active_pane() {
                                    p.clear_selection();
                                }
                                state.request_paint();
                            }
                            return LRESULT(0);
                        }
                        0x56 => {
                            // Ctrl+Shift+V: Paste
                            if let Some(txt) = get_clipboard_text(hwnd) {
                                if let Some(p) = state.tabs.active_pane() {
                                    p.paste_text(&txt);
                                }
                            }
                            return LRESULT(0);
                        }
                        0x54 => {
                            // Ctrl+Shift+T: New tab
                            state.spawn_tab(None, None);
                            return LRESULT(0);
                        }
                        0x57 => {
                            // Ctrl+Shift+W: Close active pane/tab
                            if let Some(id) = state.tabs.active_pane_id() {
                                if !state.tabs.close_pane(id) {
                                    PostQuitMessage(0);
                                    return LRESULT(0);
                                }
                                state.sync_pane_sizes();
                                state.request_paint();
                            }
                            return LRESULT(0);
                        }
                        0x46 => {
                            // Ctrl+Shift+F: Scrollback search
                            state.palette_open = false;
                            state.search_open = true;
                            state.run_search();
                            return LRESULT(0);
                        }
                        0x50 => {
                            // Ctrl+Shift+P: Command Palette
                            state.search_open = false;
                            state.palette_open = true;
                            state.palette_query.clear();
                            state.palette_selected = 0;
                            state.request_paint();
                            return LRESULT(0);
                        }
                        _ => {}
                    }
                }

                // Alt+Arrows: Navigate between split panes without mouse
                if alt && !ctrl && !shift && matches!(vk, 0x25..=0x28) {
                    let (dx, dy) = match vk {
                        0x25 => (-1, 0),
                        0x27 => (1, 0),
                        0x26 => (0, -1),
                        0x28 => (0, 1),
                        _ => (0, 0),
                    };
                    let area = state.renderer.terminal_area(state.drawer_open);
                    if state.tabs.focus_neighbor(area, dx, dy) {
                        state.request_paint();
                        return LRESULT(0);
                    }
                }

                if alt && shift {
                    match vk {
                        0x44 => {
                            // Alt+Shift+D: Split horizontal
                            state.split_pane(SplitDir::Horizontal);
                            return LRESULT(0);
                        }
                        0x53 => {
                            // Alt+Shift+S: Split vertical
                            state.split_pane(SplitDir::Vertical);
                            return LRESULT(0);
                        }
                        _ => {}
                    }
                }

                if ctrl && !alt && !shift {
                    match vk {
                        0xBC => {
                            // Ctrl+, : Toggle live customization drawer
                            state.drawer_open = !state.drawer_open;
                            state.request_paint();
                            return LRESULT(0);
                        }
                        0xBB => {
                            // Ctrl+= : Zoom in
                            state.cfg.font_size = (state.cfg.font_size + 0.5).min(26.0);
                            state.apply_config_change(true);
                            return LRESULT(0);
                        }
                        0xBD => {
                            // Ctrl+- : Zoom out
                            state.cfg.font_size = (state.cfg.font_size - 0.5).max(8.0);
                            state.apply_config_change(true);
                            return LRESULT(0);
                        }
                        0x30 => {
                            // Ctrl+0 : Reset font size
                            state.cfg.font_size = 11.5;
                            state.apply_config_change(true);
                            return LRESULT(0);
                        }
                        0x09 => {
                            // Ctrl+Tab : Next tab
                            if !state.tabs.tabs.is_empty() {
                                state.tabs.active_tab = (state.tabs.active_tab + 1) % state.tabs.tabs.len();
                                state.sync_pane_sizes();
                                state.request_paint();
                            }
                            return LRESULT(0);
                        }
                        0x31..=0x39 => {
                            let idx = (vk - 0x31) as usize;
                            if idx < state.tabs.tabs.len() {
                                state.tabs.active_tab = idx;
                                state.sync_pane_sizes();
                                state.request_paint();
                                return LRESULT(0);
                            }
                        }
                        0x43 => {
                            // Ctrl+C: Copy if text selected, else SIGINT (0x03) like Linux!
                            if let Some(sel) = state.tabs.active_pane().and_then(|p| p.selected_text()).filter(|s| !s.is_empty()) {
                                set_clipboard_text(hwnd, &sel);
                                if let Some(p) = state.tabs.active_pane() {
                                    p.clear_selection();
                                }
                                state.request_paint();
                                return LRESULT(0);
                            }
                        }
                        _ => {}
                    }
                }

                // Shift+PgUp / Shift+PgDn scrollback
                if shift && !ctrl && !alt && (vk == 0x21 || vk == 0x22) {
                    if let Some(p) = state.tabs.active_pane() {
                        p.scroll_lines(if vk == 0x21 { 12 } else { -12 });
                        state.request_paint();
                    }
                    return LRESULT(0);
                }

                // Fish/Warp-style ghost-text prediction accept:
                // Tab (mid-word) / Right / End accepts full suggestion; Ctrl+Right accepts next word; Enter records command
                if !alt && !shift && (vk == 0x27 || vk == 0x23 || (vk == 0x09 && !ctrl)) {
                    if let Some(prefix) = state.tabs.active_pane().and_then(|p| p.current_command_prefix()) {
                        let tab_ok = vk != 0x09 || SuggestEngine::should_accept_on_tab(&prefix);
                        if tab_ok {
                            if let Some(ghost) = state.suggest.predict(&prefix).map(|s| s.to_string()) {
                                let accept = if ctrl && vk == 0x27 {
                                    SuggestEngine::next_word(&ghost)
                                } else if !ctrl {
                                    ghost.as_str()
                                } else {
                                    ""
                                };
                                if !accept.is_empty() {
                                    if let Some(p) = state.tabs.active_pane() {
                                        p.clear_selection();
                                        p.pty.write_bytes(accept.as_bytes());
                                    }
                                    state.cursor_visible = true;
                                    state.request_paint();
                                    return LRESULT(0);
                                }
                            }
                        }
                    }
                }
                if vk == 0x0D && !ctrl && !alt {
                    if let Some(cmd) = state.tabs.active_pane().and_then(|p| p.current_command_prefix()) {
                        state.suggest.record(&cmd);
                    }
                }

                let app_cursor = state
                    .tabs
                    .active_pane()
                    .map(|p| p.term.lock().mode().contains(alacritty_terminal::term::TermMode::APP_CURSOR))
                    .unwrap_or(false);

                if let Some(bytes) = encode_virtual_key(vk, ctrl, shift, alt, app_cursor) {
                    if let Some(p) = state.tabs.active_pane() {
                        p.clear_selection();
                        p.pty.write_bytes(&bytes);
                    }
                    state.cursor_visible = true;
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }

            WM_CHAR => {
                let code = wparam.0 as u16;
                // Ignore control chars already handled in WM_KEYDOWN
                if code < 0x20 || code == 0x7F {
                    return LRESULT(0);
                }
                let ch_opt = if (0xD800..=0xDBFF).contains(&code) {
                    state.pending_surrogate = Some(code);
                    None
                } else if (0xDC00..=0xDFFF).contains(&code) {
                    if let Some(hi) = state.pending_surrogate.take() {
                        char::decode_utf16([hi, code]).next().and_then(|r| r.ok())
                    } else {
                        None
                    }
                } else {
                    state.pending_surrogate = None;
                    char::from_u32(code as u32)
                };

                if let Some(ch) = ch_opt {
                    if state.palette_open {
                        state.palette_query.push(ch);
                        state.palette_selected = 0;
                        state.request_paint();
                    } else if let Some((_, ref mut buf)) = state.renaming_tab {
                        if buf.chars().count() < 24 {
                            buf.push(ch);
                        }
                        state.request_paint();
                    } else if state.search_open {
                        state.search_query.push(ch);
                        state.run_search();
                    } else {
                        let mut buf = [0u8; 4];
                        let s = ch.encode_utf8(&mut buf);
                        if let Some(p) = state.tabs.active_pane() {
                            p.clear_selection();
                            p.write_str(s);
                        }
                        state.cursor_visible = true;
                    }
                }
                LRESULT(0)
            }

            WM_PAINT => {
                let ghost = state.current_ghost_suffix();
                let palette_items: Vec<(String, String)> = if state.palette_open {
                    build_palette_entries(&state.cfg, &state.palette_query)
                        .into_iter()
                        .take(8)
                        .map(|(l, s, _)| (l, s))
                        .collect()
                } else {
                    Vec::new()
                };
                let renaming = state.renaming_tab.as_ref().map(|(i, s)| (*i, s.as_str()));
                let ov = OverlayState {
                    drawer_open: state.drawer_open,
                    is_maximized: state.is_maximized,
                    hover_hit: state.hover_hit,
                    cursor_visible: state.cursor_visible,
                    window_focused: state.window_focused,
                    ghost_suffix: ghost.as_deref(),
                    renaming_tab: renaming,
                    search_open: state.search_open,
                    search_query: &state.search_query,
                    search_matches: &state.search_matches,
                    search_active: state.search_active,
                    palette_open: state.palette_open,
                    palette_query: &state.palette_query,
                    palette_items: &palette_items,
                    palette_selected: state.palette_selected,
                };
                let animating = state.renderer.render(&state.tabs, &state.cfg, &ov) || state.win_anim.is_some();
                if animating && !state.anim_running {
                    let _ = SetTimer(Some(hwnd), TIMER_ANIM, 15, None);
                    state.anim_running = true;
                } else if !animating && state.anim_running {
                    let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                    state.anim_running = false;
                }
                let _ = ValidateRect(Some(hwnd), None);
                if let Some(t0) = state.bench_start {
                    if !state.bench_done {
                        state.bench_done = true;
                        let ms = t0.elapsed().as_millis();
                        let _ = std::fs::write(
                            std::env::temp_dir().join("kuro-bench.txt"),
                            format!("first_frame_ms={}\n", ms),
                        );
                    }
                }
                LRESULT(0)
            }

            WM_DESTROY => {
                state.save_window_geometry();
                let _ = KillTimer(Some(hwnd), TIMER_BLINK);
                let _ = KillTimer(Some(hwnd), TIMER_PRUNE);
                let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                PostQuitMessage(0);
                LRESULT(0)
            }

            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn main() {
    let start_instant = Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let mut profile_arg: Option<String> = None;
    let mut cwd_arg: Option<String> = None;
    let mut is_embedding = false;
    let mut is_bench = false;
    let mut open_settings = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" | "-p" if i + 1 < args.len() => {
                profile_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "--cwd" | "-d" if i + 1 < args.len() => {
                cwd_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "-Embedding" | "/Embedding" | "--embedding" => {
                is_embedding = true;
                i += 1;
            }
            "--bench-startup" => {
                is_bench = true;
                i += 1;
            }
            "--settings" => {
                open_settings = true;
                i += 1;
            }
            "--register-jumplist" => {
                jumplist::register_jumplist_and_shortcuts();
                return;
            }
            "--install-context-menu" => {
                install_context_menu();
                return;
            }
            "--uninstall-context-menu" => {
                uninstall_context_menu();
                return;
            }
            other => {
                if cwd_arg.is_none() && !other.starts_with('-') && std::path::Path::new(other).is_dir() {
                    cwd_arg = Some(other.to_string());
                }
                i += 1;
            }
        }
    }

    jumplist::set_process_appid();
    let _ = std::thread::Builder::new()
        .name("kuro-jumplist".into())
        .spawn(|| jumplist::register_jumplist_and_shortcuts());

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let cfg = Config::load_or_create();
        let hinstance = GetModuleHandleW(None).unwrap();
        let class_name = to_wide("KuroTerminalWindowClass");
        let icon_res = PCWSTR(1 as *const u16);
        let h_icon = LoadIconW(Some(hinstance.into()), icon_res).unwrap_or_default();
        let h_icon_sm = LoadImageW(Some(hinstance.into()), icon_res, IMAGE_ICON, 16, 16, LR_SHARED)
            .map(|h| HICON(h.0))
            .unwrap_or(h_icon);

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            hIcon: h_icon,
            hIconSm: h_icon_sm,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let title = to_wide("Kuro");
        // Restore saved window position/size if still on an active monitor, else crisp defaults
        let default_w = ((cfg.initial_cols as f32 * 9.5 + cfg.padding_x * 2.0) * 1.15) as i32;
        let default_h = ((cfg.initial_rows as f32 * 22.0 + TITLEBAR_H + cfg.padding_y * 2.0) * 1.15) as i32;
        let (win_x, win_y, win_w, win_h) = match (cfg.window_x, cfg.window_y, cfg.window_w, cfg.window_h) {
            (Some(x), Some(y), Some(w), Some(h)) if w >= 560 && h >= 340 => {
                let center = POINT { x: x + w / 2, y: y + h / 2 };
                if !MonitorFromPoint(center, MONITOR_DEFAULTTONULL).is_invalid() {
                    (x, y, w.clamp(560, 3840), h.clamp(340, 2160))
                } else {
                    (160, 90, default_w.clamp(720, 1800), default_h.clamp(460, 1200))
                }
            }
            _ => (160, 90, default_w.clamp(720, 1800), default_h.clamp(460, 1200)),
        };

        let hwnd = CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
            win_x,
            win_y,
            win_w,
            win_h,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .expect("CreateWindowExW failed");

        DragAcceptFiles(hwnd, true);
        apply_dwm_style(hwnd, cfg.backdrop);

        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let renderer = Renderer::new(
            hwnd,
            (rc.right - rc.left).max(64) as u32,
            (rc.bottom - rc.top).max(64) as u32,
            dpi,
            &cfg,
        )
        .expect("Direct2D Renderer init failed");

        let (handoff_tx, handoff_rx): (Sender<HandoffSession>, Receiver<HandoffSession>) = channel();
        let handoff_server = HandoffServer::start(hwnd, handoff_tx);

        // Live hot-reload watcher for ~/.config/kuro/config.toml
        let hwnd_watch = hwnd.0 as usize;
        let watcher = (|| {
            let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(ev) = res {
                    if ev.kind.is_modify() || ev.kind.is_create() {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_watch as *mut _)),
                            WM_KURO_CONFIG_RELOAD,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            })
            .ok()?;
            if let Some(dir) = Config::config_path().parent() {
                let _ = w.watch(dir, RecursiveMode::NonRecursive);
            }
            Some(w)
        })();

        let state = Box::new(AppState {
            hwnd,
            cfg,
            renderer,
            tabs: TabManager::new(),
            suggest: SuggestEngine::load(),
            drawer_open: open_settings,
            is_maximized: false,
            normal_rect: None,
            win_anim: None,
            in_size_move: false,
            renaming_tab: None,
            search_open: false,
            search_query: String::new(),
            search_matches: Vec::new(),
            search_active: 0,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            last_click_time: Instant::now() - std::time::Duration::from_secs(10),
            last_click_pos: (0.0, 0.0),
            click_streak: 0,
            hover_hit: UiHit::None,
            selecting: false,
            cursor_visible: true,
            window_focused: true,
            anim_running: false,
            wake_pending: Arc::new(AtomicBool::new(false)),
            pending_surrogate: None,
            handoff_rx,
            _handoff_server: handoff_server,
            _watcher: watcher,
            bench_start: if is_bench { Some(start_instant) } else { None },
            bench_done: false,
        });

        let state_ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

        if !is_embedding {
            (*state_ptr).spawn_tab(profile_arg.as_deref(), cwd_arg.as_deref());
        }

        let _ = SetTimer(Some(hwnd), TIMER_BLINK, 540, None);
        let _ = SetTimer(Some(hwnd), TIMER_PRUNE, 400, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = InvalidateRect(Some(hwnd), None, false);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        drop(Box::from_raw(state_ptr));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_rect_endpoints_and_cubic_ease_out() {
        let a = RECT { left: 100, top: 80, right: 1100, bottom: 780 };
        let b = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let r0 = lerp_rect(a, b, 0.0);
        assert_eq!((r0.left, r0.top, r0.right, r0.bottom), (100, 80, 1100, 780));
        let r1 = lerp_rect(a, b, 1.0);
        assert_eq!((r1.left, r1.top, r1.right, r1.bottom), (0, 0, 1920, 1040));
        // Cubic ease-out at t=0.5 reaches 87.5% progress
        let r_mid = lerp_rect(a, b, 0.5);
        assert!(r_mid.left < 20 && r_mid.right > 1750);
    }

    #[test]
    fn palette_filters_commands_and_themes() {
        let cfg = Config::default();
        let themes = build_palette_entries(&cfg, "teto");
        assert!(themes.iter().any(|(l, _, _)| l.contains("Teto Rose")));
        let splits = build_palette_entries(&cfg, "split");
        assert_eq!(splits.len(), 2);
    }
}
