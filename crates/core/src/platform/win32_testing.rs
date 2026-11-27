//! A real captioned window for integration and end-to-end tests. It runs on
//! its own thread with a message loop, so calls from the test thread behave
//! like calls into another app's window. (Unused code is stripped from the
//! release build.)

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostMessageW, RegisterClassW,
    TranslateMessage, WINDOW_EX_STYLE, WM_CLOSE, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::platform::WindowId;

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, wp, lp) }
}

pub struct TestWindow {
    pub id: WindowId,
    thread: Option<thread::JoinHandle<()>>,
}

impl TestWindow {
    /// A 640x400 captioned window at (200, 200) titled `title`.
    pub fn new(title: &str) -> Self {
        let (tx, rx) = mpsc::channel();
        let title = HSTRING::from(title);
        let thread = thread::spawn(move || unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None).unwrap();
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: w!("BorderlessTestWindow"),
                ..Default::default()
            };
            RegisterClassW(&class); // fails harmlessly if already registered
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0x100),
                w!("BorderlessTestWindow"),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                200,
                200,
                640,
                400,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .unwrap();
            tx.send(WindowId(h.0 as isize)).unwrap();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_CLOSE {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
        let id = rx.recv_timeout(Duration::from_secs(5)).expect("test window didn't open");
        Self { id, thread: Some(thread) }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.id.0 as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
