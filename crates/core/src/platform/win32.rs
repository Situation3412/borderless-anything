//! The real [`WindowApi`] over Win32 and DWM, via Microsoft's `windows` crate.
//!
//! `unsafe` blocks here are FFI calls (like P/Invoke in C#); each one is a
//! plain Win32 call with valid, local out-pointers.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_WINDOW_HANDLE, GetLastError, HWND, POINT, RECT,
    SetLastError, WIN32_ERROR,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE, DwmGetWindowAttribute,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsZoomed, SW_RESTORE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOREDRAW, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WINDOW_LONG_PTR_INDEX,
};
use windows::core::PWSTR;

use super::{ApiError, ApiResult, CornerPreference, ShowState, WindowApi, WindowId};
use crate::geom::Rect;

/// Stateless: every call goes straight to Windows.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32Api;

fn hwnd(w: WindowId) -> HWND {
    HWND(w.0 as *mut c_void)
}

fn rect_from(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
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
        match self.get_long(w, index)? {
            v if v == value => Ok(()),
            _ => Err(ApiError::AccessDenied),
        }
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
        let flags = SWP_FRAMECHANGED
            | SWP_NOACTIVATE
            | SWP_NOREDRAW
            | SWP_NOZORDER
            | SWP_NOMOVE
            | SWP_NOSIZE;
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
        Ok(Rect::new(
            origin.x,
            origin.y,
            r.right - r.left,
            r.bottom - r.top,
        ))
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
        unsafe {
            SetWindowPos(
                hwnd(w),
                None,
                r.x,
                r.y,
                r.w,
                r.h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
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
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd(w), Some(&mut pid)) };
        if pid == 0 {
            return None;
        }
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let result = unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
        };
        let _ = unsafe { CloseHandle(process) };
        result.ok()?;
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
    }

    fn set_corner_preference(&self, w: WindowId, pref: CornerPreference) {
        let value = pref as i32;
        // Fails harmlessly on Windows 10, which has no rounded corners.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd(w),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &value as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            )
        };
    }

    fn foreground(&self) -> Option<WindowId> {
        let h = unsafe { GetForegroundWindow() };
        (!h.is_invalid()).then_some(WindowId(h.0 as isize))
    }
}
