// Release builds have no console window; debug builds keep one for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("Borderless only runs on Windows. Build it with: scripts/win.sh build");
}

#[cfg(windows)]
mod engine_thread;
#[cfg(windows)]
mod single_instance;

#[cfg(windows)]
slint::include_modules!();

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use borderless_core::platform::WindowApi;
    use borderless_core::platform::win32::Win32Api;
    use engine_thread::{Command, Event};
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };

    // Real pixels on every monitor, so rects never drift from DPI scaling.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let data_dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Borderless");
    let _log_guard = init_logging(&data_dir.join("logs"));

    let Some(_instance) = single_instance::acquire() else {
        tracing::info!("another instance is already running");
        return Ok(());
    };
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");

    let (tx, rx) = crossbeam_channel::unbounded::<Command>();
    let tray = Tray::new()?;

    // Engine thread; its events are marshalled back onto the UI thread
    // (like Dispatcher.Invoke in WPF).
    let ui = tray.as_weak();
    let state_path = data_dir.join("state.json");
    let engine = std::thread::Builder::new()
        .name("engine".into())
        .spawn(move || {
            engine_thread::run(rx, state_path, move |event| {
                let ui = ui.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(tray) = ui.upgrade() else { return };
                    match event {
                        Event::BorderlessCount(n) => tray.set_borderless_count(n as i32),
                        // Toast notifications arrive in a later milestone.
                        Event::Notice(notice) => tracing::warn!(?notice, "notice"),
                    }
                });
            });
        })?;

    {
        let tx = tx.clone();
        tray.on_restore_all(move || {
            let _ = tx.send(Command::RestoreAll);
        });
    }
    tray.on_quit(|| {
        let _ = slint::quit_event_loop();
    });

    // Ctrl+Alt+F (configurable in milestone 2). The manager must live on this
    // thread, whose event loop delivers the hotkey messages.
    let hotkeys = GlobalHotKeyManager::new()?;
    let toggle = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyF);
    if let Err(e) = hotkeys.register(toggle) {
        tracing::error!(error = %e, "couldn't register Ctrl+Alt+F (is another app using it?)");
    }
    let toggle_id = toggle.id();
    {
        let tx = tx.clone();
        let last_press = AtomicU64::new(0);
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.id != toggle_id || e.state != HotKeyState::Pressed {
                return;
            }
            // Debounce: ignore key repeat and rapid double presses.
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            if now.saturating_sub(last_press.swap(now, Ordering::Relaxed)) < 300 {
                return;
            }
            if let Some(w) = Win32Api.foreground() {
                let _ = tx.send(Command::Toggle(w));
            }
        }));
    }

    slint::run_event_loop_until_quit()?;

    tracing::info!("exiting");
    let _ = tx.send(Command::Shutdown { restore: true });
    let _ = engine.join();
    drop(hotkeys);
    Ok(())
}

/// Log to a daily file under %LOCALAPPDATA%\Borderless\logs. The returned
/// guard flushes the log when dropped, so keep it alive for the whole run.
#[cfg(windows)]
fn init_logging(dir: &std::path::Path) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    std::fs::create_dir_all(dir).ok()?;
    let (writer, guard) =
        tracing_appender::non_blocking(tracing_appender::rolling::daily(dir, "borderless.log"));
    let level = if cfg!(debug_assertions) {
        tracing::Level::DEBUG
    } else {
        tracing::Level::INFO
    };
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_max_level(level)
        .init();
    Some(guard)
}
