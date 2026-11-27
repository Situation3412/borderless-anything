//! Real-Windows integration tests. Run from WSL with `scripts/win.sh test -p borderless-core`
//! (WSL runs the produced .exe on Windows). Each test briefly shows a small window.
#![cfg(windows)]

use borderless_core::geom::Rect;
use borderless_core::platform::win32::{Win32Api, colorref};
use borderless_core::platform::win32_testing::TestWindow;
use borderless_core::platform::{WindowApi, style};
use borderless_core::settings::{PresetId, Settings};
use borderless_core::{Action, Engine, Outcome};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetClipCursor, GetWindow, IsWindowVisible};

fn dpi_aware() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn engine() -> Engine<Win32Api> {
    dpi_aware();
    Engine::new(Win32Api, Settings::default(), None)
}

fn toggle(e: &mut Engine<Win32Api>, w: borderless_core::WindowId, preset: u32) -> Outcome {
    e.run(Action::TogglePreset { preset: PresetId(preset) }, Some(w))
}

#[test]
fn borderless_round_trip_on_a_real_window() {
    let win = TestWindow::new("Borderless test: round trip");
    let api = Win32Api;
    let w = win.id;
    let mut engine = engine();

    let style_before = api.style(w).unwrap();
    let rect_before = api.window_rect(w).unwrap();
    let visible_before = api.visible_bounds(w).expect("DWM frame bounds");
    assert_ne!(style_before & style::WS_CAPTION, 0);

    assert_eq!(toggle(&mut engine, w, 1), Outcome::Applied);
    assert_eq!(api.style(w).unwrap() & style::FRAME, 0, "frame removed");
    assert_eq!(api.window_rect(w).unwrap(), visible_before, "fills the old visible outline");
    assert_eq!(api.client_rect(w).unwrap(), visible_before, "game area is the whole window");

    assert_eq!(toggle(&mut engine, w, 1), Outcome::Restored);
    assert_eq!(api.style(w).unwrap(), style_before, "original style back");
    assert_eq!(api.window_rect(w).unwrap(), rect_before, "original rect back");
}

#[test]
fn watcher_restrips_on_a_real_window() {
    let win = TestWindow::new("Borderless test: watcher");
    let api = Win32Api;
    let w = win.id;
    let mut engine = engine();
    toggle(&mut engine, w, 1);
    let footprint = api.window_rect(w).unwrap();

    // Simulate a game putting its frame back.
    api.set_style(w, api.style(w).unwrap() | style::FRAME).unwrap();
    api.refresh_frame(w).unwrap();
    assert!(engine.tick(0).is_empty());

    assert_eq!(api.style(w).unwrap() & style::FRAME, 0);
    assert_eq!(api.window_rect(w).unwrap(), footprint);
    engine.restore_all();
}

#[test]
fn fill_monitor_covers_the_whole_monitor() {
    let win = TestWindow::new("Borderless test: fullscreen");
    let api = Win32Api;
    let mut engine = engine();
    let monitor = api.monitor_of(win.id).expect("monitor");
    assert_eq!(toggle(&mut engine, win.id, 2), Outcome::Applied);
    assert_eq!(api.window_rect(win.id).unwrap(), monitor.bounds);
    assert_eq!(api.client_rect(win.id).unwrap(), monitor.bounds);
    engine.restore_all();
}

#[test]
fn window_details_and_monitors() {
    let win = TestWindow::new("Borderless test: details");
    let api = Win32Api;
    let name = api.process_name(win.id).expect("process name");
    assert!(name.to_lowercase().ends_with(".exe"), "got {name}");
    assert_eq!(api.class_name(win.id).as_deref(), Some("BorderlessTestWindow"));
    assert_eq!(api.title(win.id).as_deref(), Some("Borderless test: details"));
    assert!(api.foreground().is_some());

    dpi_aware();
    let monitors = api.monitors();
    assert!(!monitors.is_empty());
    let m = api.monitor_of(win.id).unwrap();
    assert!(monitors.contains(&m));
    assert!(m.work.w <= m.bounds.w && m.work.h <= m.bounds.h);

    assert!(api.top_level_windows().contains(&win.id));
    assert!(api.windows_of_process(win.id).contains(&win.id));
}

#[test]
fn always_on_top_toggles_and_restores() {
    let win = TestWindow::new("Borderless test: topmost");
    let api = Win32Api;
    assert!(!api.is_topmost(win.id));
    api.set_topmost(win.id, true).unwrap();
    assert!(api.is_topmost(win.id));

    // Style changes must not drop the topmost state.
    let mut engine = engine();
    toggle(&mut engine, win.id, 1);
    assert!(api.is_topmost(win.id));
    toggle(&mut engine, win.id, 1);
    assert!(api.is_topmost(win.id), "originally topmost, so still topmost");
    api.set_topmost(win.id, false).unwrap();
    assert!(!api.is_topmost(win.id));
}

#[test]
fn curtain_sits_directly_beneath_the_window() {
    let win = TestWindow::new("Borderless test: curtain");
    let api = Win32Api;
    let c = api.create_curtain(0x101010).expect("curtain");
    let curtain = HWND(c.0 as *mut _);
    let r = Rect::new(0, 0, 300, 200);
    api.show_curtain(c, r, win.id);
    unsafe {
        assert!(IsWindowVisible(curtain).as_bool());
        // Hidden helper windows (e.g. IME windows) can sit in between; the
        // first *visible* window beneath the game must be the curtain.
        let mut below = GetWindow(HWND(win.id.0 as *mut _), GW_HWNDNEXT).unwrap();
        while !IsWindowVisible(below).as_bool() {
            below = GetWindow(below, GW_HWNDNEXT).unwrap();
        }
        assert_eq!(below, curtain, "curtain is the next visible window down");
    }
    assert_eq!(api.window_rect(borderless_core::WindowId(c.0)).unwrap(), r);
    api.hide_curtain(c);
    assert!(!unsafe { IsWindowVisible(curtain) }.as_bool());
    api.destroy_curtain(c);
    assert!(!api.is_window(borderless_core::WindowId(c.0)));
}

#[test]
fn cursor_clip_is_applied_and_released() {
    let api = Win32Api;
    let mut before = RECT::default();
    unsafe { GetClipCursor(&mut before).unwrap() };
    let r = Rect::new(100, 100, 400, 300);
    api.clip_cursor(Some(r));
    let mut now = RECT::default();
    unsafe { GetClipCursor(&mut now).unwrap() };
    api.clip_cursor(None);
    assert_eq!((now.left, now.top, now.right, now.bottom), (100, 100, 500, 400));
    let mut after = RECT::default();
    unsafe { GetClipCursor(&mut after).unwrap() };
    assert_eq!(
        (after.left, after.top, after.right, after.bottom),
        (before.left, before.top, before.right, before.bottom)
    );
}

#[test]
fn colorref_conversion() {
    assert_eq!(colorref(0x112233).0, 0x332211);
    assert_eq!(colorref(0xFF0000).0, 0x0000FF);
}
