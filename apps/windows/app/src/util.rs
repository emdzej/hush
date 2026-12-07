//! Small Win32 helpers: wide strings, DPI, monitors, and information about the foreground window.

use hush_win_core::geometry::{Point, Rect};
use std::ptr::{null, null_mut};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, SetProcessDpiAwarenessContext, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, GUITHREADINFO,
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

/// Per-monitor DPI awareness (v2), so every coordinate we see and use is a physical pixel.
/// The user's Windows display language as a locale name ("pl-PL", "en-US").
pub fn ui_language() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 { return String::new(); }
    String::from_utf16_lossy(&buf[..(n - 1) as usize])
}

pub fn init_dpi() {
    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 is the handle value -4.
    unsafe { SetProcessDpiAwarenessContext(-4isize as _) };
}

/// A monitor's work area (screen minus taskbar) in physical pixels, and its DPI.
#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub work: Rect,
    pub dpi: u32,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(hmon: HMONITOR, _dc: HDC, _r: *mut RECT, data: LPARAM) -> BOOL {
        let out = &mut *(data as *mut Vec<Monitor>);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut info) != 0 {
            let (mut dx, mut dy) = (96u32, 96u32);
            GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            out.push(Monitor { work: rect(info.rcWork), dpi: dx.max(96) });
        }
        TRUE
    }
    let mut v: Vec<Monitor> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), &mut v as *mut Vec<Monitor> as LPARAM) };
    v
}

pub fn pointer() -> Option<Point> {
    let mut p = unsafe { std::mem::zeroed() };
    (unsafe { GetCursorPos(&mut p) } != 0).then(|| Point { x: p.x, y: p.y })
}

/// Everything the popup wants to know about the window the user is typing in.
#[derive(Clone, Debug, Default)]
pub struct Front {
    pub hwnd: usize,
    pub caret: Option<Rect>,
    pub element: Option<Rect>,
    pub window: Option<Rect>,
    pub title: Option<String>,
    pub app: Option<String>,
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn window_title(hwnd: HWND) -> Option<String> {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    (n > 0).then(|| from_wide(&buf))
}

pub fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        windows_sys::Win32::Foundation::CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let path = from_wide(&buf[..len as usize]);
        path.rsplit(['\\', '/']).next().map(|f| f.trim_end_matches(".exe").trim_end_matches(".EXE").to_owned())
    }
}

/// Look at the foreground window: its caret (if it reports one), the focused control, the window itself,
/// the title and the process name.
pub fn inspect_front() -> Front {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return Front::default();
        }
        let mut pid = 0u32;
        let tid = GetWindowThreadProcessId(hwnd, &mut pid);
        let mut f = Front { hwnd: hwnd as usize, title: window_title(hwnd), app: process_name(pid), ..Default::default() };

        let mut wr: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut wr) != 0 {
            f.window = Some(rect(wr));
        }

        let mut gi: GUITHREADINFO = std::mem::zeroed();
        gi.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(tid, &mut gi) != 0 {
            // rcCaret is in client coordinates of hwndCaret.
            if !gi.hwndCaret.is_null() {
                let mut tl = windows_sys::Win32::Foundation::POINT { x: gi.rcCaret.left, y: gi.rcCaret.top };
                let mut br = windows_sys::Win32::Foundation::POINT { x: gi.rcCaret.right, y: gi.rcCaret.bottom };
                if ClientToScreen(gi.hwndCaret, &mut tl) != 0 && ClientToScreen(gi.hwndCaret, &mut br) != 0 {
                    f.caret = Some(Rect::new(tl.x, tl.y, br.x, br.y));
                }
            }
            if !gi.hwndFocus.is_null() {
                let mut er: RECT = std::mem::zeroed();
                if GetWindowRect(gi.hwndFocus, &mut er) != 0 {
                    f.element = Some(rect(er));
                }
            }
        }
        f
    }
}

pub use hush_win_core::geometry::Rect as RectPx;

/// True when the foreground window is `top` or one of its children.
/// The top-level window `hwnd` belongs to.
pub fn root(hwnd: HWND) -> HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
    let r = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if r.is_null() { hwnd } else { r }
}

pub fn foreground_root_is(top: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
    let fg = foreground();
    !fg.is_null() && unsafe { GetAncestor(fg, GA_ROOT) } == top
}
