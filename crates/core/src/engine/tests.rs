use super::*;
use crate::geom::Rect;
use crate::platform::fake::{FakeApi, FakeWindow, NORMAL_EX_STYLE, NORMAL_STYLE, SIDE, ULTRAWIDE};
use crate::platform::{BorderColor, CornerPreference};
use crate::settings::{Border, CenteredSize, Profile};

const BORDERLESS: PresetId = PresetId(1);
const FULLSCREEN: PresetId = PresetId(2);
const CENTERED: PresetId = PresetId(3);

// Client 2542x1328 at (1289,47), as in the Guild Wars 2 logs.
fn game() -> FakeWindow {
    FakeWindow::captioned("game.exe", Rect::new(1289, 47, 2542, 1328))
}

fn engine_with(api: FakeApi, settings: Settings) -> Engine<FakeApi> {
    Engine::new(api, settings, None)
}

fn engine(api: FakeApi) -> Engine<FakeApi> {
    engine_with(api, Settings::default())
}

fn toggle(e: &mut Engine<FakeApi>, w: WindowId, preset: PresetId) -> Outcome {
    e.run(Action::TogglePreset { preset }, Some(w))
}

fn skipped(reason: Skip) -> Outcome {
    Outcome::Skipped { exe: Some("game.exe".into()), reason }
}

fn profile(exe: &str, preset: PresetId, delay_ms: u32) -> Profile {
    Profile {
        id: ProfileId(7),
        name: exe.into(),
        exe: exe.into(),
        class_contains: None,
        title_contains: None,
        preset,
        auto_apply: true,
        delay_ms,
        wont_stay: false,
    }
}

// ---- Basic toggle (milestone 1 behaviour) ----

#[test]
fn borderless_keeps_visible_outline() {
    let api = FakeApi::new();
    let w = api.add(game());
    let visible_before = api.get(w).visible_outline();
    let mut e = engine(api);

    assert_eq!(toggle(&mut e, w, BORDERLESS), Outcome::Applied);
    let after = e.api().get(w);
    assert_eq!(after.style & style::FRAME, 0);
    assert_eq!(after.ex_style & style::WS_EX_EDGES, 0);
    assert_eq!(after.rect, visible_before, "window should fill its old visible outline");
    assert_eq!(after.client(), visible_before, "game area grows into the title bar's space");
    assert_eq!(after.corner, CornerPreference::Round);
    assert_eq!(after.border, BorderColor::Default);
    assert!(!after.topmost());
    assert!(e.is_borderless(w));
}

#[test]
fn same_preset_again_restores_exactly() {
    let api = FakeApi::new();
    let w = api.add(game());
    let before = api.get(w);
    let mut e = engine(api);

    toggle(&mut e, w, BORDERLESS);
    assert_eq!(toggle(&mut e, w, BORDERLESS), Outcome::Restored);
    let after = e.api().get(w);
    assert_eq!((after.style, after.ex_style, after.rect), (before.style, before.ex_style, before.rect));
    assert_eq!(after.corner, CornerPreference::Default);
    assert_eq!(after.border, BorderColor::Default);
    assert!(!e.is_borderless(w));
}

#[test]
fn edges_are_kept_when_the_preset_says_so() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut s = Settings::default();
    s.presets[0].strip_edges = false;
    let mut e = engine_with(api, s);
    toggle(&mut e, w, BORDERLESS);
    assert_eq!(e.api().get(w).ex_style, NORMAL_EX_STYLE);
}

#[test]
fn already_borderless_windows_are_left_alone() {
    let api = FakeApi::new();
    let mut popup = game();
    popup.style = 0x9400_0000; // WS_POPUP | WS_VISIBLE
    let w = api.add(popup.clone());
    let mut e = engine(api);

    assert_eq!(toggle(&mut e, w, BORDERLESS), skipped(Skip::NoTitleBar));
    assert_eq!(e.api().get(w).style, popup.style, "must never gain a frame");
}

#[test]
fn maximized_and_minimized_windows() {
    let api = FakeApi::new();
    let mut g = game();
    g.show = ShowState::Maximized;
    let max = api.add(g.clone());
    g.show = ShowState::Minimized;
    let min = api.add(g);
    let mut e = engine(api);
    assert_eq!(toggle(&mut e, max, BORDERLESS), skipped(Skip::Maximized));
    assert_eq!(toggle(&mut e, min, BORDERLESS), skipped(Skip::Minimized));

    let mut s = Settings::default();
    s.behavior.ignore_maximized = false;
    e.set_settings(s);
    assert_eq!(toggle(&mut e, max, BORDERLESS), Outcome::Applied, "un-maximized first");
    assert_eq!(e.api().get(max).show, ShowState::Normal);
    assert_eq!(toggle(&mut e, min, BORDERLESS), skipped(Skip::Minimized), "minimized is always skipped");
}

#[test]
fn excluded_apps_are_never_touched() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut s = Settings::default();
    s.behavior.excluded_apps.push("GAME.exe".into());
    let mut e = engine_with(api, s);
    assert_eq!(toggle(&mut e, w, BORDERLESS), skipped(Skip::Excluded));
    assert_eq!(e.api().get(w).style, NORMAL_STYLE);
    assert_eq!(e.run(Action::SaveActiveAsProfile, Some(w)), Outcome::Ignored);
}

#[test]
fn access_denied_rolls_back_and_reports() {
    let api = FakeApi::new();
    let mut g = game();
    g.access_denied = true;
    let w = api.add(g);
    let mut e = engine(api);

    assert_eq!(
        toggle(&mut e, w, BORDERLESS),
        Outcome::Failed(Notice::AccessDenied { exe: Some("game.exe".into()) })
    );
    assert!(!e.is_borderless(w));
    assert_eq!(e.api().get(w).style, NORMAL_STYLE);
    assert_eq!(e.api().get(w).ex_style, NORMAL_EX_STYLE);
    assert_eq!(
        e.run(Action::ToggleAlwaysOnTop, Some(w)),
        Outcome::Failed(Notice::AccessDenied { exe: Some("game.exe".into()) })
    );
}

#[test]
fn unknown_preset_or_missing_window_is_ignored() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    assert_eq!(toggle(&mut e, w, PresetId(99)), Outcome::Ignored);
    assert_eq!(e.run(Action::TogglePreset { preset: BORDERLESS }, None), Outcome::Ignored);
    assert_eq!(e.run(Action::NextMonitor, Some(WindowId(0x9999))), Outcome::Ignored);
    assert!(!e.is_borderless(w));
}

// ---- Size modes and switching ----

#[test]
fn size_modes() {
    let api = FakeApi::new();
    let w = api.add(game());
    let client_before = api.get(w).client();
    let mut s = Settings::default();
    s.presets.push(Preset::new(PresetId(4), "Game size", SizeMode::KeepGameSize));
    s.presets.push(Preset::new(PresetId(5), "Work area", SizeMode::FillWorkArea));
    let mut e = engine_with(api, s);

    let rect = |e: &Engine<FakeApi>| e.api().get(w).rect;
    toggle(&mut e, w, PresetId(4));
    assert_eq!(rect(&e), client_before, "resolution unchanged");
    assert_eq!(toggle(&mut e, w, FULLSCREEN), Outcome::Switched);
    assert_eq!(rect(&e), ULTRAWIDE.bounds);
    assert_eq!(e.api().get(w).corner, CornerPreference::DoNotRound, "fill modes are square");
    toggle(&mut e, w, PresetId(5));
    assert_eq!(rect(&e), ULTRAWIDE.work);
    toggle(&mut e, w, CENTERED);
    assert_eq!(rect(&e), Rect::new(1280, 0, 2560, 1440));
}

#[test]
fn switching_keeps_the_original_for_restore() {
    let api = FakeApi::new();
    let w = api.add(game());
    let before = api.get(w);
    let mut e = engine(api);

    toggle(&mut e, w, BORDERLESS);
    assert_eq!(toggle(&mut e, w, FULLSCREEN), Outcome::Switched);
    assert_eq!(e.session(w).unwrap().preset.id, FULLSCREEN);
    assert_eq!(toggle(&mut e, w, FULLSCREEN), Outcome::Restored);
    assert_eq!(e.api().get(w).rect, before.rect);
    assert_eq!(e.api().get(w).style, before.style);
}

#[test]
fn appearance_options_are_applied() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut s = Settings::default();
    s.presets[0].corners = crate::settings::Corners::Small;
    s.presets[0].border = Border::Color { rgb: 0x123456 };
    s.presets[1].border = Border::Hidden;
    let mut e = engine_with(api, s);
    toggle(&mut e, w, BORDERLESS);
    assert_eq!(e.api().get(w).corner, CornerPreference::RoundSmall);
    assert_eq!(e.api().get(w).border, BorderColor::Rgb(0x123456));
    toggle(&mut e, w, FULLSCREEN);
    assert_eq!(e.api().get(w).border, BorderColor::None);
}

#[test]
fn editing_a_preset_updates_windows_using_it() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, FULLSCREEN);

    let mut s = e.settings().clone();
    s.preset_mut(FULLSCREEN).unwrap().size = SizeMode::FillWorkArea;
    e.set_settings(s);
    assert_eq!(e.api().get(w).rect, ULTRAWIDE.work);
    assert_eq!(e.session(w).unwrap().preset.size, SizeMode::FillWorkArea);
}

#[test]
fn deleting_the_preset_in_use_keeps_the_window_restorable() {
    let api = FakeApi::new();
    let w = api.add(game());
    let before = api.get(w).rect;
    let mut e = engine(api);
    toggle(&mut e, w, CENTERED);
    let mut s = e.settings().clone();
    s.delete_preset(CENTERED);
    e.set_settings(s);
    assert!(e.is_borderless(w));
    assert!(e.restore(w));
    assert_eq!(e.api().get(w).rect, before);
}

// ---- Watcher ----

#[test]
fn watcher_restrips_a_returning_frame() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    let footprint = e.api().get(w).rect;

    // The game puts its frame back once (e.g. after a resolution change).
    e.api().with(w, |g| g.style |= style::FRAME);
    assert!(e.tick(1000).is_empty());
    let g = e.api().get(w);
    assert_eq!(g.style & style::FRAME, 0);
    assert_eq!(g.rect, footprint);
    assert!(e.is_borderless(w));
}

#[test]
fn watcher_can_be_turned_off() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut s = Settings::default();
    s.behavior.watch = false;
    let mut e = engine_with(api, s);
    toggle(&mut e, w, BORDERLESS);
    e.api().with(w, |g| g.style |= style::FRAME);
    e.tick(100);
    assert_ne!(e.api().get(w).style & style::FRAME, 0);
    assert!(e.is_borderless(w), "still tracked, so the hotkey restores it");
}

#[test]
fn games_that_fight_back_are_restored_with_a_notice() {
    let api = FakeApi::new();
    let w = api.add(game());
    let before = api.get(w);
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    e.api().with(w, |g| {
        g.fights = true;
        g.style |= style::FRAME;
    });

    let mut notices = Vec::new();
    for t in 0..10 {
        notices.extend(e.tick(t * 100));
    }
    assert_eq!(notices, vec![Notice::WontStayBorderless { exe: Some("game.exe".into()), profile: None }]);
    assert!(!e.is_borderless(w));
    assert_eq!(e.api().get(w).rect, before.rect, "put back where it started");
}

#[test]
fn give_up_threshold_is_respected() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    e.api().with(w, |g| g.fights = true);
    for t in 0..3 {
        e.api().with(w, |g| g.style |= style::FRAME);
        assert!(e.tick(t * 100).is_empty(), "three returns are tolerated");
    }
    e.api().with(w, |g| g.style |= style::FRAME);
    assert_eq!(e.tick(300).len(), 1, "the fourth gives up");
}

#[test]
fn occasional_returns_spread_out_do_not_give_up() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    for t in 0..10 {
        e.api().with(w, |g| g.style |= style::FRAME);
        assert!(e.tick(t * 5000).is_empty());
    }
    assert!(e.is_borderless(w));
}

#[test]
fn minimized_borderless_windows_are_not_touched_by_the_watcher() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    e.api().with(w, |g| {
        g.show = ShowState::Minimized;
        g.style |= style::FRAME;
    });
    e.tick(100);
    assert_ne!(e.api().get(w).style & style::FRAME, 0);
}

#[test]
fn moving_a_borderless_window_moves_the_restore_target() {
    let api = FakeApi::new();
    let w = api.add(game());
    let before = api.get(w);
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);

    // FancyZones moves it 100 px left and makes it 40 px shorter.
    e.api().with(w, |g| {
        g.rect.x -= 100;
        g.rect.h -= 40;
    });
    e.tick(100);
    toggle(&mut e, w, BORDERLESS);
    let after = e.api().get(w);
    assert_eq!(after.rect, Rect::new(before.rect.x - 100, before.rect.y, before.rect.w, before.rect.h - 40));
}

#[test]
fn closed_windows_are_forgotten_and_release_extras() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, CENTERED); // black-out + cursor lock
    assert!(e.api().clip().is_some());
    assert_eq!(e.api().curtains().len(), 1);
    e.api().close(w);
    e.tick(100);
    assert!(!e.is_borderless(w));
    assert!(e.api().clip().is_none());
    assert!(e.api().curtains().is_empty());
}

#[test]
fn state_survives_a_restart_but_rejects_reused_handles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.json");

    let api = FakeApi::new();
    let kept = api.add(game());
    let reused = api.add(game());
    let mut e = Engine::new(api, Settings::default(), Some(path.clone()));
    toggle(&mut e, kept, CENTERED);
    toggle(&mut e, reused, BORDERLESS);
    let before = e.session(kept).unwrap().original.rect;

    // "Restart": a new engine over the same windows, where one HWND now
    // belongs to a different program.
    let Engine { api, .. } = e;
    api.with(reused, |g| g.exe = "other.exe".into());
    let mut e = Engine::new(api, Settings::default(), Some(path));
    assert!(e.is_borderless(kept));
    assert!(!e.is_borderless(reused));
    assert_eq!(e.session(kept).unwrap().preset.id, CENTERED);
    assert_eq!(toggle(&mut e, kept, CENTERED), Outcome::Restored);
    assert_eq!(e.api().get(kept).rect, before);
}

// ---- Extras ----

#[test]
fn always_on_top_from_a_preset_and_restored_after() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut s = Settings::default();
    s.presets[0].always_on_top = true;
    let mut e = engine_with(api, s);
    toggle(&mut e, w, BORDERLESS);
    assert!(e.api().get(w).topmost());

    // The game drops topmost; the watcher puts it back.
    e.api().set_topmost(w, false).unwrap();
    e.tick(100);
    assert!(e.api().get(w).topmost());

    toggle(&mut e, w, BORDERLESS);
    assert!(!e.api().get(w).topmost(), "original state back");
}

#[test]
fn a_window_that_was_already_topmost_stays_topmost() {
    let api = FakeApi::new();
    let w = api.add(game());
    api.set_topmost(w, true).unwrap();
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    assert!(e.api().get(w).topmost());
    toggle(&mut e, w, BORDERLESS);
    assert!(e.api().get(w).topmost());
}

#[test]
fn toggle_always_on_top_works_on_any_window() {
    let api = FakeApi::new();
    let plain = api.add(game());
    let bl = api.add(game());
    let mut e = engine(api);
    assert_eq!(e.run(Action::ToggleAlwaysOnTop, Some(plain)), Outcome::Done);
    assert!(e.api().get(plain).topmost());
    e.run(Action::ToggleAlwaysOnTop, Some(plain));
    assert!(!e.api().get(plain).topmost());

    toggle(&mut e, bl, BORDERLESS);
    e.run(Action::ToggleAlwaysOnTop, Some(bl));
    assert!(e.session(bl).unwrap().topmost);
    e.tick(100);
    assert!(e.api().get(bl).topmost(), "watcher keeps the toggled state");
    toggle(&mut e, bl, BORDERLESS);
    assert!(!e.api().get(bl).topmost(), "restore returns to the original");
}

#[test]
fn cursor_lock_follows_the_foreground_window() {
    let api = FakeApi::new();
    let w = api.add(game());
    let other = api.add(game());
    api.set_foreground(Some(w));
    let mut e = engine(api);
    toggle(&mut e, w, CENTERED);
    let game_area = e.api().get(w).client();
    assert_eq!(e.api().clip(), Some(game_area));

    e.api().set_foreground(Some(other));
    e.refresh_extras();
    assert_eq!(e.api().clip(), None, "released when the game loses focus");

    e.api().set_foreground(Some(w));
    e.refresh_extras();
    assert_eq!(e.api().clip(), Some(game_area));

    assert_eq!(e.run(Action::ToggleCursorLock, Some(w)), Outcome::Done);
    assert_eq!(e.api().clip(), None);
    e.run(Action::ToggleCursorLock, Some(w));
    assert_eq!(e.api().clip(), Some(game_area));

    e.run(Action::Pause, None);
    assert!(e.is_paused());
    assert_eq!(e.api().clip(), None, "pause releases the cursor");
    e.run(Action::Pause, None);
    assert_eq!(e.api().clip(), Some(game_area));

    toggle(&mut e, w, CENTERED);
    assert_eq!(e.api().clip(), None, "restore releases the cursor");
    assert_eq!(
        e.run(Action::ToggleCursorLock, Some(other)),
        Outcome::Skipped { exe: e.api().process_name(other), reason: Skip::NotBorderless }
    );
}

#[test]
fn black_out_curtain_sits_beneath_the_game_while_it_is_in_front() {
    let api = FakeApi::new();
    let w = api.add(game());
    let other = api.add(game());
    api.set_foreground(Some(w));
    let mut s = Settings::default();
    s.presets[2].black_out_color = 0x202020;
    let mut e = engine_with(api, s);
    toggle(&mut e, w, CENTERED);
    let c = e.api().curtains();
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].rgb, 0x202020);
    assert_eq!(c[0].shown, Some((ULTRAWIDE.bounds, w)));

    // Ticks don't keep re-placing it.
    let placements = e.api().curtain_placements.get();
    for t in 0..5 {
        e.tick(t * 100);
    }
    assert_eq!(e.api().curtain_placements.get(), placements);

    e.api().set_foreground(Some(other));
    e.refresh_extras();
    assert_eq!(e.api().curtains()[0].shown, None);
    e.api().set_foreground(Some(w));
    e.refresh_extras();
    assert_eq!(e.api().curtains()[0].shown, Some((ULTRAWIDE.bounds, w)));

    // Switching to a preset without black-out removes it.
    toggle(&mut e, w, BORDERLESS);
    assert!(e.api().curtains().is_empty());
    toggle(&mut e, w, CENTERED);
    assert_eq!(e.api().curtains().len(), 1);
    toggle(&mut e, w, CENTERED);
    assert!(e.api().curtains().is_empty(), "destroyed on restore");
}

#[test]
fn black_out_survives_curtain_creation_failing() {
    let api = FakeApi::new();
    api.curtains_fail.set(true);
    let w = api.add(game());
    let mut e = engine(api);
    assert_eq!(toggle(&mut e, w, CENTERED), Outcome::Applied);
    assert!(e.api().curtains().is_empty());
}

#[test]
fn release_extras_lets_go_without_restoring() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, CENTERED);
    e.release_extras();
    assert!(e.api().clip().is_none());
    assert!(e.api().curtains().is_empty());
    assert!(e.is_borderless(w), "windows stay as they are");
}

// ---- Next monitor ----

#[test]
fn next_monitor_moves_borderless_and_plain_windows() {
    let api = FakeApi::new();
    api.set_monitors(vec![ULTRAWIDE, SIDE]);
    let fs = api.add(game());
    let plain = api.add(FakeWindow::captioned("app.exe", Rect::new(1288, 47, 2544, 1328)));
    let mut e = engine(api);

    toggle(&mut e, fs, FULLSCREEN);
    assert_eq!(e.run(Action::NextMonitor, Some(fs)), Outcome::Done);
    assert_eq!(e.api().get(fs).rect, SIDE.bounds, "fill modes refit to the new monitor");
    e.run(Action::NextMonitor, Some(fs));
    assert_eq!(e.api().get(fs).rect, ULTRAWIDE.bounds, "wraps around");

    let before = e.api().get(plain).rect;
    assert_eq!(e.run(Action::NextMonitor, Some(plain)), Outcome::Done);
    assert_eq!(e.api().get(plain).rect, geometry::map_to_monitor(before, ULTRAWIDE, SIDE));
}

#[test]
fn next_monitor_scales_kept_outlines_and_restores_on_the_new_monitor() {
    let api = FakeApi::new();
    api.set_monitors(vec![ULTRAWIDE, SIDE]);
    let w = api.add(game());
    let original = api.get(w).rect;
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    let footprint = e.api().get(w).rect;
    e.run(Action::NextMonitor, Some(w));
    assert_eq!(e.api().get(w).rect, geometry::map_to_monitor(footprint, ULTRAWIDE, SIDE));
    toggle(&mut e, w, BORDERLESS);
    assert_eq!(e.api().get(w).rect, geometry::map_to_monitor(original, ULTRAWIDE, SIDE));
}

#[test]
fn next_monitor_with_one_monitor_does_nothing() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    assert_eq!(e.run(Action::NextMonitor, Some(w)), skipped(Skip::OneMonitor));
}

// ---- Profiles ----

#[test]
fn save_active_window_describes_it() {
    let api = FakeApi::new();
    let w = api.add(game());
    let outline = api.get(w).visible_outline();
    let mut e = engine(api);
    let Outcome::SaveProfile(info) = e.run(Action::SaveActiveAsProfile, Some(w)) else { panic!() };
    assert_eq!(info.exe, "game.exe");
    assert_eq!(info.class.as_deref(), Some("GameWindowClass"));
    assert_eq!(info.title.as_deref(), Some("game"));
    assert_eq!(info.preset, None);
    assert_eq!(info.rect, outline);

    toggle(&mut e, w, FULLSCREEN);
    let Outcome::SaveProfile(info) = e.run(Action::SaveActiveAsProfile, Some(w)) else { panic!() };
    assert_eq!(info.preset, Some(FULLSCREEN));
    assert_eq!(info.rect, ULTRAWIDE.bounds);
}

#[test]
fn profiles_auto_apply_after_their_delay() {
    let api = FakeApi::new();
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", FULLSCREEN, 2000));
    let mut e = engine_with(api, s);
    let w = e.api().add(game());

    e.window_shown(w, 1000);
    e.window_shown(w, 1500); // duplicate show events are ignored
    assert_eq!(e.next_wakeup(1000), Some(3000));
    e.tick(2999);
    assert!(!e.is_borderless(w), "not before the delay");
    e.tick(3000);
    assert!(e.is_borderless(w));
    assert_eq!(e.session(w).unwrap().profile, Some(ProfileId(7)));
    assert_eq!(e.api().get(w).rect, ULTRAWIDE.bounds);
    assert_eq!(e.next_wakeup(3000), Some(3100), "now watching every 100 ms");
}

#[test]
fn profiles_are_skipped_when_they_should_be() {
    let api = FakeApi::new();
    let w = api.add(game());
    let other = api.add(FakeWindow::captioned("other.exe", Rect::new(0, 0, 800, 600)));
    for tweak in [
        |p: &mut Profile| p.auto_apply = false,
        |p: &mut Profile| p.wont_stay = true,
        |p: &mut Profile| p.exe = "nope.exe".into(),
    ] {
        let mut s = Settings::default();
        let mut p = profile("game.exe", BORDERLESS, 0);
        tweak(&mut p);
        s.profiles.push(p);
        let mut e = engine_with(FakeApi::new(), s);
        let w = e.api().add(game());
        e.window_shown(w, 0);
        assert!(e.pending.is_empty());
        e.tick(0);
        assert!(!e.is_borderless(w));
    }

    // Paused, and excluded.
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", BORDERLESS, 0));
    s.profiles.push(profile("other.exe", BORDERLESS, 0));
    s.behavior.excluded_apps.push("other.exe".into());
    let mut e = engine_with(api, s);
    e.set_paused(true);
    e.window_shown(w, 0);
    e.tick(0);
    assert!(!e.is_borderless(w));
    e.api().close(w);
    e.set_paused(false);
    e.window_shown(other, 0);
    e.tick(0);
    assert!(!e.is_borderless(other));
    assert_eq!(e.next_wakeup(0), None, "nothing to do");
}

#[test]
fn pausing_drops_pending_auto_applies() {
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", BORDERLESS, 1000));
    let mut e = engine_with(FakeApi::new(), s);
    let w = e.api().add(game());
    e.window_shown(w, 0);
    e.set_paused(true);
    e.tick(5000);
    assert!(!e.is_borderless(w));
    // Resuming looks at what's open and starts the delay afresh.
    e.set_paused(false);
    assert_eq!(e.next_wakeup(6000), Some(6000));
    e.tick(6000);
    assert!(!e.is_borderless(w));
    e.tick(7000);
    assert!(e.is_borderless(w));
}

#[test]
fn removing_a_profile_cancels_its_pending_apply() {
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", BORDERLESS, 1000));
    let mut e = engine_with(FakeApi::new(), s);
    let w = e.api().add(game());
    e.window_shown(w, 0);
    let mut s = e.settings().clone();
    s.profiles.clear();
    e.set_settings(s);
    e.tick(5000);
    assert!(!e.is_borderless(w));
}

#[test]
fn scan_existing_applies_profiles_at_startup() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut hidden = game();
    hidden.visible = false;
    let h = api.add(hidden);
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", BORDERLESS, 0));
    let mut e = engine_with(api, s);
    e.scan_existing(0);
    e.tick(0);
    assert!(e.is_borderless(w));
    assert!(!e.is_borderless(h), "hidden windows are skipped");
}

#[test]
fn auto_applied_window_closing_before_due_is_harmless() {
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", BORDERLESS, 1000));
    let mut e = engine_with(FakeApi::new(), s);
    let w = e.api().add(game());
    e.window_shown(w, 0);
    e.api().close(w);
    assert!(e.tick(2000).is_empty());
}

#[test]
fn give_up_on_an_auto_applied_window_names_its_profile() {
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", BORDERLESS, 0));
    let mut e = engine_with(FakeApi::new(), s);
    let w = e.api().add(game());
    e.window_shown(w, 0);
    e.tick(0);
    e.api().with(w, |g| {
        g.fights = true;
        g.style |= style::FRAME;
    });
    let notices: Vec<_> = (1..10).flat_map(|t| e.tick(t * 100)).collect();
    assert_eq!(
        notices,
        vec![Notice::WontStayBorderless { exe: Some("game.exe".into()), profile: Some(ProfileId(7)) }]
    );
}

#[test]
fn failed_auto_apply_reports_access_denied() {
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", BORDERLESS, 0));
    let mut e = engine_with(FakeApi::new(), s);
    let mut g = game();
    g.access_denied = true;
    let w = e.api().add(g);
    e.window_shown(w, 0);
    assert_eq!(e.tick(0), vec![Notice::AccessDenied { exe: Some("game.exe".into()) }]);
}

// ---- Pause, restore all, summaries ----

#[test]
fn paused_engine_does_not_restrip() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    e.run(Action::Pause, None);
    e.api().with(w, |g| g.style |= style::FRAME);
    e.tick(100);
    assert_ne!(e.api().get(w).style & style::FRAME, 0);
}

#[test]
fn restore_all_and_summaries() {
    let api = FakeApi::new();
    let a = api.add(game());
    let mut untitled = FakeWindow::captioned("b.exe", Rect::new(0, 0, 800, 600));
    untitled.title.clear();
    let b = api.add(untitled);
    let mut e = engine(api);
    toggle(&mut e, a, BORDERLESS);
    toggle(&mut e, b, CENTERED);
    let mut sums = e.summaries();
    sums.sort_by(|x, y| x.title.cmp(&y.title));
    assert_eq!(sums.len(), 2);
    assert_eq!((sums[0].title.as_str(), sums[0].preset.as_str()), ("b.exe", "Centered 16:9"));
    assert_eq!((sums[1].title.as_str(), sums[1].preset.as_str()), ("game", "Borderless"));
    assert_eq!(e.run(Action::RestoreAll, None), Outcome::Done);
    assert_eq!(e.sessions().count(), 0);
    assert!(!e.restore(a), "already restored");
}

#[test]
fn custom_centered_fixed_size() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut s = Settings::default();
    s.presets[2].size =
        SizeMode::Centered { size: CenteredSize::Fixed { w: 1920, h: 1080 }, within_work_area: true };
    let mut e = engine_with(api, s);
    toggle(&mut e, w, CENTERED);
    assert_eq!(e.api().get(w).rect, Rect::new(1600, 156, 1920, 1080));
}

// ---- Added from mutation-testing findings ----

#[test]
fn accessors_report_real_state() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut s = Settings::default();
    s.general.notifications = false;
    let mut e = engine_with(api, s.clone());
    assert_eq!(e.settings(), &s);
    assert!(!e.is_paused());
    assert_eq!(e.sessions().count(), 0);
    toggle(&mut e, w, BORDERLESS);
    assert_eq!(e.sessions().count(), 1);
    assert_eq!(e.sessions().next().unwrap().window, w);
}

#[test]
fn turning_a_profile_off_or_flagging_it_cancels_its_pending_apply() {
    for change in [|p: &mut Profile| p.auto_apply = false, |p: &mut Profile| p.wont_stay = true] {
        let mut s = Settings::default();
        s.profiles.push(profile("game.exe", BORDERLESS, 1000));
        let mut e = engine_with(FakeApi::new(), s);
        let w = e.api().add(game());
        e.window_shown(w, 0);
        let mut s = e.settings().clone();
        change(&mut s.profiles[0]);
        e.set_settings(s);
        e.tick(5000);
        assert!(!e.is_borderless(w));
    }
    // An unrelated change keeps it.
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", BORDERLESS, 1000));
    let mut e = engine_with(FakeApi::new(), s);
    let w = e.api().add(game());
    e.window_shown(w, 0);
    let mut s = e.settings().clone();
    s.general.notifications = false;
    e.set_settings(s);
    e.tick(1000);
    assert!(e.is_borderless(w));
}

#[test]
fn unrelated_settings_changes_leave_windows_alone() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    e.run(Action::ToggleAlwaysOnTop, Some(w)); // a manual toggle the preset doesn't have
    let mut s = e.settings().clone();
    s.general.notifications = false;
    s.preset_mut(FULLSCREEN).unwrap().corners = crate::settings::Corners::Small;
    e.set_settings(s);
    assert!(e.api().get(w).topmost(), "not re-applied, so the toggle survives");
}

#[test]
fn switching_keeps_an_originally_topmost_window_on_top() {
    let api = FakeApi::new();
    let w = api.add(game());
    api.set_topmost(w, true).unwrap();
    let mut s = Settings::default();
    s.presets[1].always_on_top = true;
    let mut e = engine_with(api, s);
    toggle(&mut e, w, FULLSCREEN);
    toggle(&mut e, w, BORDERLESS);
    assert!(e.api().get(w).topmost());
    assert!(e.session(w).unwrap().topmost);
}

#[test]
fn curtain_is_recreated_only_when_its_color_changes() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut s = Settings::default();
    let mut dark = Preset::new(PresetId(4), "Dark", SizeMode::FillWorkArea);
    dark.black_out = true;
    let mut grey = dark.clone();
    grey.id = PresetId(5);
    grey.black_out_color = 0x404040;
    let mut also_dark = dark.clone();
    also_dark.id = PresetId(6);
    s.presets.extend([dark, grey, also_dark]);
    let mut e = engine_with(api, s);

    toggle(&mut e, w, PresetId(4));
    let first = e.session(w).unwrap().curtain;
    toggle(&mut e, w, PresetId(6));
    assert_eq!(e.session(w).unwrap().curtain, first, "same color: same curtain");
    toggle(&mut e, w, PresetId(5));
    assert_ne!(e.session(w).unwrap().curtain, first);
    assert_eq!(e.api().curtains().len(), 1, "the old one was destroyed");
    assert_eq!(e.api().curtains()[0].rgb, 0x404040);
}

#[test]
fn window_shown_guards() {
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", BORDERLESS, 0));
    let mut e = engine_with(FakeApi::new(), s);
    let a = e.api().add(game());
    let b = e.api().add(game());

    // Paused: nothing is scheduled.
    e.set_paused(true);
    e.window_shown(a, 0);
    assert_eq!(e.next_wakeup(0), None);
    e.set_paused(false);

    // Two different windows of the same game are both scheduled.
    e.window_shown(a, 0);
    e.window_shown(b, 0);
    e.tick(0);
    assert!(e.is_borderless(a) && e.is_borderless(b));

    // Already borderless: not scheduled again.
    e.window_shown(a, 50);
    assert_eq!(e.next_wakeup(50), Some(100), "only the watcher, on its own schedule");
}

#[test]
fn a_manual_toggle_before_the_profile_is_due_wins() {
    let mut s = Settings::default();
    s.profiles.push(profile("game.exe", FULLSCREEN, 1000));
    let mut e = engine_with(FakeApi::new(), s);
    let w = e.api().add(game());
    e.window_shown(w, 0);
    toggle(&mut e, w, BORDERLESS);
    e.tick(2000);
    assert_eq!(e.session(w).unwrap().preset.id, BORDERLESS);
    assert!(e.pending.is_empty(), "nothing left to retry");

    // Even if it was restored again before the profile was due.
    let w = e.api().add(game());
    e.window_shown(w, 3000);
    toggle(&mut e, w, BORDERLESS);
    toggle(&mut e, w, BORDERLESS);
    e.tick(5000);
    assert!(!e.is_borderless(w));
}

#[test]
fn closing_another_window_keeps_the_cursor_lock() {
    let api = FakeApi::new();
    let locked = api.add(game());
    let other = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, other, BORDERLESS);
    e.api().set_foreground(Some(locked));
    toggle(&mut e, locked, CENTERED);
    let clip = e.api().clip();
    assert!(clip.is_some());
    e.api().close(other);
    e.tick(100);
    assert_eq!(e.api().clip(), clip);
}

#[test]
fn borderless_never_touches_a_clip_it_did_not_set() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS); // no cursor lock
    let theirs = Some(Rect::new(1, 2, 3, 4)); // e.g. the game clipped its own cursor
    e.api().clip_cursor(theirs);
    e.tick(100);
    e.refresh_extras();
    assert_eq!(e.api().clip(), theirs);
}

#[test]
fn watcher_does_not_force_topmost_on_windows_that_do_not_want_it() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    e.tick(100);
    assert!(!e.api().get(w).topmost());
}

#[test]
fn restoring_a_minimized_borderless_window_brings_it_back() {
    let api = FakeApi::new();
    let w = api.add(game());
    let before = api.get(w).rect;
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    e.api().with(w, |g| g.show = ShowState::Minimized);
    toggle(&mut e, w, BORDERLESS);
    assert_eq!(e.api().get(w).show, ShowState::Normal);
    assert_eq!(e.api().get(w).rect, before);
}

#[test]
fn a_failed_move_rolls_the_styles_back() {
    let api = FakeApi::new();
    let mut g = game();
    g.fail_moves = true;
    let w = api.add(g);
    let mut e = engine(api);
    assert_eq!(
        toggle(&mut e, w, BORDERLESS),
        Outcome::Failed(Notice::AccessDenied { exe: Some("game.exe".into()) })
    );
    assert_eq!(e.api().get(w).style, NORMAL_STYLE, "frame put back");
    assert_eq!(e.api().get(w).ex_style, NORMAL_EX_STYLE);
}

#[test]
fn a_window_that_vanishes_mid_change_is_ignored() {
    let api = FakeApi::new();
    let mut g = game();
    g.vanish_on_move = true;
    let w = api.add(g);
    let mut e = engine(api);
    assert_eq!(toggle(&mut e, w, BORDERLESS), Outcome::Ignored);
    assert!(!e.is_borderless(w));
}

#[test]
fn outline_fallback_without_dwm() {
    let api = FakeApi::new();
    let mut g = game();
    g.no_dwm = true;
    let w = api.add(g.clone());
    let client = g.client();
    let mut e = engine(api);
    toggle(&mut e, w, BORDERLESS);
    // Client's sides and bottom, the window's top.
    assert_eq!(e.api().get(w).rect, Rect::new(client.x, g.rect.y, client.w, client.bottom() - g.rect.y));
}

// ---- Robust auto-apply, restore and scheduling ----

fn with_profile(p: Profile) -> Engine<FakeApi> {
    let mut s = Settings::default();
    s.profiles.push(p);
    engine_with(FakeApi::new(), s)
}

#[test]
fn a_game_shrinking_its_filled_window_restores_to_its_original_size() {
    let api = FakeApi::new();
    let w = api.add(FakeWindow::captioned("game.exe", Rect::new(200, 200, 800, 600)));
    let before = api.get(w).rect;
    let mut e = engine(api);
    toggle(&mut e, w, FULLSCREEN);
    e.api().with(w, |g| g.rect = Rect::new(0, 0, 1280, 720));
    e.tick(100);
    toggle(&mut e, w, FULLSCREEN);
    assert_eq!(e.api().get(w).rect, before);
}

#[test]
fn a_restored_window_stays_restored_when_the_game_shows_it_again() {
    let mut e = with_profile(profile("game.exe", BORDERLESS, 0));
    let w = e.api().add(game());
    let gone = e.api().add(game());
    e.window_shown(w, 0);
    e.window_shown(gone, 0);
    e.tick(0);
    e.restore(gone);
    e.api().close(gone);
    e.restore(w);
    assert_eq!(e.dismissed.len(), 1, "closed windows are forgotten");
    e.window_shown(w, 1000);
    assert!(e.pending.is_empty());
    e.tick(1000);
    assert!(!e.is_borderless(w));

    // The hotkey still works, and turning the profile off and on starts over.
    assert_eq!(toggle(&mut e, w, BORDERLESS), Outcome::Applied);
    assert!(e.dismissed.is_empty());
    e.restore(w);
    let on = e.settings().clone();
    let mut off = on.clone();
    off.profiles[0].auto_apply = false;
    e.set_settings(off);
    e.tick(2000);
    assert!(!e.is_borderless(w));
    e.set_settings(on);
    e.tick(2000);
    assert!(e.is_borderless(w));
}

#[test]
fn switching_on_a_profile_only_forgives_its_own_program() {
    let mut e = with_profile(profile("game.exe", BORDERLESS, 0));
    let w = e.api().add(game());
    toggle(&mut e, w, BORDERLESS);
    toggle(&mut e, w, BORDERLESS);
    let mut s = e.settings().clone();
    s.profiles.push(Profile { id: ProfileId(8), ..profile("other.exe", BORDERLESS, 0) });
    e.set_settings(s);
    e.tick(100);
    assert!(!e.is_borderless(w));
}

#[test]
fn a_profile_added_while_the_game_runs_applies_to_it() {
    let mut e = engine(FakeApi::new());
    let w = e.api().add(game());
    let mut s = e.settings().clone();
    s.profiles.push(profile("game.exe", BORDERLESS, 0));
    e.set_settings(s.clone());
    assert_eq!(e.next_wakeup(100), Some(100));
    e.tick(100);
    assert!(e.is_borderless(w));

    // Not while paused.
    let mut e = engine(FakeApi::new());
    e.api().add(game());
    e.set_paused(true);
    e.set_settings(s);
    assert_eq!(e.next_wakeup(100), None);
}

#[test]
fn unready_windows_are_retried_for_a_while() {
    let mut e = with_profile(profile("game.exe", BORDERLESS, 1000));
    let w = e.api().add(game());
    e.api().with(w, |g| g.style = 0x9400_0000); // no title bar yet
    e.window_shown(w, 0);
    e.tick(1000);
    assert_eq!(e.next_wakeup(1000), Some(1500));
    e.api().with(w, |g| g.style = NORMAL_STYLE);
    e.tick(1500);
    assert!(e.is_borderless(w));

    for show in [ShowState::Minimized, ShowState::Maximized] {
        let mut e = with_profile(profile("game.exe", BORDERLESS, 1000));
        let w = e.api().add(game());
        e.api().with(w, |g| g.show = show);
        e.window_shown(w, 0);
        e.tick(1000);
        e.tick(15_999);
        assert_eq!(e.next_wakeup(15_999), Some(16_499), "still trying");
        e.tick(16_499);
        assert_eq!(e.next_wakeup(16_499), None, "gave up after 15 s");

        e.window_shown(w, 20_000);
        e.tick(21_000);
        e.tick(36_000);
        assert_eq!(e.next_wakeup(36_000), None, "exactly 15 s is enough");
    }
}

#[test]
fn a_late_title_still_matches() {
    let mut p = profile("game.exe", BORDERLESS, 0);
    p.title_contains = Some("ready".into());
    let mut e = with_profile(p);
    let w = e.api().add(game());
    e.window_shown(w, 0);
    e.tick(0);
    assert!(!e.is_borderless(w));
    e.api().with(w, |g| g.title = "Ready to play".into());
    e.tick(500);
    assert!(e.is_borderless(w));

    // Removing the profile stops the retries.
    let w = e.api().add(game());
    e.window_shown(w, 1000);
    e.tick(1000);
    e.restore_all();
    e.set_settings(Settings::default());
    e.tick(1500);
    assert_eq!(e.next_wakeup(1500), None);
}

#[test]
fn other_wakeups_do_not_postpone_the_watcher() {
    let api = FakeApi::new();
    let w = api.add(game());
    let mut e = engine(api);
    e.tick(1000);
    toggle(&mut e, w, BORDERLESS);
    for t in [1010, 1050, 1099] {
        assert_eq!(e.next_wakeup(t), Some(1100));
    }
}
