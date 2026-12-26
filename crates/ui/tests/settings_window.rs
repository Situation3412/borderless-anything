//! Functional tests of the real settings window, driven headlessly through
//! Slint's testing backend: elements are found by their accessible labels
//! and operated the way a screen reader (or a user) would.
//!
//! Slint's platform can only be set once per process, so every scenario runs
//! inside one #[test], each with a fresh window.

use std::cell::RefCell;
use std::rc::Rc;

use borderless_core::geom::Rect;
use borderless_core::geometry::Monitor;
use borderless_core::settings::{Action, Border, CenteredSize, Corners, PresetId, Settings, SizeMode};
use borderless_ui::{Bridge, Host, Request, RunningWindow, SettingsUi, UiInfo};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

#[derive(Default)]
struct RecordingHost {
    saved: RefCell<Vec<Settings>>,
    captures: RefCell<Vec<bool>>,
    requests: RefCell<Vec<Request>>,
    windows: RefCell<Vec<RunningWindow>>,
    numpad: std::cell::Cell<Option<&'static str>>,
}

impl Host for RecordingHost {
    fn settings_changed(&self, s: &Settings) {
        self.saved.borrow_mut().push(s.clone());
    }
    fn capture_changed(&self, capturing: bool) {
        self.captures.borrow_mut().push(capturing);
    }
    fn request(&self, r: Request) {
        self.requests.borrow_mut().push(r);
    }
    fn running_windows(&self) -> Vec<RunningWindow> {
        self.windows.borrow().clone()
    }
    fn numpad_key(&self) -> Option<&'static str> {
        self.numpad.get()
    }
}

impl RecordingHost {
    fn last(&self) -> Settings {
        self.saved.borrow().last().cloned().expect("no settings were saved")
    }
    fn saves(&self) -> usize {
        self.saved.borrow().len()
    }
}

const ULTRA: Monitor = Monitor { bounds: Rect::new(0, 0, 5120, 1440), work: Rect::new(0, 0, 5120, 1392) };

fn open(settings: Settings) -> (SettingsUi, Rc<RecordingHost>) {
    let host = Rc::new(RecordingHost::default());
    let ui = SettingsUi::new(
        settings,
        host.clone(),
        UiInfo { version: "1.2.3".into(), elevated: false, monitor: ULTRA },
    )
    .unwrap();
    ui.window().show().unwrap();
    // Tall enough that nothing is scrolled out of view.
    ui.window().window().set_size(slint::LogicalSize::new(1000.0, 6000.0));
    (ui, host)
}

fn welcomed() -> Settings {
    let mut s = Settings::default();
    s.general.welcomed = true;
    s
}

fn all(ui: &SettingsUi, label: &str) -> Vec<ElementHandle> {
    ElementHandle::find_by_accessible_label(ui.window(), label).collect()
}

fn find(ui: &SettingsUi, label: &str, role: AccessibleRole) -> ElementHandle {
    all(ui, label).into_iter().find(|e| e.accessible_role() == Some(role)).unwrap_or_else(|| {
        let seen: Vec<String> = i_slint_backend_testing::ElementQuery::from_root(ui.window())
            .match_descendants()
            .find_all()
            .into_iter()
            .filter_map(|e| Some(format!("{:?} {:?}", e.accessible_role()?, e.accessible_label()?)))
            .collect();
        panic!("no {role:?} labelled {label:?}; visible: {seen:#?}")
    })
}

fn exists(ui: &SettingsUi, label: &str, role: AccessibleRole) -> bool {
    all(ui, label).iter().any(|e| e.accessible_role() == Some(role))
}

fn click(ui: &SettingsUi, label: &str) {
    find(ui, label, AccessibleRole::Button).invoke_accessible_default_action();
}

fn toggle(ui: &SettingsUi, label: &str) -> bool {
    let s = find(ui, label, AccessibleRole::Switch);
    s.invoke_accessible_default_action();
    s.accessible_checked().unwrap()
}

fn type_into(ui: &SettingsUi, label: &str, text: &str) {
    find(ui, label, AccessibleRole::TextInput).set_accessible_value(text);
}

fn key(ui: &SettingsUi, text: impl Into<slint::SharedString> + Clone) {
    let w = ui.window().window();
    w.dispatch_event(WindowEvent::KeyPressed { text: text.clone().into() });
    w.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
}

#[test]
fn settings_window_scenarios() {
    i_slint_backend_testing::init_no_event_loop();
    general_page();
    welcome_banner();
    navigation();
    presets_create_edit_and_preview();
    preset_centered_and_saved_spot();
    preset_colors_and_switches();
    deleting_presets();
    hotkeys_edit_and_problems();
    hotkey_capture_with_real_key_events();
    leaving_while_capturing_hands_hotkeys_back();
    keyboard_only();
    centered_size_applies_when_done_typing();
    profile_suggestion();
    behavior_page();
    apps_page();
    about_page();
    external_updates();
}

fn general_page() {
    let (ui, host) = open(welcomed());
    assert!(toggle(&ui, "Start with Windows"));
    assert!(host.last().general.start_with_windows);
    assert!(!toggle(&ui, "Show notifications"));
    assert!(!host.last().general.notifications);
    assert!(!toggle(&ui, "Restore windows when Borderless exits"));
    assert!(!host.last().general.restore_on_exit);

    assert!(!exists(&ui, "Restart as administrator", AccessibleRole::Button));
    assert!(toggle(&ui, "Run as administrator"));
    assert!(host.last().general.run_as_admin);
    // Not elevated right now, so a restart is offered.
    click(&ui, "Restart as administrator");
    assert_eq!(*host.requests.borrow(), vec![Request::RestartAsAdmin]);
    ui.set_elevated(true);
    assert!(!exists(&ui, "Restart as administrator", AccessibleRole::Button));

    use borderless_core::startup::Problem;
    assert!(!exists(&ui, "Fix it", AccessibleRole::Button));
    ui.set_startup_problem(Some(Problem::WrongExe));
    assert!(!all(&ui, "Administrator startup needs attention").is_empty());
    ui.set_startup_problem(Some(Problem::Missing));
    assert!(!all(&ui, "Borderless won't start with Windows").is_empty());
    click(&ui, "Fix it");
    assert_eq!(host.requests.borrow().last(), Some(&Request::RepairStartup));
    ui.set_startup_problem(None);
    assert!(!exists(&ui, "Fix it", AccessibleRole::Button));

    ui.set_startup_status("Couldn't create the startup task.");
    assert!(!all(&ui, "Couldn't create the startup task.").is_empty());
}

fn welcome_banner() {
    let (ui, host) = open(Settings::default());
    assert_eq!(ui.window().global::<Bridge>().get_toggle_hotkey(), "Ctrl+Alt+F");
    click(&ui, "Got it");
    assert!(host.last().general.welcomed);
    assert!(!exists(&ui, "Got it", AccessibleRole::Button), "banner dismissed");
}

fn navigation() {
    let (ui, _) = open(welcomed());
    for (label, page) in
        [("Presets", 1), ("Hotkeys", 2), ("Behavior", 3), ("Apps", 4), ("About", 5), ("General", 0)]
    {
        click(&ui, label);
        assert_eq!(ui.window().get_page(), page, "{label}");
    }
    ui.show_page(borderless_ui::Page::Apps);
    assert_eq!(ui.window().get_page(), 4);
}

fn presets_create_edit_and_preview() {
    let (ui, host) = open(welcomed());
    click(&ui, "Presets");
    click(&ui, "New preset");
    let s = host.last();
    assert_eq!(s.presets.len(), 4);
    assert_eq!(s.presets[3].name, "New preset");
    assert_eq!(s.presets[3].id, PresetId(4));

    click(&ui, "Preset New preset"); // expand
    type_into(&ui, "Preset name", "Hades 16:10");
    assert_eq!(host.last().presets[3].name, "Hades 16:10");
    let saves = host.saves();
    type_into(&ui, "Preset name", "   ");
    assert_eq!(host.saves(), saves, "blank names are ignored");

    // Picking "Fill the monitor" (index 2) switches corners to square and shows a preview.
    assert!(!exists(&ui, "Preview", AccessibleRole::Image));
    ui.window().global::<Bridge>().invoke_preset_int(3, "size".into(), 2);
    let p = &host.last().presets[3];
    assert_eq!(p.size, SizeMode::FillMonitor);
    assert_eq!(p.corners, Corners::Square);
    assert!(exists(&ui, "Preview", AccessibleRole::Image));
    ui.window().global::<Bridge>().invoke_preset_int(3, "size".into(), 0);
    assert_eq!(host.last().presets[3].corners, Corners::Rounded, "back to rounded");

    // Duplicating inserts a copy right after.
    click(&ui, "Duplicate");
    let s = host.last();
    assert_eq!(s.presets.len(), 5);
    assert_eq!(s.presets[4].name, "Hades 16:10 copy");
    assert_eq!(s.presets[4].id, PresetId(5));

    // Hotkeys show on the card header.
    assert!(!all(&ui, "Preset Borderless").is_empty());
    let row = ui.window().global::<Bridge>().get_presets();
    use slint::Model;
    assert_eq!(row.row_data(0).unwrap().hotkeys, "Ctrl+Alt+F");
    assert_eq!(row.row_data(2).unwrap().hotkeys, "");

    // Unknown fields and bad indices are ignored.
    let saves = host.saves();
    let b = ui.window().global::<Bridge>();
    b.invoke_preset_int(99, "size".into(), 2);
    b.invoke_preset_int(0, "bogus".into(), 2);
    b.invoke_preset_int(0, "size".into(), 42);
    b.invoke_preset_bool(0, "bogus".into(), true);
    b.invoke_preset_text(0, "bogus".into(), "x".into());
    b.invoke_preset_int(0, "fixed-w".into(), 5);
    assert_eq!(host.saves(), saves);
}

fn preset_centered_and_saved_spot() {
    let (ui, host) = open(welcomed());
    click(&ui, "Presets");
    click(&ui, "Preset Centered 16:9");
    let b = ui.window().global::<Bridge>();

    let aspect = find(&ui, "Aspect width", AccessibleRole::Spinbox);
    aspect.set_accessible_value("21");
    assert_eq!(
        host.last().presets[2].size,
        SizeMode::Centered { size: CenteredSize::Aspect { w: 21, h: 9 }, within_work_area: false }
    );
    assert!(toggle(&ui, "Stay within the work area"));
    b.invoke_preset_bool(2, "centered-aspect".into(), false);
    assert_eq!(
        host.last().presets[2].size,
        SizeMode::Centered { size: CenteredSize::Fixed { w: 1920, h: 1080 }, within_work_area: true }
    );
    find(&ui, "Width", AccessibleRole::Spinbox).set_accessible_value("2560");
    find(&ui, "Height", AccessibleRole::Spinbox).set_accessible_value("1440");
    assert_eq!(
        host.last().presets[2].size,
        SizeMode::Centered { size: CenteredSize::Fixed { w: 2560, h: 1440 }, within_work_area: true }
    );

    // Saved spot: Capture asks the app, which reports back.
    b.invoke_preset_int(2, "size".into(), 5);
    assert!(!all(&ui, "No spot saved yet").is_empty());
    click(&ui, "Capture");
    assert_eq!(*host.requests.borrow(), vec![Request::CaptureSpot(PresetId(3))]);
    ui.set_preset_spot(PresetId(3), Rect::new(1288, 16, 2544, 1360));
    assert_eq!(
        host.last().presets[2].size,
        SizeMode::SavedRect { rect: Some(Rect::new(1288, 16, 2544, 1360)) }
    );
    assert!(!all(&ui, "Saved spot: 1288, 16 — 2544 × 1360").is_empty());
    let saves = host.saves();
    ui.set_preset_spot(PresetId(77), Rect::default());
    assert_eq!(host.saves(), saves, "unknown preset");
}

fn preset_colors_and_switches() {
    let (ui, host) = open(welcomed());
    click(&ui, "Presets");
    click(&ui, "Preset Borderless");
    let b = ui.window().global::<Bridge>();

    b.invoke_preset_int(0, "border".into(), 2);
    assert_eq!(host.last().presets[0].border, Border::Color { rgb: 0x0078D4 });
    type_into(&ui, "Border color", "#ff8800");
    assert_eq!(host.last().presets[0].border, Border::Color { rgb: 0xFF8800 });
    let saves = host.saves();
    type_into(&ui, "Border color", "#ff88"); // incomplete while typing
    assert_eq!(host.saves(), saves);
    b.invoke_preset_int(0, "border".into(), 1);
    assert_eq!(host.last().presets[0].border, Border::Hidden);
    b.invoke_preset_int(0, "corners".into(), 1);
    assert_eq!(host.last().presets[0].corners, Corners::Small);

    assert!(toggle(&ui, "Black out the rest of the screen"));
    assert!(host.last().presets[0].black_out);
    type_into(&ui, "Black-out color", "#202020");
    assert_eq!(host.last().presets[0].black_out_color, 0x202020);
    assert!(toggle(&ui, "Lock the cursor to the window"));
    assert!(host.last().presets[0].lock_cursor);
    assert!(toggle(&ui, "Always on top"));
    assert!(host.last().presets[0].always_on_top);
    assert!(!toggle(&ui, "Remove leftover edges"));
    assert!(!host.last().presets[0].strip_edges);
}

fn deleting_presets() {
    let (ui, host) = open(welcomed());
    click(&ui, "Presets");
    let b = ui.window().global::<Bridge>();

    // Unused preset: deleted straight away.
    b.invoke_delete_preset(2);
    assert_eq!(host.last().presets.len(), 2);

    // In use: a warning first; cancel keeps it.
    click(&ui, "Preset Borderless fullscreen");
    let saves = host.saves();
    b.invoke_delete_preset(1);
    assert_eq!(host.saves(), saves);
    assert!(
        !all(&ui, "Used by Ctrl+Alt+Shift+F. Deleting it removes its hotkeys, and those apps switch to “Borderless”.")
            .is_empty(),
        "warning shown"
    );
    click(&ui, "Cancel");
    b.invoke_delete_preset(1);
    click(&ui, "Delete anyway");
    let s = host.last();
    assert_eq!(s.presets.len(), 1);
    assert!(!s.bindings.iter().any(|b| b.action == Action::TogglePreset { preset: PresetId(2) }));

    // The last preset can't go.
    b.invoke_delete_preset(0);
    b.invoke_confirm_delete_preset(0);
    assert_eq!(host.last().presets.len(), 1);
    b.invoke_cancel_delete_preset(5);
    b.invoke_confirm_delete_preset(5);
}

fn hotkeys_edit_and_problems() {
    let (ui, host) = open(welcomed());
    click(&ui, "Hotkeys");
    assert_eq!(all(&ui, "Hotkey").len(), 3);
    let b = ui.window().global::<Bridge>();

    b.invoke_set_binding_hotkey(0, "g".into(), true, true, false, false);
    assert_eq!(host.last().bindings[0].hotkey.to_string(), "Ctrl+Alt+G");

    // Shift+G alone isn't allowed; an unknown key isn't either.
    let saves = host.saves();
    b.invoke_set_binding_hotkey(0, "g".into(), false, false, true, false);
    assert!(!all(&ui, "⚠ Add Ctrl, Alt or Win to this key.").is_empty());
    b.invoke_set_binding_hotkey(0, "é".into(), true, false, false, false);
    assert!(!all(&ui, "⚠ That key can't be used in a hotkey.").is_empty());
    assert_eq!(host.saves(), saves);

    // Duplicates are flagged on both rows.
    b.invoke_set_binding_hotkey(1, "g".into(), true, true, false, false);
    assert_eq!(all(&ui, "⚠ This hotkey is used twice; only one of them will work.").len(), 2);

    // Hotkeys another app holds (reported by the app).
    ui.set_registration_failures(vec![2]);
    assert!(!all(&ui, "⚠ Another app is already using this hotkey.").is_empty());

    // Change an action through its list (index 3 = Restore all, after the 3 presets).
    b.invoke_set_binding_action(0, 3 + 1);
    assert_eq!(host.last().bindings[0].action, Action::ToggleAlwaysOnTop);
    let saves = host.saves();
    b.invoke_set_binding_action(0, 99);
    b.invoke_set_binding_action(7, 0);
    assert_eq!(host.saves(), saves);

    click(&ui, "Add hotkey");
    let s = host.last();
    assert_eq!(s.bindings.len(), 4);
    assert_eq!(s.bindings[3].hotkey.to_string(), "Ctrl+Alt+1");
    click(&ui, "Remove Ctrl+Alt+1");
    assert_eq!(host.last().bindings.len(), 3);
}

fn hotkey_capture_with_real_key_events() {
    let (ui, host) = open(welcomed());
    click(&ui, "Hotkeys");
    let boxes = all(&ui, "Hotkey");
    boxes[0].invoke_accessible_default_action(); // focus = start listening
    assert_eq!(*host.captures.borrow(), vec![true], "global hotkeys paused while listening");

    // Hold Ctrl and Alt, press K.
    let w = ui.window().window();
    w.dispatch_event(WindowEvent::KeyPressed { text: Key::Control.into() });
    w.dispatch_event(WindowEvent::KeyPressed { text: Key::Alt.into() });
    key(&ui, "k");
    w.dispatch_event(WindowEvent::KeyReleased { text: Key::Alt.into() });
    w.dispatch_event(WindowEvent::KeyReleased { text: Key::Control.into() });
    assert_eq!(host.last().bindings[0].hotkey.to_string(), "Ctrl+Alt+K");
    assert_eq!(*host.captures.borrow(), vec![true, false], "listening stops after a capture");

    // Esc cancels without changing anything.
    boxes[1].invoke_accessible_default_action();
    let saves = host.saves();
    key(&ui, Key::Escape);
    assert_eq!(host.saves(), saves);

    // Backspace removes the hotkey.
    all(&ui, "Hotkey")[1].invoke_accessible_default_action();
    key(&ui, Key::Backspace);
    assert_eq!(host.last().bindings.len(), 2);
}

fn leaving_while_capturing_hands_hotkeys_back() {
    // Closing the window.
    let (ui, host) = open(welcomed());
    click(&ui, "Hotkeys");
    all(&ui, "Hotkey")[0].invoke_accessible_default_action();
    drop(ui);
    assert_eq!(*host.captures.borrow(), vec![true, false]);

    // Going to another page, by clicking or from the app.
    let (ui, host) = open(welcomed());
    click(&ui, "Hotkeys");
    all(&ui, "Hotkey")[0].invoke_accessible_default_action();
    click(&ui, "General");
    assert_eq!(*host.captures.borrow(), vec![true, false]);
    click(&ui, "Hotkeys");
    all(&ui, "Hotkey")[0].invoke_accessible_default_action();
    ui.show_page(borderless_ui::Page::Apps);
    assert_eq!(*host.captures.borrow(), vec![true, false, true, false]);
}

fn keyboard_only() {
    let (ui, host) = open(welcomed());
    // Tab to the second navigation item and open it with Space.
    key(&ui, Key::Tab);
    key(&ui, Key::Tab);
    key(&ui, Key::Space);
    assert_eq!(ui.window().get_page(), 1);
    key(&ui, Key::Tab);
    key(&ui, Key::Return);
    assert_eq!(ui.window().get_page(), 2);
    // On to the first hotkey: focus alone doesn't listen, Enter does.
    for _ in 0..4 {
        key(&ui, Key::Tab);
    }
    assert!(host.captures.borrow().is_empty());
    key(&ui, Key::Return);
    assert_eq!(*host.captures.borrow(), vec![true]);
    host.numpad.set(Some("Num5"));
    let w = ui.window().window();
    w.dispatch_event(WindowEvent::KeyPressed { text: Key::Control.into() });
    key(&ui, "5");
    w.dispatch_event(WindowEvent::KeyReleased { text: Key::Control.into() });
    assert_eq!(host.last().bindings[0].hotkey.to_string(), "Ctrl+Num5");
}

fn centered_size_applies_when_done_typing() {
    let (ui, host) = open(welcomed());
    click(&ui, "Presets");
    click(&ui, "Preset Centered 16:9");
    let b = ui.window().global::<Bridge>();
    b.invoke_preset_bool(2, "centered-aspect".into(), false);
    let saves = host.saves();
    let field = find(&ui, "Width", AccessibleRole::Spinbox);
    let (at, size) = (field.absolute_position(), field.size());
    let position = slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
    let w = ui.window().window();
    let button = slint::platform::PointerEventButton::Left;
    w.dispatch_event(WindowEvent::PointerPressed { position, button });
    w.dispatch_event(WindowEvent::PointerReleased { position, button });
    key(&ui, Key::End);
    for _ in 0..4 {
        key(&ui, Key::Backspace);
    }
    for d in ["2", "5", "6", "0"] {
        key(&ui, d);
    }
    assert_eq!(host.saves(), saves, "nothing applied while typing");
    key(&ui, Key::Return);
    assert_eq!(host.saves(), saves + 1);
    let width = |host: &RecordingHost| match host.last().presets[2].size {
        SizeMode::Centered { size: CenteredSize::Fixed { w, .. }, .. } => w,
        other => panic!("{other:?}"),
    };
    assert_eq!(width(&host), 2560);
    field.set_accessible_value("99999");
    assert_eq!(host.saves(), saves + 1, "out of range is ignored");
}

fn profile_suggestion() {
    let mut s = welcomed();
    for exe in ["Wow.exe", "Wow.exe", "Wow.exe", "Wow.exe", "poe.exe", "poe.exe", "poe.exe"] {
        s.note_manual_use(exe, PresetId(2));
    }
    let (ui, host) = open(s);
    click(&ui, "Apps");
    click(&ui, "Yes, always");
    assert_eq!(host.last().profiles[0].exe, "Wow.exe");
    click(&ui, "No thanks");
    assert_eq!(host.last().profiles.len(), 1);
    assert!(!exists(&ui, "No thanks", AccessibleRole::Button));
}

fn behavior_page() {
    let (ui, host) = open(welcomed());
    click(&ui, "Behavior");
    find(&ui, "Check interval", AccessibleRole::Spinbox).set_accessible_value("250");
    assert_eq!(host.last().behavior.interval_ms, 250);
    find(&ui, "Give up count", AccessibleRole::Spinbox).set_accessible_value("5");
    find(&ui, "Give up seconds", AccessibleRole::Spinbox).set_accessible_value("10");
    let v = host.last().behavior;
    assert_eq!((v.give_up_count, v.give_up_window_ms), (5, 10_000));

    assert!(!toggle(&ui, "Keep title bars off"));
    assert!(!host.last().behavior.watch);
    assert!(!exists(&ui, "Check interval", AccessibleRole::Spinbox), "hidden when off");
    assert!(!toggle(&ui, "Ignore maximized windows"));
    assert!(!host.last().behavior.ignore_maximized);

    type_into(&ui, "Program to exclude", "OBS64");
    click(&ui, "Add excluded app");
    assert_eq!(host.last().behavior.excluded_apps, vec!["OBS64.exe".to_string()]);
    let saves = host.saves();
    type_into(&ui, "Program to exclude", "obs64.exe");
    click(&ui, "Add excluded app");
    type_into(&ui, "Program to exclude", "  ");
    click(&ui, "Add excluded app");
    assert_eq!(host.saves(), saves, "duplicates and blanks are ignored");
    click(&ui, "Remove OBS64.exe");
    assert!(host.last().behavior.excluded_apps.is_empty());
    ui.window().global::<Bridge>().invoke_remove_excluded(3);
}

fn apps_page() {
    let (ui, host) = open(welcomed());
    host.windows.borrow_mut().push(RunningWindow { exe: "Hades2.exe".into(), title: "Hades II".into() });
    click(&ui, "Apps");
    click(&ui, "Refresh");
    click(&ui, "Add selected window");
    let p = &host.last().profiles[0];
    assert_eq!((p.name.as_str(), p.exe.as_str()), ("Hades II", "Hades2.exe"));
    assert!(p.auto_apply);

    click(&ui, "App Hades II"); // expand
    assert!(!toggle(&ui, "Make borderless automatically"));
    assert!(!host.last().profiles[0].auto_apply);
    let b = ui.window().global::<Bridge>();
    b.invoke_profile_int(0, "preset".into(), 2);
    assert_eq!(host.last().profiles[0].preset, PresetId(3));
    find(&ui, "Delay", AccessibleRole::Spinbox).set_accessible_value("5");
    assert_eq!(host.last().profiles[0].delay_ms, 5000);
    type_into(&ui, "Window class contains", "Unity");
    assert_eq!(host.last().profiles[0].class_contains.as_deref(), Some("Unity"));
    type_into(&ui, "Window class contains", "");
    assert_eq!(host.last().profiles[0].class_contains, None);
    type_into(&ui, "Window title contains", "Hades");
    assert_eq!(host.last().profiles[0].title_contains.as_deref(), Some("Hades"));
    type_into(&ui, "App name", "Hades 2");
    assert_eq!(host.last().profiles[0].name, "Hades 2");

    // A game that won't stay borderless, flagged by the app.
    let mut s = host.last();
    s.profiles[0].wont_stay = true;
    ui.set_settings(s);
    click(&ui, "Try again");
    assert!(!host.last().profiles[0].wont_stay);

    type_into(&ui, "Program name", "game");
    click(&ui, "Add program");
    assert_eq!(host.last().profiles[1].exe, "game.exe");

    let saves = host.saves();
    b.invoke_profile_bool(9, "auto-apply".into(), true);
    b.invoke_profile_bool(0, "bogus".into(), true);
    b.invoke_profile_int(0, "preset".into(), 99);
    b.invoke_profile_int(0, "bogus".into(), 1);
    b.invoke_profile_text(0, "bogus".into(), "x".into());
    b.invoke_add_profile_from_window(9);
    assert_eq!(host.saves(), saves);

    click(&ui, "Remove app Hades 2");
    assert_eq!(host.last().profiles.len(), 1);
}

fn about_page() {
    let (ui, host) = open(welcomed());
    click(&ui, "About");
    assert!(!all(&ui, "Borderless 1.2.3").is_empty());
    click(&ui, "Open settings folder");
    click(&ui, "Open logs folder");
    click(&ui, "Check now");
    assert!(!exists(&ui, "Open the download page", AccessibleRole::Button));
    ui.set_update_status("Version 9 is available.", true);
    click(&ui, "Open the download page");
    assert!(toggle(&ui, "Check for updates automatically"));
    assert!(host.last().general.check_updates);
    click(&ui, "Record");
    assert_eq!(
        *host.requests.borrow(),
        vec![
            Request::OpenSettingsFolder,
            Request::OpenLogsFolder,
            Request::CheckUpdates,
            Request::OpenReleasePage,
            Request::RecordDiagnostics
        ]
    );
    ui.set_diag_status("Recording Hades2.exe…");
    assert!(!all(&ui, "Recording Hades2.exe…").is_empty());
}

fn external_updates() {
    let (ui, host) = open(welcomed());
    let mut s = Settings::default();
    s.general.welcomed = true;
    s.general.start_with_windows = true;
    ui.set_settings(s.clone());
    assert_eq!(host.saves(), 0, "external changes aren't echoed back");
    assert!(find(&ui, "Start with Windows", AccessibleRole::Switch).accessible_checked().unwrap());
    assert_eq!(ui.settings(), s);
    ui.set_monitor(Monitor { bounds: Rect::new(0, 0, 1920, 1080), work: Rect::new(0, 0, 1920, 1040) });
    assert!((ui.window().global::<Bridge>().get_monitor_aspect() - 16.0 / 9.0).abs() < 1e-4);
    ui.set_status("Paused");
    assert!(!all(&ui, "Paused").is_empty());
}
