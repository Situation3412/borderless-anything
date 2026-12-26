//! End-to-end tests: launch the real borderless.exe (an isolated instance with
//! its own data folder, no hotkeys, no notifications), then drive it from
//! outside through its command line, exactly as a user's shortcut or script
//! would, and check real windows. Run from WSL with `scripts/win.sh test -p borderless`.
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use borderless_core::geom::Rect;
use borderless_core::platform::win32::Win32Api;
use borderless_core::platform::win32_testing::TestWindow;
use borderless_core::platform::{WindowApi, WindowId, style};
use borderless_core::settings::{self, PresetId, Profile, ProfileId, Settings};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};

/// The app exe, as a path Windows can open (cargo gives a WSL path when
/// cross-compiling from WSL).
fn exe() -> PathBuf {
    let p = env!("CARGO_BIN_EXE_borderless");
    match (p.strip_prefix('/'), option_env!("WSL_DISTRO_NAME")) {
        (Some(rest), Some(distro)) => {
            PathBuf::from(format!(r"\\wsl.localhost\{distro}\{}", rest.replace('/', "\\")))
        }
        _ => PathBuf::from(p),
    }
}

struct Instance {
    name: String,
    dir: tempfile::TempDir,
    child: Option<Child>,
}

impl Instance {
    fn new(tag: &str, settings: &Settings) -> Self {
        let dir = tempfile::tempdir().unwrap();
        settings::save(&dir.path().join("settings").join("settings.json"), settings).unwrap();
        Self { name: format!("e2e-{tag}-{}", std::process::id()), dir, child: None }
    }

    fn command(&self) -> Command {
        let mut c = Command::new(exe());
        c.env("BORDERLESS_DATA_DIR", self.dir.path())
            .env("BORDERLESS_INSTANCE", &self.name)
            .env("BORDERLESS_NO_HOTKEYS", "1")
            .env("BORDERLESS_NO_DIALOGS", "1");
        c
    }

    fn start(&mut self) {
        let before = self.ready_count();
        self.child = Some(self.command().arg("--autostart").spawn().expect("launch borderless.exe"));
        wait_for("the app to be ready", || self.ready_count() > before);
    }

    fn logs(&self) -> String {
        let dir = self.dir.path().join("data").join("logs");
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .collect()
    }

    fn ready_count(&self) -> usize {
        self.logs().matches(" ready").count()
    }

    /// Run `borderless.exe <args>`, which forwards to the running instance.
    fn send(&self, args: &[&str]) {
        let status = self.command().args(args).status().unwrap();
        assert!(status.success(), "borderless.exe {args:?} failed: {status}\n{}", self.logs());
    }

    fn act(&self, action: &str, w: WindowId) {
        self.send(&["--action", action, "--window", &w.0.to_string()]);
    }

    fn state_file(&self) -> PathBuf {
        self.dir.path().join("data").join("state.json")
    }

    fn wait_exit(&mut self) {
        let mut child = self.child.take().expect("not running");
        let deadline = Instant::now() + Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "app didn't exit");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn kill(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if self.child.is_some() {
            let _ = self.command().arg("--quit").status();
            std::thread::sleep(Duration::from_millis(500));
            self.kill();
        }
    }
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn quiet_settings() -> Settings {
    let mut s = Settings::default();
    s.general.welcomed = true; // no settings window on start
    s.general.notifications = false;
    s
}

fn framed(w: WindowId) -> bool {
    Win32Api.style(w).unwrap() & style::FRAME != 0
}

fn dpi() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[test]
fn hotkey_actions_from_the_command_line() {
    dpi();
    let mut app = Instance::new("actions", &quiet_settings());
    app.start();
    let win = TestWindow::new("Borderless e2e: actions");
    let w = win.id;
    let api = Win32Api;
    let original = api.window_rect(w).unwrap();
    let outline = api.visible_bounds(w).unwrap();

    // Preset 1 (Borderless) by id: keeps the visible outline.
    app.act("preset:1", w);
    wait_for("borderless", || !framed(w));
    assert_eq!(api.window_rect(w).unwrap(), outline);
    let state = std::fs::read_to_string(app.state_file()).unwrap();
    assert!(state.contains("\"Borderless\""), "session saved: {state}");

    // Switch to fullscreen by name, then toggle it off again.
    let monitor = api.monitor_of(w).unwrap();
    app.act("preset:Borderless fullscreen", w);
    wait_for("fullscreen", || api.window_rect(w).unwrap() == monitor.bounds);
    app.act("preset:Borderless fullscreen", w);
    wait_for("restored", || framed(w));
    assert_eq!(api.window_rect(w).unwrap(), original);

    // Always on top on a plain window.
    app.act("topmost", w);
    wait_for("topmost", || api.is_topmost(w));
    app.act("topmost", w);
    wait_for("not topmost", || !api.is_topmost(w));

    // Restore all.
    app.act("preset:1", w);
    wait_for("borderless again", || !framed(w));
    app.send(&["--action", "restore-all"]);
    wait_for("restore all", || framed(w));
    assert_eq!(api.window_rect(w).unwrap(), original);

    // Quitting restores windows (restore-on-exit is on by default).
    app.act("preset:1", w);
    wait_for("borderless before quit", || !framed(w));
    app.send(&["--quit"]);
    app.wait_exit();
    assert!(framed(w), "restored on exit");
    assert_eq!(api.window_rect(w).unwrap(), original);
}

#[test]
fn black_out_and_cursor_lock_preset() {
    dpi();
    let mut app = Instance::new("centered", &quiet_settings());
    app.start();
    let win = TestWindow::new("Borderless e2e: centered");
    let w = win.id;
    let api = Win32Api;
    let monitor = api.monitor_of(w).unwrap();

    app.act("preset:Centered 16:9", w);
    wait_for("centered", || !framed(w));
    let r = api.window_rect(w).unwrap();
    let expected = borderless_core::geometry::resolve(
        &settings::SizeMode::Centered {
            size: settings::CenteredSize::Aspect { w: 16, h: 9 },
            within_work_area: false,
        },
        borderless_core::geometry::Measured { outline: r, client: r },
        monitor,
    );
    assert_eq!(r, expected);
    app.act("preset:Centered 16:9", w);
    wait_for("restored", || framed(w));
    // Always release the cursor, whatever the foreground window was.
    api.clip_cursor(None);
}

#[test]
fn restarts_pick_windows_back_up() {
    dpi();
    let mut s = quiet_settings();
    s.general.restore_on_exit = false;
    let mut app = Instance::new("restart", &s);
    app.start();
    let win = TestWindow::new("Borderless e2e: restart");
    let w = win.id;
    let original = Win32Api.window_rect(w).unwrap();

    app.act("preset:1", w);
    wait_for("borderless", || !framed(w));
    app.kill(); // a crash: nothing gets restored
    assert!(!framed(w));

    app.start();
    app.act("preset:1", w);
    wait_for("restored by the new instance", || framed(w));
    assert_eq!(Win32Api.window_rect(w).unwrap(), original);
}

#[test]
fn profiles_apply_when_a_window_opens() {
    dpi();
    // The test windows belong to this test binary's process.
    let probe = TestWindow::new("Borderless e2e: probe");
    let exe = Win32Api.process_name(probe.id).unwrap();
    drop(probe);

    let mut s = quiet_settings();
    s.profiles.push(Profile {
        id: ProfileId(1),
        name: "e2e".into(),
        exe,
        class_contains: Some("BorderlessTestWindow".into()),
        title_contains: Some("auto".into()),
        preset: PresetId(2),
        auto_apply: true,
        delay_ms: 200,
        wont_stay: false,
    });
    let mut app = Instance::new("profiles", &s);
    app.start();

    let other = TestWindow::new("Borderless e2e: not matching");
    let win = TestWindow::new("Borderless e2e: auto");
    let monitor = Win32Api.monitor_of(win.id).unwrap();
    wait_for("auto-applied fullscreen", || Win32Api.window_rect(win.id).unwrap() == monitor.bounds);
    assert!(framed(other.id), "title didn't match, so left alone");
    std::thread::sleep(Duration::from_millis(400));
    assert!(framed(other.id));
}

#[test]
fn second_launch_without_arguments_talks_to_the_first() {
    let mut app = Instance::new("second", &quiet_settings());
    app.start();
    // A bad argument is rejected without disturbing the running instance,
    // and without a dialog (a dialog would block, so it must exit promptly).
    let mut bad = app.command().args(["--action", "explode"]).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(st) = bad.try_wait().unwrap() {
            break st;
        }
        if Instant::now() > deadline {
            let _ = bad.kill();
            panic!("a bad argument blocked (a dialog was shown?)");
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(status.code(), Some(2));
    app.send(&["--action", "pause"]);
    app.send(&["--action", "pause"]);
    assert!(app.logs().contains("ready"));
}

fn settings_window(pid: u32) -> Option<WindowId> {
    Win32Api
        .top_level_windows()
        .into_iter()
        .filter(|w| Win32Api.title(*w).as_deref() == Some("Borderless settings"))
        .find(|w| {
            let mut owner = 0;
            let h = windows::Win32::Foundation::HWND(w.0 as *mut _);
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(h, Some(&mut owner));
            }
            owner == pid
        })
}

#[test]
fn opening_settings_again_brings_a_minimized_window_back() {
    use borderless_core::platform::ShowState;
    use windows::Win32::UI::WindowsAndMessaging::{SW_MINIMIZE, ShowWindow};
    let mut app = Instance::new("settings", &quiet_settings());
    app.start();
    let pid = app.child.as_ref().unwrap().id();
    app.send(&["--settings"]);
    wait_for("settings", || settings_window(pid).is_some());
    let w = settings_window(pid).unwrap();
    // Asked repeatedly: the window may still be finishing its own opening.
    wait_for("minimized", || {
        unsafe {
            let _ = ShowWindow(windows::Win32::Foundation::HWND(w.0 as *mut _), SW_MINIMIZE);
        }
        Win32Api.show_state(w) == ShowState::Minimized
    });
    app.send(&["--settings"]);
    wait_for("back from minimized", || Win32Api.show_state(w) == ShowState::Normal);
}

#[test]
fn repeated_manual_use_is_counted_per_window() {
    dpi();
    let mut app = Instance::new("usage", &quiet_settings());
    app.start();
    let settings_file = app.dir.path().join("settings").join("settings.json");
    let count = || settings::load(&settings_file).usage.first().map_or(0, |u| u.count);
    for n in 1..=3 {
        let win = TestWindow::new("Borderless e2e: usage");
        for _ in 0..2 {
            app.act("preset:1", win.id);
            wait_for("borderless", || !framed(win.id));
            app.act("preset:1", win.id);
            wait_for("restored", || framed(win.id));
        }
        wait_for("the count", || count() == n);
    }
    assert!(settings::load(&settings_file).suggestion().is_some());
}

#[allow(dead_code)]
fn unused(_: &Path, _: Rect) {}
