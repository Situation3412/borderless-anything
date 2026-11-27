//! The real [`WindowApi`] over Win32 and DWM, via Microsoft's `windows` crate.
//!
//! `unsafe` blocks here are FFI calls (like P/Invoke in C#); each one is a
//! plain Win32 call with valid, local out-pointers.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use std::sync::OnceLock;

use windows::Win32::Foundation::{
    COLORREF, CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_WINDOW_HANDLE, GetLastError, HWND, LPARAM,
    LRESULT, POINT, RECT, SetLastError, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE, DwmGetWindowAttribute,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, DeleteObject, EndPaint, EnumDisplayMonitors, FillRect,
    GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ClipCursor, CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, GWL_EXSTYLE, GWL_STYLE,
    GWLP_USERDATA, GetClassNameW, GetClientRect, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, MA_NOACTIVATE, RegisterClassExW, SW_HIDE, SW_RESTORE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOREDRAW, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WINDOW_LONG_PTR_INDEX, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{BOOL, PWSTR, w};

use super::{
    ApiError, ApiResult, BorderColor, CornerPreference, CurtainId, ShowState, WindowApi, WindowId, style,
};
use crate::geom::Rect;
use crate::geometry::Monitor;

/// Stateless: every call goes straight to Windows.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32Api;

fn hwnd(w: WindowId) -> HWND {
    HWND(w.0 as *mut c_void)
}

fn id(h: HWND) -> WindowId {
    WindowId(h.0 as isize)
}

fn rect_from(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// 0xRRGGBB -> Win32 COLORREF (0x00BBGGRR).
pub fn colorref(rgb: u32) -> COLORREF {
    let (r, g, b) = ((rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF);
    COLORREF(r | (g << 8) | (b << 16))
}

fn map_error(code: WIN32_ERROR) -> ApiError {
    match code {
        ERROR_ACCESS_DENIED => ApiError::AccessDenied,
        ERROR_INVALID_WINDOW_HANDLE => ApiError::Gone,
        other => ApiError::Other(format!("Win32 error {}", other.0)),
    }
}

fn map_core(e: windows::core::Error) -> ApiError {
    map_error(WIN32_ERROR::from_error(&e).unwrap_or(WIN32_ERROR(e.code().0 as u32)))
}

fn wide_text(buf: &[u16], len: i32) -> Option<String> {
    (len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn monitor_info(m: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(m, &mut info) }
        .as_bool()
        .then(|| Monitor { bounds: rect_from(info.rcMonitor), work: rect_from(info.rcWork) })
}

fn pid_of(w: WindowId) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd(w), Some(&mut pid)) };
    pid
}

/// Calls `f` for every top-level window.
fn each_top_level(mut f: impl FnMut(HWND)) {
    unsafe extern "system" fn cb(h: HWND, data: LPARAM) -> BOOL {
        let f = unsafe { &mut *(data.0 as *mut &mut dyn FnMut(HWND)) };
        f(h);
        BOOL(1)
    }
    let mut dynf: &mut dyn FnMut(HWND) = &mut f;
    let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut dynf as *mut _ as isize)) };
}

impl Win32Api {
    fn get_long(&self, w: WindowId, index: WINDOW_LONG_PTR_INDEX) -> ApiResult<u32> {
        if !self.is_window(w) {
            return Err(ApiError::Gone);
        }
        Ok(unsafe { GetWindowLongPtrW(hwnd(w), index) } as u32)
    }

    /// SetWindowLongPtr returns the previous value, which can legitimately be
    /// 0, so failure is detected by clearing and then checking the last error.
    fn set_long(&self, w: WindowId, index: WINDOW_LONG_PTR_INDEX, value: u32) -> ApiResult<()> {
        unsafe {
            SetLastError(WIN32_ERROR(0));
            let prev = SetWindowLongPtrW(hwnd(w), index, value as i32 as isize);
            let err = GetLastError();
            if prev == 0 && err.0 != 0 {
                return Err(map_error(err));
            }
        }
        // Cross-process, a denied change can "succeed" without effect; verify.
        // (The topmost bit can't be changed this way, so it's not compared.)
        let mask = if index == GWL_EXSTYLE { !style::WS_EX_TOPMOST } else { !0 };
        match self.get_long(w, index)? {
            v if v & mask == value & mask => Ok(()),
            _ => Err(ApiError::AccessDenied),
        }
    }

    fn set_dwm_u32(&self, w: WindowId, attr: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, v: u32) {
        // Fails harmlessly on Windows 10, which lacks these attributes.
        let _ = unsafe {
            DwmSetWindowAttribute(hwnd(w), attr, &v as *const u32 as *const c_void, size_of::<u32>() as u32)
        };
    }
}

impl WindowApi for Win32Api {
    fn is_window(&self, w: WindowId) -> bool {
        unsafe { IsWindow(Some(hwnd(w))) }.as_bool()
    }

    fn style(&self, w: WindowId) -> ApiResult<u32> {
        self.get_long(w, GWL_STYLE)
    }

    fn ex_style(&self, w: WindowId) -> ApiResult<u32> {
        self.get_long(w, GWL_EXSTYLE)
    }

    fn set_style(&self, w: WindowId, style: u32) -> ApiResult<()> {
        self.set_long(w, GWL_STYLE, style)
    }

    fn set_ex_style(&self, w: WindowId, ex_style: u32) -> ApiResult<()> {
        self.set_long(w, GWL_EXSTYLE, ex_style)
    }

    fn refresh_frame(&self, w: WindowId) -> ApiResult<()> {
        // No repaint here: the move that follows triggers the clean repaint.
        let flags = SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE;
        unsafe { SetWindowPos(hwnd(w), None, 0, 0, 0, 0, flags) }.map_err(map_core)
    }

    fn window_rect(&self, w: WindowId) -> ApiResult<Rect> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd(w), &mut r) }.map_err(map_core)?;
        Ok(rect_from(r))
    }

    fn client_rect(&self, w: WindowId) -> ApiResult<Rect> {
        let mut r = RECT::default();
        unsafe { GetClientRect(hwnd(w), &mut r) }.map_err(map_core)?;
        let mut origin = POINT::default();
        if !unsafe { ClientToScreen(hwnd(w), &mut origin) }.as_bool() {
            return Err(ApiError::Gone);
        }
        Ok(Rect::new(origin.x, origin.y, r.right - r.left, r.bottom - r.top))
    }

    fn visible_bounds(&self, w: WindowId) -> Option<Rect> {
        let mut r = RECT::default();
        unsafe {
            DwmGetWindowAttribute(
                hwnd(w),
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut r as *mut RECT as *mut c_void,
                size_of::<RECT>() as u32,
            )
        }
        .ok()?;
        Some(rect_from(r)).filter(|r| !r.is_empty())
    }

    fn move_window(&self, w: WindowId, r: Rect) -> ApiResult<()> {
        unsafe { SetWindowPos(hwnd(w), None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE) }
            .map_err(map_core)
    }

    fn show_state(&self, w: WindowId) -> ShowState {
        unsafe {
            if IsIconic(hwnd(w)).as_bool() {
                ShowState::Minimized
            } else if IsZoomed(hwnd(w)).as_bool() {
                ShowState::Maximized
            } else {
                ShowState::Normal
            }
        }
    }

    fn restore_show_state(&self, w: WindowId) {
        let _ = unsafe { ShowWindow(hwnd(w), SW_RESTORE) };
    }

    fn process_name(&self, w: WindowId) -> Option<String> {
        let pid = pid_of(w);
        if pid == 0 {
            return None;
        }
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let result = unsafe {
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
        };
        let _ = unsafe { CloseHandle(process) };
        result.ok()?;
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full).file_name().map(|n| n.to_string_lossy().into_owned())
    }

    fn class_name(&self, w: WindowId) -> Option<String> {
        let mut buf = [0u16; 256];
        let len = unsafe { GetClassNameW(hwnd(w), &mut buf) };
        wide_text(&buf, len)
    }

    fn title(&self, w: WindowId) -> Option<String> {
        let mut buf = [0u16; 512];
        let len = unsafe { GetWindowTextW(hwnd(w), &mut buf) };
        wide_text(&buf, len)
    }

    fn set_corner_preference(&self, w: WindowId, pref: CornerPreference) {
        self.set_dwm_u32(w, DWMWA_WINDOW_CORNER_PREFERENCE, pref as u32);
    }

    fn set_border_color(&self, w: WindowId, color: BorderColor) {
        let value = match color {
            BorderColor::Default => 0xFFFF_FFFF, // DWMWA_COLOR_DEFAULT
            BorderColor::None => 0xFFFF_FFFE,    // DWMWA_COLOR_NONE
            BorderColor::Rgb(rgb) => colorref(rgb).0,
        };
        self.set_dwm_u32(w, DWMWA_BORDER_COLOR, value);
    }

    fn is_topmost(&self, w: WindowId) -> bool {
        self.ex_style(w).is_ok_and(|ex| ex & style::WS_EX_TOPMOST != 0)
    }

    fn set_topmost(&self, w: WindowId, on: bool) -> ApiResult<()> {
        let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe { SetWindowPos(hwnd(w), Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }
            .map_err(map_core)?;
        if self.is_topmost(w) == on { Ok(()) } else { Err(ApiError::AccessDenied) }
    }

    fn foreground(&self) -> Option<WindowId> {
        let h = unsafe { GetForegroundWindow() };
        (!h.is_invalid()).then_some(id(h))
    }

    fn monitor_of(&self, w: WindowId) -> Option<Monitor> {
        if !self.is_window(w) {
            return None;
        }
        monitor_info(unsafe { MonitorFromWindow(hwnd(w), MONITOR_DEFAULTTONEAREST) })
    }

    fn monitors(&self) -> Vec<Monitor> {
        unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
            let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
            if let Some(info) = monitor_info(m) {
                list.push(info);
            }
            BOOL(1)
        }
        let mut list: Vec<Monitor> = Vec::new();
        let _ = unsafe { EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut list as *mut _ as isize)) };
        list
    }

    fn clip_cursor(&self, r: Option<Rect>) {
        let rect = r.map(|r| RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() });
        let _ = unsafe { ClipCursor(rect.as_ref().map(|r| r as *const RECT)) };
    }

    fn top_level_windows(&self) -> Vec<WindowId> {
        let mut out = Vec::new();
        each_top_level(|h| {
            if unsafe { IsWindowVisible(h) }.as_bool() {
                out.push(id(h));
            }
        });
        out
    }

    fn windows_of_process(&self, w: WindowId) -> Vec<WindowId> {
        let pid = pid_of(w);
        let mut out = Vec::new();
        if pid != 0 {
            each_top_level(|h| {
                if pid_of(id(h)) == pid {
                    out.push(id(h));
                }
            });
        }
        out
    }

    fn create_curtain(&self, rgb: u32) -> Option<CurtainId> {
        let instance = unsafe { GetModuleHandleW(None) }.ok()?;
        register_curtain_class()?;
        let h = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("Borderless.Curtain"),
                w!("Borderless curtain"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )
        }
        .ok()?;
        unsafe { SetWindowLongPtrW(h, GWLP_USERDATA, rgb as isize) };
        Some(CurtainId(h.0 as isize))
    }

    fn show_curtain(&self, c: CurtainId, r: Rect, below: WindowId) {
        // Inserting "after" the game puts the curtain directly beneath it.
        let _ = unsafe {
            SetWindowPos(
                HWND(c.0 as *mut c_void),
                Some(hwnd(below)),
                r.x,
                r.y,
                r.w,
                r.h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
    }

    fn hide_curtain(&self, c: CurtainId) {
        let _ = unsafe { ShowWindow(HWND(c.0 as *mut c_void), SW_HIDE) };
    }

    fn destroy_curtain(&self, c: CurtainId) {
        let _ = unsafe { DestroyWindow(HWND(c.0 as *mut c_void)) };
    }
}

fn register_curtain_class() -> Option<()> {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    let ok = *REGISTERED.get_or_init(|| unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            return false;
        };
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(curtain_proc),
            hInstance: instance.into(),
            lpszClassName: w!("Borderless.Curtain"),
            ..Default::default()
        };
        RegisterClassExW(&class) != 0
    });
    ok.then_some(())
}

/// Paints the curtain in its color and never takes focus when clicked.
unsafe extern "system" fn curtain_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let rgb = GetWindowLongPtrW(h, GWLP_USERDATA) as u32;
            let brush = CreateSolidBrush(colorref(rgb));
            FillRect(dc, &ps.rcPaint, brush);
            let _ = DeleteObject(brush.into());
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}
