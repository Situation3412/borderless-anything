//! Real-Windows integration tests. Run from WSL with:
//! `cargo xwin test -p borderless-core --target x86_64-pc-windows-msvc`
//! (WSL runs the produced .exe on Windows). Each test briefly shows a small window.
#![cfg(windows)]

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use borderless_core::platform::win32::Win32Api;
use borderless_core::platform::{WindowApi, WindowId, style};
use borderless_core::{Engine, EngineConfig, ToggleOutcome};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostMessageW,
    RegisterClassW, TranslateMessage, WINDOW_EX_STYLE, WM_CLOSE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    WS_VISIBLE,
};
use windows::core::w;

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, wp, lp) }
}

/// A captioned test window owned by its own thread with a message loop, so
/// calls from the test thread behave like calls into another app's window.
struct TestWindow {
    id: WindowId,
    thread: Option<thread::JoinHandle<()>>,
}

impl TestWindow {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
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
                w!("Borderless test"),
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
        let id = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("test window didn't open");
        Self {
            id,
            thread: Some(thread),
        }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.id.0 as *mut _)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[test]
fn borderless_round_trip_on_a_real_window() {
    let win = TestWindow::new();
    let api = Win32Api;
    let w = win.id;

    let style_before = api.style(w).unwrap();
    let rect_before = api.window_rect(w).unwrap();
    let visible_before = api.visible_bounds(w).expect("DWM frame bounds");
    assert_ne!(style_before & style::WS_CAPTION, 0);

    let mut engine = Engine::new(Win32Api, EngineConfig::default(), None);
    assert_eq!(engine.toggle(w), ToggleOutcome::MadeBorderless);

    assert_eq!(api.style(w).unwrap() & style::FRAME, 0, "frame removed");
    assert_eq!(
        api.window_rect(w).unwrap(),
        visible_before,
        "fills the old visible outline"
    );
    assert_eq!(
        api.client_rect(w).unwrap(),
        visible_before,
        "game area is the whole window"
    );

    assert_eq!(engine.toggle(w), ToggleOutcome::Restored);
    assert_eq!(api.style(w).unwrap(), style_before, "original style back");
    assert_eq!(
        api.window_rect(w).unwrap(),
        rect_before,
        "original rect back"
    );
}

#[test]
fn watcher_restrips_on_a_real_window() {
    let win = TestWindow::new();
    let api = Win32Api;
    let w = win.id;

    let mut engine = Engine::new(Win32Api, EngineConfig::default(), None);
    engine.toggle(w);
    let footprint = api.window_rect(w).unwrap();

    // Simulate a game putting its frame back.
    api.set_style(w, api.style(w).unwrap() | style::FRAME)
        .unwrap();
    api.refresh_frame(w).unwrap();
    assert!(engine.tick(0).is_empty());

    assert_eq!(api.style(w).unwrap() & style::FRAME, 0);
    assert_eq!(api.window_rect(w).unwrap(), footprint);
    engine.restore_all();
}

#[test]
fn process_name_and_foreground_work() {
    let win = TestWindow::new();
    let name = Win32Api.process_name(win.id).expect("process name");
    assert!(name.to_lowercase().ends_with(".exe"), "got {name}");
    assert!(Win32Api.foreground().is_some());
}
