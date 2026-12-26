//! The engine runs on its own thread with its own Win32 message loop:
//! - calls into other programs' windows can block if a game is hung, and that
//!   must never freeze the tray, hotkeys or settings window;
//! - the window-event hooks (foreground changes, new windows) and the
//!   black-out curtains need a message loop on the thread that owns them.

use std::cell::RefCell;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use borderless_core::diag::Recorder;
use borderless_core::platform::WindowApi;
use borderless_core::platform::win32::Win32Api;
use borderless_core::settings::{Action, PresetId, Settings};
use borderless_core::styler;
use borderless_core::{Engine, Notice, Outcome, Rect, SessionSummary, Skip, WindowId, WindowInfo};
use crossbeam_channel::{Receiver, Sender};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, GA_ROOT, GetAncestor, MSG,
    MsgWaitForMultipleObjects, PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostThreadMessageW, QS_ALLINPUT,
    TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
};

/// Requests from the UI thread.
pub enum ToEngine {
    Run(Action, Option<WindowId>),
    Restore(WindowId),
    Settings(Settings),
    /// Record the foreground window's changes, starting after a delay.
    RecordDiag,
    /// Capture the foreground window's spot for a preset, after a delay.
    CaptureSpot(PresetId),
    Shutdown {
        restore: bool,
    },
}

/// Updates for the UI thread.
pub enum FromEngine {
    Sessions(Vec<SessionSummary>),
    Paused(bool),
    Notice(Notice),
    SaveProfile(WindowInfo),
    DiagStatus(String),
    SpotCaptured(PresetId, Rect),
    /// The user made a window borderless with this preset.
    Applied(String, PresetId, WindowId),
    /// An action did nothing, and why.
    Skipped(Option<String>, Skip),
    /// The engine died (it's in the log). Open windows are in the state file.
    Crashed,
}

pub struct EngineHandle {
    tx: Sender<ToEngine>,
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn send(&self, msg: ToEngine) {
        let _ = self.tx.send(msg);
        // Wake the engine's message loop.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_APP, WPARAM(0), LPARAM(0)) };
    }

    /// Wait for the engine to finish, but not forever: a hung game can block
    /// it. False if it was still busy.
    pub fn join(&mut self, timeout: Duration) -> bool {
        let Some(j) = self.join.take() else { return true };
        let deadline = Instant::now() + timeout;
        while !j.is_finished() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = j.join();
        true
    }
}

const COUNTDOWN_MS: u64 = 3000;
const RECORD_MS: u64 = 10_000;
const RECORD_POLL_MS: u64 = 10;

#[derive(Clone, Copy)]
enum Hooked {
    Foreground,
    Shown(WindowId),
}

thread_local! {
    static HOOKED: RefCell<Vec<Hooked>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn on_win_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _: u32,
    _: u32,
) {
    // Only whole windows (OBJID_WINDOW, CHILDID_SELF).
    if id_object != 0 || id_child != 0 || hwnd.is_invalid() {
        return;
    }
    let item = match event {
        EVENT_SYSTEM_FOREGROUND => Hooked::Foreground,
        EVENT_OBJECT_SHOW if unsafe { GetAncestor(hwnd, GA_ROOT) } == hwnd => {
            Hooked::Shown(WindowId(hwnd.0 as isize))
        }
        _ => return,
    };
    HOOKED.with(|h| h.borrow_mut().push(item));
}

enum Diag {
    Waiting { due: u64 },
    Recording { rec: Recorder, until: u64 },
}

pub fn spawn(
    settings: Settings,
    state_path: PathBuf,
    logs_dir: PathBuf,
    emit: impl Fn(FromEngine) + Send + 'static,
) -> EngineHandle {
    let (tx, rx) = crossbeam_channel::unbounded();
    let (id_tx, id_rx) = std::sync::mpsc::channel();
    let join = std::thread::Builder::new()
        .name("engine".into())
        .spawn(move || {
            // Create this thread's message queue before anyone posts to it.
            let mut msg = MSG::default();
            unsafe {
                let _ = PeekMessageW(&mut msg, None, WM_APP, WM_APP, PM_NOREMOVE);
            }
            let _ = id_tx.send(unsafe { GetCurrentThreadId() });
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run(settings, state_path, logs_dir, rx, &emit);
            }));
            if result.is_err() {
                Win32Api.clip_cursor(None); // never leave the mouse trapped
                emit(FromEngine::Crashed);
            }
        })
        .expect("couldn't start the engine thread");
    let thread_id = id_rx.recv().expect("engine thread died at startup");
    EngineHandle { tx, thread_id, join: Some(join) }
}

/// Keep the ten newest recordings (their names sort by time).
fn prune_recordings(dir: &std::path::Path) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("window-recording-")))
        .collect();
    files.sort();
    for f in files.iter().rev().skip(10) {
        let _ = std::fs::remove_file(f);
    }
}

fn run(
    settings: Settings,
    state_path: PathBuf,
    logs_dir: PathBuf,
    rx: Receiver<ToEngine>,
    emit: impl Fn(FromEngine),
) {
    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u64;
    let mut engine = Engine::new(Win32Api, settings, Some(state_path));
    engine.scan_existing(now());

    let hooks = unsafe {
        [
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_win_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            ),
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                None,
                Some(on_win_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ),
        ]
    };

    let mut diag: Option<Diag> = None;
    let mut captures: Vec<(PresetId, u64)> = Vec::new();
    let mut last_sessions: Option<Vec<SessionSummary>> = None;
    let mut last_paused = None;
    let mut next_tick = engine.next_wakeup(now());

    'outer: loop {
        // Sleep until a message, a command, or the next thing that's due.
        let t = now();
        let mut wake = next_tick;
        let diag_due = match &diag {
            Some(Diag::Waiting { due }) => Some(*due),
            Some(Diag::Recording { .. }) => Some(t + RECORD_POLL_MS),
            None => None,
        };
        for due in diag_due.into_iter().chain(captures.iter().map(|c| c.1)) {
            wake = Some(wake.map_or(due, |w| w.min(due)));
        }
        let timeout = wake.map_or(u32::MAX, |w| w.saturating_sub(t).min(3_600_000) as u32);
        unsafe {
            MsgWaitForMultipleObjects(None, false, timeout, QS_ALLINPUT);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let t = now();

        // Window events from the hooks.
        let hooked: Vec<Hooked> = HOOKED.with(|h| std::mem::take(&mut *h.borrow_mut()));
        for h in hooked {
            match h {
                Hooked::Foreground => engine.refresh_extras(),
                Hooked::Shown(w) => engine.window_shown(w, t),
            }
        }

        // Commands from the UI.
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                ToEngine::Run(action, target) => {
                    let target = target.or_else(|| Win32Api.foreground());
                    match engine.run(action, target) {
                        Outcome::Applied => {
                            if let (Action::TogglePreset { preset }, Some(w)) = (action, target)
                                && let Some(exe) = Win32Api.process_name(w)
                            {
                                emit(FromEngine::Applied(exe, preset, w));
                            }
                        }
                        Outcome::Skipped { exe, reason } => emit(FromEngine::Skipped(exe, reason)),
                        Outcome::Failed(n) => emit(FromEngine::Notice(n)),
                        Outcome::SaveProfile(info) => emit(FromEngine::SaveProfile(info)),
                        outcome => tracing::debug!(?action, ?outcome, "action"),
                    }
                }
                ToEngine::Restore(w) => {
                    engine.restore(w);
                }
                ToEngine::Settings(s) => engine.set_settings(s),
                ToEngine::RecordDiag => {
                    diag = Some(Diag::Waiting { due: t + COUNTDOWN_MS });
                    emit(FromEngine::DiagStatus(
                        "Switch to the game now — recording starts in 3 seconds…".into(),
                    ));
                }
                ToEngine::CaptureSpot(id) => captures.push((id, t + COUNTDOWN_MS)),
                ToEngine::Shutdown { restore } => {
                    if restore {
                        engine.restore_all();
                    } else {
                        engine.release_extras();
                    }
                    break 'outer;
                }
            }
        }

        // Spot captures that are due.
        let (due, later): (Vec<_>, Vec<_>) = captures.drain(..).partition(|c| c.1 <= t);
        captures = later;
        for (id, _) in due {
            let rect = Win32Api.foreground().and_then(|w| match engine.session(w) {
                Some(s) => Some(s.footprint),
                None => styler::visible_outline(&Win32Api, w).ok(),
            });
            if let Some(r) = rect {
                emit(FromEngine::SpotCaptured(id, r));
            }
        }

        // The window recorder.
        diag = match diag.take() {
            Some(Diag::Waiting { due }) if due <= t => match Win32Api.foreground() {
                Some(w) => {
                    let name = Win32Api.process_name(w).unwrap_or_else(|| "the window".into());
                    emit(FromEngine::DiagStatus(format!("Recording {name} for 10 seconds…")));
                    Some(Diag::Recording {
                        rec: Recorder::start(&Win32Api, w, t, RECORD_MS),
                        until: t + RECORD_MS,
                    })
                }
                None => None,
            },
            Some(Diag::Recording { mut rec, until }) => {
                if rec.poll(&Win32Api, t) && t < until {
                    Some(Diag::Recording { rec, until })
                } else {
                    let file = logs_dir.join(format!(
                        "window-recording-{}.log",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or_default()
                    ));
                    let status = match std::fs::create_dir_all(&logs_dir)
                        .and_then(|_| std::fs::write(&file, rec.finish()))
                    {
                        Ok(()) => format!(
                            "Saved {} in the logs folder.",
                            file.file_name().unwrap().to_string_lossy()
                        ),
                        Err(e) => format!("Couldn't save the recording: {e}"),
                    };
                    emit(FromEngine::DiagStatus(status));
                    prune_recordings(&logs_dir);
                    None
                }
            }
            other => other,
        };

        // The watcher.
        if next_tick.is_some_and(|due| due <= t) {
            for n in engine.tick(t) {
                emit(FromEngine::Notice(n));
            }
        }
        next_tick = engine.next_wakeup(t);

        // Tell the UI what changed.
        let sessions = engine.summaries();
        if last_sessions.as_ref() != Some(&sessions) {
            last_sessions = Some(sessions.clone());
            emit(FromEngine::Sessions(sessions));
        }
        if last_paused != Some(engine.is_paused()) {
            last_paused = Some(engine.is_paused());
            emit(FromEngine::Paused(engine.is_paused()));
        }
    }

    for h in hooks {
        if !h.is_invalid() {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    }
}
