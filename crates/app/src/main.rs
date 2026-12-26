// A tray app: no console window. Logs go to %LOCALAPPDATA%\Borderless\logs.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("Borderless only runs on Windows. Build it with: scripts/win.sh build");
}

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod engine_thread;
#[cfg(windows)]
mod hotkeys;
#[cfg(windows)]
mod ipc;
#[cfg(windows)]
mod notify;
#[cfg(windows)]
mod paths;
#[cfg(windows)]
mod single_instance;
#[cfg(windows)]
mod startup_os;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    use borderless_core::command::{self, Command};
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };

    // Real pixels on every monitor, so rects never drift from DPI scaling.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let cli = match command::parse_args(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(e) => {
            win::message_box(&e);
            std::process::exit(2);
        }
    };

    // Elevated helper runs: create/delete the "run as administrator" task.
    if cli.install_task || cli.remove_task {
        let name = paths::startup_name(&paths::instance_name());
        let user = cli.task_user.unwrap_or_else(win::user_name);
        let result = if cli.install_task {
            startup_os::create_task(&name, &user)
        } else {
            startup_os::delete_task(&name)
        };
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }

    // Restarting as administrator: let the old instance finish first.
    if let Some(pid) = cli.after_pid {
        win::wait_for_pid(pid, 15_000);
    }

    let paths = paths::Paths::detect();
    let _log_guard = init_logging(&paths.logs_dir());
    let instance = paths::instance_name();

    let Some(_lock) = single_instance::acquire(&instance) else {
        // Already running: hand our command to it.
        let cmd = match (&cli.command, cli.autostart) {
            (Some(c), _) => Some(c.clone()),
            (None, true) => None,
            (None, false) => Some(Command::ShowSettings),
        };
        if let Some(cmd) = cmd
            && !ipc::send(&instance, &cmd)
        {
            tracing::warn!(?cmd, "the running instance didn't accept the command");
            std::process::exit(1);
        }
        return;
    };
    if cli.command == Some(Command::Quit) {
        return; // nothing to quit
    }

    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");
    if let Err(e) = app::App::start(paths, cli.command.clone(), cli.autostart) {
        win::message_box(&format!("Borderless couldn't start: {e}"));
        std::process::exit(1);
    }
    if let Err(e) = slint::run_event_loop_until_quit() {
        tracing::error!(error = %e, "event loop failed");
    }
    app::shutdown();
    tracing::info!("stopped");
}

/// Log to a daily file. The returned guard flushes the log when dropped,
/// so keep it alive for the whole run.
#[cfg(windows)]
fn init_logging(dir: &std::path::Path) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    std::fs::create_dir_all(dir).ok()?;
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("borderless.log")
        .max_log_files(14)
        .build(dir)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    let level = if cfg!(debug_assertions) { tracing::Level::DEBUG } else { tracing::Level::INFO };
    tracing_subscriber::fmt().with_writer(writer).with_ansi(false).with_max_level(level).init();
    // Without a console a crash would otherwise leave no trace.
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        tracing::error!(thread = thread.name().unwrap_or("?"), "crashed: {info}");
    }));
    Some(guard)
}
