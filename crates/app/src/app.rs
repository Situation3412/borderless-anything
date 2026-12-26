//! The UI-thread side: tray, settings window, hotkeys, IPC, startup entries,
//! and the glue to the engine thread. Everything here runs on the Slint event
//! loop thread; the engine's updates are marshalled onto it (like
//! Dispatcher.Invoke in WPF).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

use borderless_core::command::Command;
use borderless_core::platform::WindowApi;
use borderless_core::platform::win32::Win32Api;
use borderless_core::settings::{self, Action, Settings};
use borderless_core::startup::{self, Step};
use borderless_core::{Notice, SessionSummary};
use borderless_ui::{Host, Page, Request, RunningWindow, SettingsUi, Tray, UiInfo};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::engine_thread::{self, EngineHandle, FromEngine, ToEngine};
use crate::hotkeys::Hotkeys;
use crate::paths::{self, Paths};
use crate::{notify, startup_os, update, win};

const SETTINGS_TITLE: &str = "Borderless settings";

pub struct App {
    paths: Paths,
    instance: String,
    elevated: bool,
    settings: RefCell<Settings>,
    engine: RefCell<EngineHandle>,
    tray: Tray,
    settings_ui: RefCell<Option<SettingsUi>>,
    hotkeys: RefCell<Hotkeys>,
    hotkey_failures: RefCell<Vec<usize>>,
    sessions: RefCell<Vec<SessionSummary>>,
    paused: Cell<bool>,
    quitting: Cell<bool>,
    /// The last window counted per program, so toggling one window back and
    /// forth counts as one use.
    counted: RefCell<HashMap<String, borderless_core::WindowId>>,
    engine_restarts: Cell<u32>,
    _ipc: RefCell<Option<crate::ipc::Server>>,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

fn with_app(f: impl FnOnce(&Rc<App>)) {
    let app = APP.with(|a| a.borrow().clone());
    if let Some(app) = app {
        f(&app);
    }
}

/// The settings window's view of the app.
struct AppHost(Weak<App>);

impl Host for AppHost {
    fn settings_changed(&self, s: &Settings) {
        if let Some(app) = self.0.upgrade() {
            app.settings_changed(s.clone());
        }
    }
    fn capture_changed(&self, capturing: bool) {
        if let Some(app) = self.0.upgrade() {
            if capturing {
                app.hotkeys.borrow_mut().suspend();
            } else {
                app.register_hotkeys();
            }
        }
    }
    fn request(&self, r: Request) {
        if let Some(app) = self.0.upgrade() {
            app.request(r);
        }
    }
    fn numpad_key(&self) -> Option<&'static str> {
        win::numpad_key()
    }
    fn running_windows(&self) -> Vec<RunningWindow> {
        let api = Win32Api;
        let mut list: Vec<RunningWindow> = api
            .top_level_windows()
            .into_iter()
            .filter(|w| api.style(*w).is_ok_and(|s| s & borderless_core::platform::style::WS_CAPTION != 0))
            .filter_map(|w| {
                let exe = api.process_name(w)?;
                let title = api.title(w).filter(|t| !t.trim().is_empty())?;
                Some(RunningWindow { exe, title })
            })
            .filter(|r| !r.exe.eq_ignore_ascii_case("borderless.exe"))
            .collect();
        list.sort_by_key(|r| r.title.to_lowercase());
        list.dedup();
        list
    }
}

fn start_engine(settings: &Settings, paths: &Paths) -> EngineHandle {
    engine_thread::spawn(settings.clone(), paths.state_file(), paths.logs_dir(), |event| {
        // Runs on the engine thread: hop over to the UI thread.
        let _ = slint::invoke_from_event_loop(move || with_app(|app| app.on_engine(event)));
    })
}

impl App {
    pub fn start(paths: Paths, first_command: Option<Command>, autostart: bool) -> anyhow::Result<()> {
        let instance = paths::instance_name();
        let elevated = win::is_elevated();
        let settings = settings::load(&paths.settings_file());
        notify::register();

        let engine = start_engine(&settings, &paths);

        let hotkeys = Hotkeys::new(|action| {
            let _ = slint::invoke_from_event_loop(move || with_app(|app| app.run_action(action, None)));
        })?;

        let app = Rc::new(App {
            paths,
            instance,
            elevated,
            settings: RefCell::new(settings),
            engine: RefCell::new(engine),
            tray: Tray::new()?,
            settings_ui: RefCell::new(None),
            hotkeys: RefCell::new(hotkeys),
            hotkey_failures: RefCell::default(),
            sessions: RefCell::default(),
            paused: Cell::new(false),
            quitting: Cell::new(false),
            counted: RefCell::default(),
            engine_restarts: Cell::new(0),
            _ipc: RefCell::new(None),
        });
        APP.with(|a| *a.borrow_mut() = Some(app.clone()));

        app.wire_tray();
        app.register_hotkeys();
        *app._ipc.borrow_mut() = crate::ipc::serve(&app.instance, |cmd| with_app(|app| app.on_command(cmd)));
        app.sync_startup_quietly();
        let taken: Vec<String> = app
            .hotkey_failures
            .borrow()
            .iter()
            .filter_map(|&i| app.settings.borrow().bindings.get(i).map(|b| b.hotkey.to_string()))
            .collect();
        if !taken.is_empty() {
            app.notify(borderless_ui::messages::hotkeys_taken(&taken), Page::Hotkeys, &[]);
        }
        if app.settings.borrow().general.check_updates {
            app.check_updates(true);
        }

        if !app.settings.borrow().general.welcomed && !autostart {
            app.open_settings(Some(Page::General));
        }
        if let Some(cmd) = first_command {
            app.on_command(cmd);
        }
        tracing::info!(elevated, instance = %app.instance, "ready");
        Ok(())
    }

    fn wire_tray(self: &Rc<Self>) {
        let t = &self.tray;
        t.on_open_settings(|| with_app(|app| app.open_settings(None)));
        t.on_restore(|i| {
            with_app(|app| {
                let w = app.sessions.borrow().get(i as usize).map(|s| s.window);
                if let Some(w) = w {
                    app.engine.borrow().send(ToEngine::Restore(w));
                }
            })
        });
        t.on_restore_all(|| with_app(|app| app.run_action(Action::RestoreAll, None)));
        t.on_toggle_pause(|| with_app(|app| app.run_action(Action::Pause, None)));
        t.on_quit(|| with_app(|app| app.quit(None)));
    }

    fn run_action(&self, action: Action, window: Option<borderless_core::WindowId>) {
        self.engine.borrow().send(ToEngine::Run(action, window));
    }

    fn on_command(self: &Rc<Self>, cmd: Command) {
        match cmd {
            Command::ShowSettings => self.open_settings(None),
            Command::Quit => self.quit(None),
            Command::Run { action, window } => match action.resolve(&self.settings.borrow()) {
                Some(a) => self.run_action(a, window),
                None => tracing::warn!(?action, "unknown action from the command line"),
            },
        }
    }

    fn register_hotkeys(&self) {
        let failed = self.hotkeys.borrow_mut().apply(&self.settings.borrow().bindings);
        *self.hotkey_failures.borrow_mut() = failed.clone();
        if let Some(ui) = self.settings_ui.borrow().as_ref() {
            ui.set_registration_failures(failed);
        }
    }

    fn save(&self) {
        if let Err(e) = settings::save(&self.paths.settings_file(), &self.settings.borrow()) {
            tracing::error!(error = %e, "couldn't save settings");
        }
    }

    /// Settings edited in the window.
    fn settings_changed(self: &Rc<Self>, new: Settings) {
        let old = self.settings.replace(new.clone());
        self.save();
        self.engine.borrow().send(ToEngine::Settings(new.clone()));
        if old.bindings != new.bindings {
            self.register_hotkeys();
        }
        if (old.general.start_with_windows, old.general.run_as_admin)
            != (new.general.start_with_windows, new.general.run_as_admin)
        {
            self.sync_startup(old.general.clone());
        }
    }

    /// Settings changed by the app itself (profile flagged, profile saved).
    fn update_settings(&self, f: impl FnOnce(&mut Settings) -> bool) {
        if !f(&mut self.settings.borrow_mut()) {
            return;
        }
        self.save();
        let s = self.settings.borrow().clone();
        self.engine.borrow().send(ToEngine::Settings(s.clone()));
        if let Some(ui) = self.settings_ui.borrow().as_ref() {
            ui.set_settings(s);
        }
    }

    fn startup_name(&self) -> String {
        paths::startup_name(&self.instance)
    }

    /// Tidy the startup entries at launch, without prompting (e.g. refresh
    /// the Run key's path if the exe moved). Never adds one.
    fn sync_startup_quietly(&self) {
        let name = self.startup_name();
        let want = startup::desired(&self.settings.borrow().general);
        let steps = startup::quiet_steps(startup_os::current(&name), want);
        if let Err(e) = startup_os::apply(&name, &steps, self.elevated) {
            tracing::warn!(error = %e, "couldn't update startup entries");
        }
    }

    /// Apply a start-with-Windows change; may show one UAC prompt (off the UI
    /// thread). If the user declines, the setting is put back.
    fn sync_startup(self: &Rc<Self>, previous: settings::General) {
        let name = self.startup_name();
        let want = startup::desired(&self.settings.borrow().general);
        let elevated = self.elevated;
        if let Some(ui) = self.settings_ui.borrow().as_ref() {
            ui.set_startup_status("");
        }
        std::thread::spawn(move || {
            let steps = startup::steps(startup_os::current(&name), want);
            let result = startup_os::apply(&name, &steps, elevated);
            let _ = slint::invoke_from_event_loop(move || {
                with_app(|app| {
                    if let Err(e) = result {
                        tracing::warn!(error = %e, "startup change failed; reverting");
                        app.update_settings(|s| {
                            s.general.start_with_windows = previous.start_with_windows;
                            s.general.run_as_admin = previous.run_as_admin;
                            true
                        });
                        // Put back a Run key that was removed on the way.
                        let want = startup::desired(&app.settings.borrow().general);
                        if want.run_key {
                            let _ = startup_os::apply(&app.startup_name(), &[Step::AddRunKey], app.elevated);
                        }
                        if let Some(ui) = app.settings_ui.borrow().as_ref() {
                            ui.set_startup_status(&format!("Couldn't change how Borderless starts: {e}."));
                        }
                    }
                    app.check_startup();
                })
            });
        });
    }

    fn open_settings(self: &Rc<Self>, page: Option<Page>) {
        if let Some(ui) = self.settings_ui.borrow().as_ref() {
            if let Some(p) = page {
                ui.show_page(p);
            }
            ui.window().window().set_minimized(false);
            let _ = ui.window().show();
            win::focus_own_window(SETTINGS_TITLE);
            return;
        }
        let monitor = Win32Api
            .foreground()
            .and_then(|w| Win32Api.monitor_of(w))
            .or_else(|| Win32Api.monitors().into_iter().next())
            .unwrap_or(borderless_core::geometry::Monitor {
                bounds: borderless_core::Rect::new(0, 0, 1920, 1080),
                work: borderless_core::Rect::new(0, 0, 1920, 1040),
            });
        let host: Rc<dyn Host> = Rc::new(AppHost(Rc::downgrade(self)));
        let info = UiInfo { version: env!("CARGO_PKG_VERSION").into(), elevated: self.elevated, monitor };
        let ui = match SettingsUi::new(self.settings.borrow().clone(), host, info) {
            Ok(ui) => ui,
            Err(e) => {
                tracing::error!(error = %e, "couldn't open settings");
                return;
            }
        };
        ui.set_registration_failures(self.hotkey_failures.borrow().clone());
        if self.paused.get() {
            ui.set_status("Paused");
        }
        if let Some(p) = page {
            ui.show_page(p);
        }
        // Closing the window drops it entirely, so it uses no memory meanwhile.
        ui.window().window().on_close_requested(|| {
            let _ = slint::invoke_from_event_loop(|| {
                with_app(|app| {
                    // Two steps: dropping it calls back into us, which must
                    // not find `settings_ui` still borrowed.
                    let ui = app.settings_ui.borrow_mut().take();
                    drop(ui);
                })
            });
            slint::CloseRequestResponse::HideWindow
        });
        if std::env::var_os("BORDERLESS_LIGHT").is_some() {
            ui.window().invoke_force_light(); // for checking and screenshots
        }
        let _ = ui.window().show();
        *self.settings_ui.borrow_mut() = Some(ui);
        // The native window only exists once the event loop has turned.
        slint::Timer::single_shot(Duration::from_millis(50), || {
            with_app(|app| {
                if let Some(ui) = app.settings_ui.borrow().as_ref()
                    && std::env::var_os("BORDERLESS_LIGHT").is_none()
                {
                    ui.window().set_mica(win::enable_mica(SETTINGS_TITLE));
                }
                win::focus_own_window(SETTINGS_TITLE);
            })
        });
        self.check_startup();
    }

    /// Say so in Settings, with a button to fix it, if Borderless won't start
    /// with Windows as asked.
    fn check_startup(&self) {
        let (name, want) = (self.startup_name(), startup::desired(&self.settings.borrow().general));
        std::thread::spawn(move || {
            let problem = startup_os::problem(&name, want);
            let _ = slint::invoke_from_event_loop(move || {
                with_app(|app| {
                    if let Some(ui) = app.settings_ui.borrow().as_ref() {
                        ui.set_startup_problem(problem);
                    }
                })
            });
        });
    }

    fn repair_startup(&self) {
        let (name, elevated) = (self.startup_name(), self.elevated);
        let want = startup::desired(&self.settings.borrow().general);
        std::thread::spawn(move || {
            let mut steps = startup::steps(startup_os::current(&name), want);
            if want.task && !steps.contains(&Step::CreateTask) {
                steps.push(Step::CreateTask); // it exists, but runs the wrong exe
            }
            let result = startup_os::apply(&name, &steps, elevated);
            let problem = startup_os::problem(&name, want);
            let _ = slint::invoke_from_event_loop(move || {
                with_app(|app| {
                    if let Some(ui) = app.settings_ui.borrow().as_ref() {
                        ui.set_startup_problem(problem);
                        ui.set_startup_status(&match result {
                            Ok(()) => String::new(),
                            Err(e) => format!("Couldn't change how Borderless starts: {e}."),
                        });
                    }
                })
            });
        });
    }

    /// `quiet`: only speak up if there's something new.
    fn check_updates(&self, quiet: bool) {
        if let Some(ui) = self.settings_ui.borrow().as_ref() {
            ui.set_update_status("Checking…", false);
        }
        std::thread::spawn(move || {
            let answer = update::check(env!("CARGO_PKG_VERSION"));
            let _ = slint::invoke_from_event_loop(move || {
                with_app(|app| {
                    if let Some(ui) = app.settings_ui.borrow().as_ref() {
                        ui.set_update_status(&answer.text, answer.available);
                    }
                    if quiet && answer.available {
                        app.notify(
                            ("Borderless has an update".into(), answer.text.clone()),
                            Page::About,
                            &[("Open the download page", "release-page".into())],
                        );
                    }
                })
            });
        });
    }

    fn request(self: &Rc<Self>, r: Request) {
        match r {
            Request::OpenSettingsFolder => win::open_folder(&self.paths.settings_dir),
            Request::OpenLogsFolder => win::open_folder(&self.paths.logs_dir()),
            Request::RepairStartup => self.repair_startup(),
            Request::CheckUpdates => self.check_updates(false),
            Request::OpenReleasePage => win::open_url(update::RELEASES_PAGE),
            Request::RecordDiagnostics => self.engine.borrow().send(ToEngine::RecordDiag),
            Request::CaptureSpot(id) => {
                self.engine.borrow().send(ToEngine::CaptureSpot(id));
                if let Some(ui) = self.settings_ui.borrow().as_ref() {
                    ui.set_status("Switch to the window — capturing in 3 seconds…");
                }
            }
            Request::RestartAsAdmin => {
                let args = format!("--after-pid {}", std::process::id());
                match win::run_elevated(&args, false) {
                    // The new instance picks the borderless windows back up.
                    Ok(_) => self.quit(Some(false)),
                    Err(e) => {
                        if let Some(ui) = self.settings_ui.borrow().as_ref() {
                            ui.set_startup_status(&format!("Couldn't restart as administrator: {e}."));
                        }
                    }
                }
            }
        }
    }

    /// Clicking the toast opens Settings on `page`.
    fn notify(&self, (title, body): (String, String), page: Page, actions: &[(&str, String)]) {
        if self.settings.borrow().general.notifications {
            notify::toast(&title, &body, &format!("page:{}", page as i32), actions, |arg| {
                let _ = slint::invoke_from_event_loop(move || with_app(|app| app.on_toast_click(&arg)));
            });
        }
    }

    fn on_toast_click(self: &Rc<Self>, arg: &str) {
        match arg.split_once(':') {
            Some(("page", n)) => {
                let pages =
                    [Page::General, Page::Presets, Page::Hotkeys, Page::Behavior, Page::Apps, Page::About];
                let page = n.parse::<usize>().ok().and_then(|i| pages.get(i).copied());
                self.open_settings(page);
            }
            Some(("always", exe)) => self.update_settings(|s| s.accept_suggestion(exe)),
            Some(("never", exe)) => self.update_settings(|s| s.decline_suggestion(exe)),
            _ if arg == "release-page" => win::open_url(update::RELEASES_PAGE),
            _ => {}
        }
    }

    /// The engine thread died. Its windows are saved, so a new one picks
    /// them up; give up if it keeps happening.
    fn restart_engine(&self) {
        let n = self.engine_restarts.get() + 1;
        self.engine_restarts.set(n);
        if n > 3 || self.quitting.get() {
            tracing::error!("the engine keeps crashing; not restarting it");
            self.notify(
                (
                    "Borderless stopped working".into(),
                    "Restart it from the tray. The log has details.".into(),
                ),
                Page::About,
                &[],
            );
            return;
        }
        tracing::warn!(n, "restarting the engine");
        let engine = start_engine(&self.settings.borrow(), &self.paths);
        *self.engine.borrow_mut() = engine;
    }

    fn on_engine(self: &Rc<Self>, event: FromEngine) {
        match event {
            FromEngine::Sessions(list) => {
                self.tray.set_windows(ModelRc::new(VecModel::from(borderless_ui::tray_windows(&list))));
                *self.sessions.borrow_mut() = list;
            }
            FromEngine::Paused(p) => {
                self.paused.set(p);
                self.tray.set_paused(p);
                if let Some(ui) = self.settings_ui.borrow().as_ref() {
                    ui.set_status(if p { "Paused" } else { "" });
                }
            }
            FromEngine::Notice(n) => {
                if let Notice::WontStayBorderless { profile: Some(id), .. } = &n {
                    let id = *id;
                    self.update_settings(|s| s.mark_wont_stay(id));
                }
                let page = match n {
                    Notice::AccessDenied { .. } => Page::General,
                    Notice::WontStayBorderless { .. } => Page::Apps,
                };
                self.notify(borderless_ui::messages::notice(&n, self.elevated), page, &[]);
            }
            FromEngine::SaveProfile(info) => {
                let mut name = String::new();
                self.update_settings(|s| {
                    let id = s.upsert_profile(&info);
                    name = s.profiles.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
                    true
                });
                self.notify(borderless_ui::messages::profile_saved(&name), Page::Apps, &[]);
            }
            FromEngine::Skipped(exe, reason) => {
                self.notify(borderless_ui::messages::skipped(&exe, reason), Page::Behavior, &[]);
            }
            FromEngine::Applied(exe, preset, w) => {
                if self.counted.borrow_mut().insert(exe.to_lowercase(), w) == Some(w) {
                    return;
                }
                let mut offer = false;
                self.update_settings(|s| {
                    let before = s.usage.clone();
                    offer = s.note_manual_use(&exe, preset);
                    s.usage != before
                });
                if offer {
                    let actions =
                        [("Yes, always", format!("always:{exe}")), ("No thanks", format!("never:{exe}"))];
                    self.notify(borderless_ui::messages::suggest_profile(&exe), Page::Apps, &actions);
                }
            }
            FromEngine::Crashed => self.restart_engine(),
            FromEngine::DiagStatus(text) => {
                if let Some(ui) = self.settings_ui.borrow().as_ref() {
                    ui.set_diag_status(&text);
                }
            }
            FromEngine::SpotCaptured(id, rect) => {
                let ui = self.settings_ui.borrow();
                match ui.as_ref() {
                    Some(ui) => {
                        ui.set_status("");
                        ui.set_preset_spot(id, rect); // reports back through settings_changed
                    }
                    None => {
                        drop(ui);
                        self.update_settings(|s| match s.preset_mut(id) {
                            Some(p) => {
                                p.size = settings::SizeMode::SavedRect { rect: Some(rect) };
                                true
                            }
                            None => false,
                        });
                    }
                }
            }
        }
    }

    /// Stop the engine and leave the event loop. `restore` overrides the setting.
    fn quit(&self, restore: Option<bool>) {
        if self.quitting.replace(true) {
            return;
        }
        let restore = restore.unwrap_or(self.settings.borrow().general.restore_on_exit);
        tracing::info!(restore, "exiting");
        self.hotkeys.borrow_mut().suspend();
        let mut engine = self.engine.borrow_mut();
        engine.send(ToEngine::Shutdown { restore });
        if !engine.join(Duration::from_secs(5)) {
            // The process ends with the event loop, taking the thread along.
            tracing::warn!("a window isn't responding; exiting anyway");
        }
        let ui = self.settings_ui.borrow_mut().take();
        drop(ui);
        let _ = slint::quit_event_loop();
    }
}

/// Forget the app (after the event loop ends).
pub fn shutdown() {
    APP.with(|a| a.borrow_mut().take());
}
