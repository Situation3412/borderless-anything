//! Drives the settings window: fills its models from [`Settings`], applies
//! every edit made in the UI, and tells the [`Host`] (the app) about changes.
//!
//! The UI never holds its own copy of the truth: an edit callback changes the
//! `Settings`, then the models are refreshed from them. Models are updated
//! row by row (not replaced), so text fields keep focus while you type.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use borderless_core::engine::WindowInfo;
use borderless_core::geom::Rect;
use borderless_core::geometry::Monitor;
use borderless_core::settings::{Binding, Border, CenteredSize, Preset, PresetId, Settings, SizeMode};
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::rows;
use crate::{BindingRow, Bridge, PresetRow, ProfileRow, SettingsWindow, WindowChoice};

/// Something the settings window needs the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    RestartAsAdmin,
    OpenSettingsFolder,
    OpenLogsFolder,
    RecordDiagnostics,
    /// Capture the foreground window's spot (after a short delay) into a preset.
    CaptureSpot(PresetId),
    /// Recreate the elevated startup task and its protected copy.
    RepairStartup,
    CheckUpdates,
    OpenReleasePage,
}

/// A window offered in "Add from an open window".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningWindow {
    pub exe: String,
    pub title: String,
}

/// The app side of the settings window (like an interface the window calls).
pub trait Host {
    /// The user changed something. Save it and apply it.
    fn settings_changed(&self, settings: &Settings);
    /// A hotkey field started/stopped listening; pause global hotkeys meanwhile.
    fn capture_changed(&self, capturing: bool);
    fn request(&self, request: Request);
    fn running_windows(&self) -> Vec<RunningWindow>;
    /// The numpad key held right now, e.g. "Num5". Slint reports numpad keys
    /// as plain characters, so only the OS can tell them apart.
    fn numpad_key(&self) -> Option<&'static str> {
        None
    }
}

pub struct UiInfo {
    pub version: String,
    pub elevated: bool,
    pub monitor: Monitor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General = 0,
    Presets = 1,
    Hotkeys = 2,
    Behavior = 3,
    Apps = 4,
    About = 5,
}

struct Inner {
    settings: RefCell<Settings>,
    host: Rc<dyn Host>,
    monitor: Cell<Monitor>,
    /// Bindings Windows refused to register (another app has the hotkey).
    registration_failures: RefCell<Vec<usize>>,
    /// Problems with a just-captured hotkey, by binding index.
    capture_problems: RefCell<HashMap<usize, String>>,
    /// Pending "are you sure?" for deleting a preset, by preset id.
    delete_warnings: RefCell<HashMap<PresetId, String>>,
    running: RefCell<Vec<RunningWindow>>,
    /// A hotkey field is listening.
    capturing: Cell<bool>,

    presets: Rc<VecModel<PresetRow>>,
    preset_names: Rc<VecModel<SharedString>>,
    bindings: Rc<VecModel<BindingRow>>,
    action_names: Rc<VecModel<SharedString>>,
    profiles: Rc<VecModel<ProfileRow>>,
    excluded: Rc<VecModel<SharedString>>,
    running_model: Rc<VecModel<WindowChoice>>,
    running_labels: Rc<VecModel<SharedString>>,
}

pub struct SettingsUi {
    window: SettingsWindow,
    inner: Rc<Inner>,
}

/// Update a model in place so existing rows (and their focus) survive.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    for (i, row) in rows.iter().enumerate() {
        if i < model.row_count() {
            if model.row_data(i).as_ref() != Some(row) {
                model.set_row_data(i, row.clone());
            }
        } else {
            model.push(row.clone());
        }
    }
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
}

fn color(rgb: u32) -> Color {
    Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn index(i: i32) -> Option<usize> {
    usize::try_from(i).ok()
}

impl Inner {
    fn preset_row(&self, s: &Settings, p: &Preset) -> PresetRow {
        let (centered_aspect, fixed, aspect, within) = match p.size {
            SizeMode::Centered { size: CenteredSize::Aspect { w, h }, within_work_area } => {
                (true, (1920, 1080), (w, h), within_work_area)
            }
            SizeMode::Centered { size: CenteredSize::Fixed { w, h }, within_work_area } => {
                (false, (w, h), (16, 9), within_work_area)
            }
            _ => (true, (1920, 1080), (16, 9), false),
        };
        let (border_rgb, border_hex) = match p.border {
            Border::Color { rgb } => (rgb, rows::hex(rgb)),
            _ => (rows::DEFAULT_BORDER_RGB, rows::hex(rows::DEFAULT_BORDER_RGB)),
        };
        let preview = rows::preview(p, self.monitor.get());
        let (px, py, pw, ph) = preview.unwrap_or_default();
        PresetRow {
            id: p.id.0 as i32,
            name: p.name.as_str().into(),
            size: rows::size_index(&p.size),
            centered_aspect,
            fixed_w: fixed.0,
            fixed_h: fixed.1,
            aspect_w: aspect.0,
            aspect_h: aspect.1,
            within_work: within,
            corners: rows::corners_index(p.corners),
            border: rows::border_index(p.border),
            border_color: border_hex.into(),
            border_swatch: color(border_rgb),
            strip_edges: p.strip_edges,
            topmost: p.always_on_top,
            lock_cursor: p.lock_cursor,
            black_out: p.black_out,
            black_out_color: rows::hex(p.black_out_color).into(),
            black_out_swatch: color(p.black_out_color),
            hotkeys: rows::preset_hotkeys(s, p.id).into(),
            saved_spot: match p.size {
                SizeMode::SavedRect { rect: Some(r) } => rows::spot_text(r).into(),
                _ => SharedString::new(),
            },
            preview_shown: preview.is_some(),
            px,
            py,
            pw,
            ph,
            delete_warning: self.delete_warnings.borrow().get(&p.id).cloned().unwrap_or_default().into(),
        }
    }

    fn refresh(&self, window: &SettingsWindow) {
        let s = self.settings.borrow();
        sync(&self.presets, s.presets.iter().map(|p| self.preset_row(&s, p)).collect());
        sync(&self.preset_names, s.presets.iter().map(|p| p.name.as_str().into()).collect());
        sync(&self.action_names, rows::action_names(&s).into_iter().map(Into::into).collect());

        let duplicates = s.duplicate_hotkeys();
        let failures = self.registration_failures.borrow();
        let problems = self.capture_problems.borrow();
        let bindings = s
            .bindings
            .iter()
            .enumerate()
            .map(|(i, b)| BindingRow {
                hotkey: b.hotkey.to_string().into(),
                action: rows::action_index(&s, b.action),
                problem: if let Some(p) = problems.get(&i) {
                    p.as_str().into()
                } else if duplicates.contains(&i) {
                    "This hotkey is used twice; only one of them will work.".into()
                } else if failures.contains(&i) {
                    "Another app is already using this hotkey.".into()
                } else {
                    SharedString::new()
                },
            })
            .collect();
        sync(&self.bindings, bindings);

        let profiles = s
            .profiles
            .iter()
            .map(|p| ProfileRow {
                id: p.id.0 as i32,
                name: p.name.as_str().into(),
                exe: p.exe.as_str().into(),
                preset: rows::profile_preset_index(&s, p),
                auto_apply: p.auto_apply,
                delay_s: (p.delay_ms / 1000) as i32,
                class_contains: p.class_contains.clone().unwrap_or_default().into(),
                title_contains: p.title_contains.clone().unwrap_or_default().into(),
                wont_stay: p.wont_stay,
            })
            .collect();
        sync(&self.profiles, profiles);
        sync(&self.excluded, s.behavior.excluded_apps.iter().map(|e| e.as_str().into()).collect());

        let running = self.running.borrow();
        sync(
            &self.running_model,
            running
                .iter()
                .map(|r| WindowChoice { exe: r.exe.as_str().into(), title: r.title.as_str().into() })
                .collect(),
        );
        sync(
            &self.running_labels,
            running.iter().map(|r| format!("{} ({})", r.title, r.exe).into()).collect(),
        );

        let b = window.global::<Bridge>();
        let g = &s.general;
        b.set_start_with_windows(g.start_with_windows);
        b.set_run_as_admin(g.run_as_admin);
        b.set_notifications(g.notifications);
        b.set_restore_on_exit(g.restore_on_exit);
        b.set_welcomed(g.welcomed);
        b.set_auto_check_updates(g.check_updates);
        let first = s.presets.first().map(|p| rows::preset_hotkeys(&s, p.id)).unwrap_or_default();
        b.set_toggle_hotkey(first.split(", ").next().unwrap_or_default().into());
        let suggestion = s.suggestion();
        b.set_suggestion_exe(suggestion.map(|u| u.exe.as_str()).unwrap_or_default().into());
        b.set_suggestion_count(suggestion.map_or(0, |u| u.count as i32));
        let v = &s.behavior;
        b.set_watch(v.watch);
        b.set_interval_ms(v.interval_ms as i32);
        b.set_give_up_count(v.give_up_count as i32);
        b.set_give_up_seconds((v.give_up_window_ms / 1000).max(1) as i32);
        b.set_ignore_maximized(v.ignore_maximized);
        let m = self.monitor.get().bounds;
        b.set_monitor_aspect(m.w.max(1) as f32 / m.h.max(1) as f32);
    }

    /// Apply an edit; `f` returns whether anything changed.
    fn edit(&self, window: &SettingsWindow, f: impl FnOnce(&mut Settings) -> bool) {
        let changed = f(&mut self.settings.borrow_mut());
        if changed {
            let snapshot = self.settings.borrow().clone();
            self.host.settings_changed(&snapshot);
        }
        self.refresh(window);
    }

    fn set_capturing(&self, on: bool) {
        if self.capturing.replace(on) != on {
            self.host.capture_changed(on);
        }
    }

    fn preset_id_at(&self, i: i32) -> Option<PresetId> {
        self.settings.borrow().presets.get(index(i)?).map(|p| p.id)
    }
}

/// Closing the window mid-capture doesn't take the focus away first, so the
/// global hotkeys must be handed back here or they'd stay off.
impl Drop for SettingsUi {
    fn drop(&mut self) {
        self.inner.set_capturing(false);
    }
}

impl SettingsUi {
    pub fn new(settings: Settings, host: Rc<dyn Host>, info: UiInfo) -> Result<Self, slint::PlatformError> {
        let window = SettingsWindow::new()?;
        let inner = Rc::new(Inner {
            settings: RefCell::new(settings),
            host,
            monitor: Cell::new(info.monitor),
            registration_failures: RefCell::default(),
            capture_problems: RefCell::default(),
            delete_warnings: RefCell::default(),
            running: RefCell::default(),
            capturing: Cell::default(),
            presets: Rc::new(VecModel::default()),
            preset_names: Rc::new(VecModel::default()),
            bindings: Rc::new(VecModel::default()),
            action_names: Rc::new(VecModel::default()),
            profiles: Rc::new(VecModel::default()),
            excluded: Rc::new(VecModel::default()),
            running_model: Rc::new(VecModel::default()),
            running_labels: Rc::new(VecModel::default()),
        });

        let b = window.global::<Bridge>();
        b.set_version(info.version.into());
        b.set_elevated(info.elevated);
        b.set_presets(ModelRc::from(inner.presets.clone()));
        b.set_preset_names(ModelRc::from(inner.preset_names.clone()));
        b.set_bindings(ModelRc::from(inner.bindings.clone()));
        b.set_action_names(ModelRc::from(inner.action_names.clone()));
        b.set_profiles(ModelRc::from(inner.profiles.clone()));
        b.set_excluded(ModelRc::from(inner.excluded.clone()));
        b.set_running_windows(ModelRc::from(inner.running_model.clone()));
        b.set_running_window_labels(ModelRc::from(inner.running_labels.clone()));

        let ui = Self { window, inner };
        ui.connect();
        ui.inner.refresh(&ui.window);
        Ok(ui)
    }

    pub fn window(&self) -> &SettingsWindow {
        &self.window
    }

    pub fn settings(&self) -> Settings {
        self.inner.settings.borrow().clone()
    }

    /// Settings changed elsewhere (e.g. a profile was flagged). Doesn't notify the host.
    pub fn set_settings(&self, s: Settings) {
        *self.inner.settings.borrow_mut() = s;
        self.inner.refresh(&self.window);
    }

    pub fn set_registration_failures(&self, failed: Vec<usize>) {
        *self.inner.registration_failures.borrow_mut() = failed;
        self.inner.refresh(&self.window);
    }

    pub fn set_monitor(&self, m: Monitor) {
        self.inner.monitor.set(m);
        self.inner.refresh(&self.window);
    }

    pub fn set_elevated(&self, elevated: bool) {
        self.window.global::<Bridge>().set_elevated(elevated);
    }

    pub fn set_diag_status(&self, text: &str) {
        self.window.global::<Bridge>().set_diag_status(text.into());
    }

    pub fn set_startup_status(&self, text: &str) {
        self.window.global::<Bridge>().set_startup_status(text.into());
    }

    pub fn set_startup_problem(&self, problem: Option<borderless_core::startup::Problem>) {
        let (title, detail) = problem.map_or(("", ""), crate::messages::startup_problem);
        let b = self.window.global::<Bridge>();
        b.set_startup_problem(title.into());
        b.set_startup_problem_detail(detail.into());
    }

    pub fn set_update_status(&self, text: &str, available: bool) {
        let b = self.window.global::<Bridge>();
        b.set_update_status(text.into());
        b.set_update_available(available);
    }

    pub fn set_status(&self, text: &str) {
        self.window.global::<Bridge>().set_status(text.into());
    }

    pub fn show_page(&self, page: Page) {
        self.window.set_page(page as i32);
        self.inner.set_capturing(false);
    }

    /// Store a captured spot into a preset (it becomes a "Saved spot" preset).
    pub fn set_preset_spot(&self, id: PresetId, rect: Rect) {
        self.inner.edit(&self.window, |s| match s.preset_mut(id) {
            Some(p) => {
                p.size = SizeMode::SavedRect { rect: Some(rect) };
                true
            }
            None => false,
        });
    }

    fn connect(&self) {
        let b = self.window.global::<Bridge>();
        // Each callback gets a weak window handle (avoiding a reference cycle,
        // like a WeakReference in C#) and a shared pointer to the state.
        macro_rules! on {
            ($setter:ident, |$ui:ident, $inner:ident $(, $arg:ident : $ty:ty)*| $body:block) => {{
                let weak = self.window.as_weak();
                let inner = self.inner.clone();
                b.$setter(move |$($arg: $ty),*| {
                    let Some($ui) = weak.upgrade() else { return };
                    let $inner = &inner;
                    $body
                });
            }};
        }

        // ---- General & behavior: the UI holds two-way bound values.
        on!(on_general_changed, |ui, inner| {
            let b = ui.global::<Bridge>();
            inner.edit(&ui, |s| {
                let g = &mut s.general;
                let before = g.clone();
                g.start_with_windows = b.get_start_with_windows();
                g.run_as_admin = b.get_run_as_admin();
                g.notifications = b.get_notifications();
                g.restore_on_exit = b.get_restore_on_exit();
                g.check_updates = b.get_auto_check_updates();
                *g != before
            });
        });
        on!(on_page_changed, |ui, inner| {
            let _ = &ui;
            inner.set_capturing(false);
        });
        on!(on_dismiss_welcome, |ui, inner| {
            inner.edit(&ui, |s| !std::mem::replace(&mut s.general.welcomed, true));
        });
        on!(on_behavior_changed, |ui, inner| {
            let b = ui.global::<Bridge>();
            inner.edit(&ui, |s| {
                let v = &mut s.behavior;
                let before = v.clone();
                v.watch = b.get_watch();
                v.interval_ms = b.get_interval_ms().clamp(20, 2000) as u32;
                v.give_up_count = b.get_give_up_count().clamp(1, 100) as u32;
                v.give_up_window_ms = b.get_give_up_seconds().clamp(1, 60) as u32 * 1000;
                v.ignore_maximized = b.get_ignore_maximized();
                *v != before
            });
        });
        on!(on_add_excluded, |ui, inner, text: SharedString| {
            let Some(exe) = rows::normalize_exe(&text) else { return };
            inner.edit(&ui, |s| {
                if s.behavior.is_excluded(Some(&exe)) {
                    return false;
                }
                s.behavior.excluded_apps.push(exe);
                true
            });
        });
        on!(on_remove_excluded, |ui, inner, i: i32| {
            inner.edit(&ui, |s| match index(i).filter(|&i| i < s.behavior.excluded_apps.len()) {
                Some(i) => {
                    s.behavior.excluded_apps.remove(i);
                    true
                }
                None => false,
            });
        });

        // ---- Presets
        on!(on_preset_bool, |ui, inner, i: i32, field: SharedString, v: bool| {
            let Some(id) = inner.preset_id_at(i) else { return };
            inner.edit(&ui, |s| {
                let p = s.preset_mut(id).expect("id from the list");
                match (field.as_str(), &mut p.size) {
                    ("within-work", SizeMode::Centered { within_work_area, .. }) => *within_work_area = v,
                    ("centered-aspect", SizeMode::Centered { size, .. }) => {
                        *size = if v {
                            CenteredSize::Aspect { w: 16, h: 9 }
                        } else {
                            CenteredSize::Fixed { w: 1920, h: 1080 }
                        }
                    }
                    ("strip-edges", _) => p.strip_edges = v,
                    ("topmost", _) => p.always_on_top = v,
                    ("lock-cursor", _) => p.lock_cursor = v,
                    ("black-out", _) => p.black_out = v,
                    _ => return false,
                }
                true
            });
        });
        on!(on_preset_int, |ui, inner, i: i32, field: SharedString, v: i32| {
            let Some(id) = inner.preset_id_at(i) else { return };
            inner.edit(&ui, |s| {
                let p = s.preset_mut(id).expect("id from the list");
                let before = p.clone();
                match field.as_str() {
                    "size" => {
                        let Some(size) = rows::size_from_index(v, &p.size) else { return false };
                        // Corners follow the mode: square for fills, rounded otherwise.
                        if size.is_fill() && !p.size.is_fill() {
                            p.corners = borderless_core::settings::Corners::Square;
                        } else if !size.is_fill() && p.size.is_fill() {
                            p.corners = borderless_core::settings::Corners::Rounded;
                        }
                        p.size = size;
                    }
                    "corners" => match rows::corners_from_index(v) {
                        Some(c) => p.corners = c,
                        None => return false,
                    },
                    "border" => match rows::border_from_index(v, p.border) {
                        Some(b) => p.border = b,
                        None => return false,
                    },
                    dim @ ("fixed-w" | "fixed-h" | "aspect-w" | "aspect-h") => {
                        let v = v.clamp(1, 16384);
                        match (&mut p.size, dim) {
                            (SizeMode::Centered { size: CenteredSize::Fixed { w, .. }, .. }, "fixed-w") => {
                                *w = v
                            }
                            (SizeMode::Centered { size: CenteredSize::Fixed { h, .. }, .. }, "fixed-h") => {
                                *h = v
                            }
                            (SizeMode::Centered { size: CenteredSize::Aspect { w, .. }, .. }, "aspect-w") => {
                                *w = v
                            }
                            (SizeMode::Centered { size: CenteredSize::Aspect { h, .. }, .. }, "aspect-h") => {
                                *h = v
                            }
                            _ => return false,
                        }
                    }
                    _ => return false,
                }
                *p != before
            });
        });
        on!(on_preset_text, |ui, inner, i: i32, field: SharedString, text: SharedString| {
            let Some(id) = inner.preset_id_at(i) else { return };
            inner.edit(&ui, |s| {
                let p = s.preset_mut(id).expect("id from the list");
                match field.as_str() {
                    "name" => {
                        let name = text.trim();
                        if name.is_empty() || name == p.name {
                            return false;
                        }
                        p.name = name.to_owned();
                    }
                    "border-color" => match rows::parse_hex(&text) {
                        Some(rgb) if p.border != (Border::Color { rgb }) => p.border = Border::Color { rgb },
                        _ => return false,
                    },
                    "black-out-color" => match rows::parse_hex(&text) {
                        Some(rgb) if rgb != p.black_out_color => p.black_out_color = rgb,
                        _ => return false,
                    },
                    _ => return false,
                }
                true
            });
        });
        on!(on_add_preset, |ui, inner| {
            inner.edit(&ui, |s| {
                let name = rows::unique_name(s, "New preset");
                let id = s.next_preset_id();
                s.presets.push(Preset::new(id, &name, SizeMode::KeepOutline));
                true
            });
        });
        on!(on_duplicate_preset, |ui, inner, i: i32| {
            let Some(id) = inner.preset_id_at(i) else { return };
            inner.edit(&ui, |s| {
                let mut copy = s.preset(id).expect("id from the list").clone();
                copy.name = rows::unique_name(s, &format!("{} copy", copy.name));
                copy.id = s.next_preset_id();
                let at = s.presets.iter().position(|p| p.id == id).expect("exists") + 1;
                s.presets.insert(at, copy);
                true
            });
        });
        on!(on_delete_preset, |ui, inner, i: i32| {
            let Some(id) = inner.preset_id_at(i) else { return };
            let warning = rows::delete_warning(&inner.settings.borrow(), id);
            match warning {
                Some(w) => {
                    inner.delete_warnings.borrow_mut().insert(id, w);
                    inner.refresh(&ui);
                }
                None => inner.edit(&ui, |s| s.delete_preset(id)),
            }
        });
        on!(on_confirm_delete_preset, |ui, inner, i: i32| {
            let Some(id) = inner.preset_id_at(i) else { return };
            inner.delete_warnings.borrow_mut().remove(&id);
            inner.edit(&ui, |s| s.delete_preset(id));
        });
        on!(on_cancel_delete_preset, |ui, inner, i: i32| {
            let Some(id) = inner.preset_id_at(i) else { return };
            inner.delete_warnings.borrow_mut().remove(&id);
            inner.refresh(&ui);
        });
        on!(on_capture_spot, |ui, inner, i: i32| {
            let _ = &ui;
            if let Some(id) = inner.preset_id_at(i) {
                inner.host.request(Request::CaptureSpot(id));
            }
        });

        // ---- Hotkeys
        on!(on_add_binding, |ui, inner| {
            inner.edit(&ui, |s| {
                let hotkey = rows::free_hotkey(s);
                let preset = s.presets[0].id;
                s.bindings.push(Binding { hotkey, action: borderless_core::Action::TogglePreset { preset } });
                true
            });
        });
        on!(on_set_binding_hotkey, |ui,
                                    inner,
                                    i: i32,
                                    text: SharedString,
                                    ctrl: bool,
                                    alt: bool,
                                    shift: bool,
                                    meta: bool| {
            let Some(i) = index(i) else { return };
            let hotkey = match inner.host.numpad_key() {
                Some(key) => Some(borderless_core::settings::Hotkey::new(ctrl, alt, shift, meta, key)),
                None => crate::keys::from_capture(&text, ctrl, alt, shift, meta),
            };
            match hotkey {
                Some(h) if h.is_valid() => {
                    // Capture errors are transient: any successful capture clears them.
                    inner.capture_problems.borrow_mut().clear();
                    inner.registration_failures.borrow_mut().retain(|&x| x != i);
                    inner.edit(&ui, |s| match s.bindings.get_mut(i) {
                        Some(b) if b.hotkey != h => {
                            b.hotkey = h;
                            true
                        }
                        _ => false,
                    });
                }
                Some(_) => {
                    inner.capture_problems.borrow_mut().insert(i, "Add Ctrl, Alt or Win to this key.".into());
                    inner.refresh(&ui);
                }
                None => {
                    inner
                        .capture_problems
                        .borrow_mut()
                        .insert(i, "That key can't be used in a hotkey.".into());
                    inner.refresh(&ui);
                }
            }
        });
        on!(on_set_binding_action, |ui, inner, i: i32, action: i32| {
            inner.edit(&ui, |s| {
                let Some(a) = rows::action_from_index(s, action) else { return false };
                match index(i).and_then(|i| s.bindings.get_mut(i)) {
                    Some(b) if b.action != a => {
                        b.action = a;
                        true
                    }
                    _ => false,
                }
            });
        });
        on!(on_delete_binding, |ui, inner, i: i32| {
            inner.capture_problems.borrow_mut().clear();
            inner.registration_failures.borrow_mut().clear();
            inner.edit(&ui, |s| match index(i).filter(|&i| i < s.bindings.len()) {
                Some(i) => {
                    s.bindings.remove(i);
                    true
                }
                None => false,
            });
        });
        on!(on_capture_changed, |ui, inner, on: bool| {
            let _ = &ui;
            inner.set_capturing(on);
        });

        // ---- Apps
        on!(on_accept_suggestion, |ui, inner, exe: SharedString| {
            inner.edit(&ui, |s| s.accept_suggestion(&exe));
        });
        on!(on_decline_suggestion, |ui, inner, exe: SharedString| {
            inner.edit(&ui, |s| s.decline_suggestion(&exe));
        });
        on!(on_refresh_windows, |ui, inner| {
            *inner.running.borrow_mut() = inner.host.running_windows();
            inner.refresh(&ui);
        });
        on!(on_add_profile_from_window, |ui, inner, i: i32| {
            let Some(w) = index(i).and_then(|i| inner.running.borrow().get(i).cloned()) else { return };
            inner.edit(&ui, |s| {
                s.upsert_profile(&WindowInfo {
                    exe: w.exe,
                    class: None,
                    title: Some(w.title),
                    preset: None,
                    rect: Rect::default(),
                });
                true
            });
        });
        on!(on_add_profile_exe, |ui, inner, text: SharedString| {
            let Some(exe) = rows::normalize_exe(&text) else { return };
            inner.edit(&ui, |s| {
                s.upsert_profile(&WindowInfo {
                    exe,
                    class: None,
                    title: None,
                    preset: None,
                    rect: Rect::default(),
                });
                true
            });
        });
        on!(on_profile_bool, |ui, inner, i: i32, field: SharedString, v: bool| {
            inner.edit(&ui, |s| {
                let Some(p) = index(i).and_then(|i| s.profiles.get_mut(i)) else { return false };
                let slot = match field.as_str() {
                    "auto-apply" => &mut p.auto_apply,
                    "wont-stay" => &mut p.wont_stay,
                    _ => return false,
                };
                std::mem::replace(slot, v) != v
            });
        });
        on!(on_profile_int, |ui, inner, i: i32, field: SharedString, v: i32| {
            inner.edit(&ui, |s| {
                let preset = index(v).and_then(|v| s.presets.get(v)).map(|p| p.id);
                let Some(p) = index(i).and_then(|i| s.profiles.get_mut(i)) else { return false };
                match field.as_str() {
                    "preset" => match preset {
                        Some(id) if id != p.preset => p.preset = id,
                        _ => return false,
                    },
                    "delay-s" => {
                        let ms = v.clamp(0, 60) as u32 * 1000;
                        if ms == p.delay_ms {
                            return false;
                        }
                        p.delay_ms = ms;
                    }
                    _ => return false,
                }
                true
            });
        });
        on!(on_profile_text, |ui, inner, i: i32, field: SharedString, text: SharedString| {
            inner.edit(&ui, |s| {
                let Some(p) = index(i).and_then(|i| s.profiles.get_mut(i)) else { return false };
                let text = text.trim();
                let optional = (!text.is_empty()).then(|| text.to_owned());
                match field.as_str() {
                    "name" if !text.is_empty() && text != p.name => p.name = text.to_owned(),
                    "class-contains" if optional != p.class_contains => p.class_contains = optional,
                    "title-contains" if optional != p.title_contains => p.title_contains = optional,
                    _ => return false,
                }
                true
            });
        });
        on!(on_delete_profile, |ui, inner, i: i32| {
            inner.edit(&ui, |s| match index(i).filter(|&i| i < s.profiles.len()) {
                Some(i) => {
                    s.profiles.remove(i);
                    true
                }
                None => false,
            });
        });

        // ---- Requests for the app
        let host = self.inner.host.clone();
        b.on_restart_as_admin(move || host.request(Request::RestartAsAdmin));
        let host = self.inner.host.clone();
        b.on_repair_startup(move || host.request(Request::RepairStartup));
        let host = self.inner.host.clone();
        b.on_check_updates(move || host.request(Request::CheckUpdates));
        let host = self.inner.host.clone();
        b.on_open_release_page(move || host.request(Request::OpenReleasePage));
        let host = self.inner.host.clone();
        b.on_open_settings_folder(move || host.request(Request::OpenSettingsFolder));
        let host = self.inner.host.clone();
        b.on_open_logs_folder(move || host.request(Request::OpenLogsFolder));
        let host = self.inner.host.clone();
        b.on_record_diag(move || host.request(Request::RecordDiagnostics));
    }
}
