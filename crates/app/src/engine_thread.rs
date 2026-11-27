//! The engine runs on its own thread: calls into other programs' windows can
//! block if a game is hung, and that must never freeze the tray or hotkeys.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use borderless_core::platform::win32::Win32Api;
use borderless_core::{Engine, EngineConfig, Notice, ToggleOutcome, WindowId};
use crossbeam_channel::{Receiver, RecvTimeoutError};

/// Requests from the UI thread (like messages posted to a C# worker).
pub enum Command {
    Toggle(WindowId),
    RestoreAll,
    Shutdown { restore: bool },
}

/// Updates sent back to the UI thread.
pub enum Event {
    BorderlessCount(usize),
    Notice(Notice),
}

const TICK: Duration = Duration::from_millis(100);
const IDLE: Duration = Duration::from_secs(3600);

pub fn run(commands: Receiver<Command>, state_path: PathBuf, emit: impl Fn(Event)) {
    let mut engine = Engine::new(Win32Api, EngineConfig::default(), Some(state_path));
    let start = Instant::now();
    let mut last_count = None;

    loop {
        // Only wake up every 100 ms while something is borderless.
        let wait = if engine.sessions().next().is_some() {
            TICK
        } else {
            IDLE
        };
        match commands.recv_timeout(wait) {
            Ok(Command::Toggle(w)) => match engine.toggle(w) {
                ToggleOutcome::Failed(notice) => emit(Event::Notice(notice)),
                outcome => tracing::debug!(window = %w, ?outcome, "toggle"),
            },
            Ok(Command::RestoreAll) => engine.restore_all(),
            Ok(Command::Shutdown { restore }) => {
                if restore {
                    engine.restore_all();
                }
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        for notice in engine.tick(start.elapsed().as_millis() as u64) {
            emit(Event::Notice(notice));
        }

        let count = engine.sessions().count();
        if last_count != Some(count) {
            last_count = Some(count);
            emit(Event::BorderlessCount(count));
        }
    }
}
