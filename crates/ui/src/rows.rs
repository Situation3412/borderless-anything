//! Pure conversions between settings and what the UI shows (rows, names,
//! indices, colors). Kept free of UI state so they're easy to test.

use borderless_core::geom::Rect;
use borderless_core::geometry::{self, Measured, Monitor};
use borderless_core::settings::{
    Action, Border, CenteredSize, Corners, Preset, PresetId, Profile, Settings, SizeMode,
};

/// The non-preset actions, in the order the UI lists them after the presets.
pub const OTHER_ACTIONS: &[(Action, &str)] = &[
    (Action::RestoreAll, "Restore all borderless windows"),
    (Action::ToggleAlwaysOnTop, "Toggle always on top"),
    (Action::NextMonitor, "Move to the next monitor"),
    (Action::ToggleCursorLock, "Toggle cursor lock"),
    (Action::SaveActiveAsProfile, "Save the active window as an app profile"),
    (Action::Pause, "Pause or resume Borderless"),
];

pub fn action_names(s: &Settings) -> Vec<String> {
    s.presets
        .iter()
        .map(|p| format!("Preset: {}", p.name))
        .chain(OTHER_ACTIONS.iter().map(|(_, n)| (*n).to_owned()))
        .collect()
}

pub fn action_index(s: &Settings, a: Action) -> i32 {
    let i = match a {
        Action::TogglePreset { preset } => s.presets.iter().position(|p| p.id == preset),
        other => OTHER_ACTIONS.iter().position(|(x, _)| *x == other).map(|i| i + s.presets.len()),
    };
    i.map_or(-1, |i| i as i32)
}

pub fn action_from_index(s: &Settings, i: i32) -> Option<Action> {
    let i = usize::try_from(i).ok()?;
    match s.presets.get(i) {
        Some(p) => Some(Action::TogglePreset { preset: p.id }),
        None => OTHER_ACTIONS.get(i - s.presets.len()).map(|(a, _)| *a),
    }
}

pub fn size_index(m: &SizeMode) -> i32 {
    match m {
        SizeMode::KeepOutline => 0,
        SizeMode::KeepGameSize => 1,
        SizeMode::FillMonitor => 2,
        SizeMode::FillWorkArea => 3,
        SizeMode::Centered { .. } => 4,
        SizeMode::SavedRect { .. } => 5,
    }
}

/// The size mode for a combo-box index, keeping the current mode's details
/// when it's re-selected.
pub fn size_from_index(i: i32, current: &SizeMode) -> Option<SizeMode> {
    if size_index(current) == i {
        return Some(*current);
    }
    Some(match i {
        0 => SizeMode::KeepOutline,
        1 => SizeMode::KeepGameSize,
        2 => SizeMode::FillMonitor,
        3 => SizeMode::FillWorkArea,
        4 => SizeMode::Centered { size: CenteredSize::Aspect { w: 16, h: 9 }, within_work_area: false },
        5 => SizeMode::SavedRect { rect: None },
        _ => return None,
    })
}

pub fn corners_index(c: Corners) -> i32 {
    match c {
        Corners::Rounded => 0,
        Corners::Small => 1,
        Corners::Square => 2,
    }
}

pub fn corners_from_index(i: i32) -> Option<Corners> {
    [Corners::Rounded, Corners::Small, Corners::Square].get(usize::try_from(i).ok()?).copied()
}

pub fn border_index(b: Border) -> i32 {
    match b {
        Border::MatchWindows => 0,
        Border::Hidden => 1,
        Border::Color { .. } => 2,
    }
}

/// Windows' accent blue, the default custom border color.
pub const DEFAULT_BORDER_RGB: u32 = 0x0078D4;

pub fn border_from_index(i: i32, current: Border) -> Option<Border> {
    Some(match i {
        0 => Border::MatchWindows,
        1 => Border::Hidden,
        2 => match current {
            Border::Color { .. } => current,
            _ => Border::Color { rgb: DEFAULT_BORDER_RGB },
        },
        _ => return None,
    })
}

pub fn hex(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFF_FFFF)
}

/// Parse "#RRGGBB", "RRGGBB" or "#RGB".
pub fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim().trim_start_matches('#');
    match s.len() {
        6 => u32::from_str_radix(s, 16).ok(),
        // "#RGB" means "#RRGGBB".
        3 => u32::from_str_radix(&s.chars().flat_map(|c| [c, c]).collect::<String>(), 16).ok(),
        _ => None,
    }
}

pub fn spot_text(r: Rect) -> String {
    format!("{}, {} — {} × {}", r.x, r.y, r.w, r.h)
}

/// Hotkeys bound to a preset, e.g. "Ctrl+Alt+F, Ctrl+Alt+B".
pub fn preset_hotkeys(s: &Settings, id: PresetId) -> String {
    s.bindings
        .iter()
        .filter(|b| b.action == Action::TogglePreset { preset: id })
        .map(|b| b.hotkey.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Where the preset puts a window on `monitor`, as fractions of the
/// monitor's bounds, or None when it depends on the window itself.
pub fn preview(p: &Preset, monitor: Monitor) -> Option<(f32, f32, f32, f32)> {
    let r = match p.size {
        SizeMode::KeepOutline | SizeMode::KeepGameSize | SizeMode::SavedRect { rect: None } => return None,
        SizeMode::SavedRect { rect: Some(r) } => r,
        mode => {
            let dummy = Measured { outline: monitor.bounds, client: monitor.bounds };
            geometry::resolve(&mode, dummy, monitor)
        }
    };
    let b = monitor.bounds;
    let fx = |v: i32, o: i32, len: i32| ((v - o) as f32 / len.max(1) as f32).clamp(0.0, 1.0);
    Some((fx(r.x, b.x, b.w), fx(r.y, b.y, b.h), fx(r.w, 0, b.w), fx(r.h, 0, b.h)))
}

/// What the user reads when deleting a preset that's in use.
pub fn delete_warning(s: &Settings, id: PresetId) -> Option<String> {
    if s.presets.len() <= 1 {
        return Some("You need at least one preset.".into());
    }
    let (bindings, profiles) = s.preset_usage(id);
    if bindings.is_empty() && profiles.is_empty() {
        return None;
    }
    let mut used: Vec<String> = bindings.iter().map(|b| b.hotkey.to_string()).collect();
    used.extend(profiles.iter().map(|p| p.name.clone()));
    let fallback = s.presets.iter().find(|p| p.id != id).map_or("", |p| p.name.as_str());
    Some(format!(
        "Used by {}. Deleting it removes its hotkeys, and those apps switch to “{fallback}”.",
        join_and(&used)
    ))
}

fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// A name that isn't taken yet: "New preset", "New preset 2", ...
pub fn unique_name(s: &Settings, base: &str) -> String {
    let taken = |n: &str| s.presets.iter().any(|p| p.name.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_owned();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).expect("infinite")
}

/// The first Ctrl+Alt+<digit> (then Ctrl+Alt+Shift+<digit>) not bound yet.
pub fn free_hotkey(s: &Settings) -> borderless_core::settings::Hotkey {
    use borderless_core::settings::Hotkey;
    let candidates = (1..=9)
        .map(|d| Hotkey::new(true, true, false, false, &d.to_string()))
        .chain((1..=9).map(|d| Hotkey::new(true, true, true, false, &d.to_string())));
    candidates
        .clone()
        .find(|h| !s.bindings.iter().any(|b| b.hotkey == *h))
        .unwrap_or_else(|| candidates.last().expect("non-empty"))
}

pub fn profile_preset_index(s: &Settings, p: &Profile) -> i32 {
    s.presets.iter().position(|x| x.id == p.preset).map_or(0, |i| i as i32)
}

/// Turn a typed program name into "name.exe".
pub fn normalize_exe(s: &str) -> Option<String> {
    let s = s.trim().trim_matches('"');
    let name = s.rsplit(['\\', '/']).next()?.trim();
    if name.is_empty() {
        return None;
    }
    Some(if name.to_ascii_lowercase().ends_with(".exe") { name.to_owned() } else { format!("{name}.exe") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use borderless_core::settings::{Binding, Hotkey, ProfileId};

    const ULTRA: Monitor = Monitor { bounds: Rect::new(0, 0, 5120, 1440), work: Rect::new(0, 0, 5120, 1392) };

    #[test]
    fn action_list_round_trips() {
        let s = Settings::default();
        let names = action_names(&s);
        assert_eq!(names.len(), 3 + OTHER_ACTIONS.len());
        assert_eq!(names[0], "Preset: Borderless");
        assert_eq!(names[3], "Restore all borderless windows");
        for i in 0..names.len() as i32 {
            let a = action_from_index(&s, i).unwrap();
            assert_eq!(action_index(&s, a), i);
        }
        assert_eq!(action_from_index(&s, -1), None);
        assert_eq!(action_from_index(&s, names.len() as i32), None);
        assert_eq!(action_index(&s, Action::TogglePreset { preset: PresetId(99) }), -1);
        assert_eq!(action_index(&s, Action::Pause), 8);
    }

    #[test]
    fn size_indices() {
        let centered =
            SizeMode::Centered { size: CenteredSize::Fixed { w: 1, h: 2 }, within_work_area: true };
        let modes = [
            SizeMode::KeepOutline,
            SizeMode::KeepGameSize,
            SizeMode::FillMonitor,
            SizeMode::FillWorkArea,
            centered,
            SizeMode::SavedRect { rect: Some(Rect::new(1, 2, 3, 4)) },
        ];
        for (i, m) in modes.iter().enumerate() {
            assert_eq!(size_index(m), i as i32);
            assert_eq!(size_from_index(i as i32, m), Some(*m), "re-selecting keeps details");
        }
        assert_eq!(
            size_from_index(4, &SizeMode::KeepOutline),
            Some(SizeMode::Centered { size: CenteredSize::Aspect { w: 16, h: 9 }, within_work_area: false })
        );
        assert_eq!(size_from_index(5, &SizeMode::KeepOutline), Some(SizeMode::SavedRect { rect: None }));
        assert_eq!(size_from_index(0, &centered), Some(SizeMode::KeepOutline));
        assert_eq!(size_from_index(1, &centered), Some(SizeMode::KeepGameSize));
        assert_eq!(size_from_index(2, &centered), Some(SizeMode::FillMonitor));
        assert_eq!(size_from_index(3, &centered), Some(SizeMode::FillWorkArea));
        assert_eq!(size_from_index(6, &centered), None);
    }

    #[test]
    fn corners_and_borders() {
        for c in [Corners::Rounded, Corners::Small, Corners::Square] {
            assert_eq!(corners_from_index(corners_index(c)), Some(c));
        }
        assert_eq!(corners_from_index(3), None);
        assert_eq!(corners_from_index(-1), None);
        assert_eq!(border_index(Border::MatchWindows), 0);
        assert_eq!(border_index(Border::Hidden), 1);
        assert_eq!(border_index(Border::Color { rgb: 5 }), 2);
        assert_eq!(border_from_index(0, Border::Hidden), Some(Border::MatchWindows));
        assert_eq!(border_from_index(1, Border::MatchWindows), Some(Border::Hidden));
        assert_eq!(border_from_index(2, Border::Hidden), Some(Border::Color { rgb: DEFAULT_BORDER_RGB }));
        assert_eq!(border_from_index(2, Border::Color { rgb: 7 }), Some(Border::Color { rgb: 7 }));
        assert_eq!(border_from_index(3, Border::Hidden), None);
    }

    #[test]
    fn hex_colors() {
        assert_eq!(hex(0x0078D4), "#0078D4");
        assert_eq!(hex(0xFF_123456), "#123456");
        assert_eq!(parse_hex("#0078d4"), Some(0x0078D4));
        assert_eq!(parse_hex(" 0078D4 "), Some(0x0078D4));
        assert_eq!(parse_hex("#fa0"), Some(0xFFAA00));
        assert_eq!(parse_hex("#123"), Some(0x112233));
        assert_eq!(parse_hex("#12"), None);
        assert_eq!(parse_hex("#GGGGGG"), None);
        assert_eq!(parse_hex("#XYZ"), None);
        assert_eq!(parse_hex(""), None);
    }

    #[test]
    fn previews() {
        let s = Settings::default();
        assert_eq!(preview(&s.presets[0], ULTRA), None, "keep outline depends on the window");
        assert_eq!(preview(&s.presets[1], ULTRA), Some((0.0, 0.0, 1.0, 1.0)));
        assert_eq!(preview(&s.presets[2], ULTRA), Some((0.25, 0.0, 0.5, 1.0)));
        let mut saved = s.presets[0].clone();
        saved.size = SizeMode::SavedRect { rect: None };
        assert_eq!(preview(&saved, ULTRA), None);
        saved.size = SizeMode::SavedRect { rect: Some(Rect::new(2560, 720, 1280, 360)) };
        assert_eq!(preview(&saved, ULTRA), Some((0.5, 0.5, 0.25, 0.25)));
        saved.size = SizeMode::SavedRect { rect: Some(Rect::new(-500, -10, 99999, 10)) };
        let (x, y, w, _) = preview(&saved, ULTRA).unwrap();
        assert_eq!((x, y, w), (0.0, 0.0, 1.0), "clamped into the monitor");
        saved.size = SizeMode::KeepGameSize;
        assert_eq!(preview(&saved, ULTRA), None);
        saved.size = SizeMode::FillWorkArea;
        let (_, _, _, h) = preview(&saved, ULTRA).unwrap();
        assert!((h - 1392.0 / 1440.0).abs() < 1e-6);
    }

    #[test]
    fn previews_on_a_monitor_away_from_the_origin() {
        let side =
            Monitor { bounds: Rect::new(5120, 100, 1920, 1080), work: Rect::new(5120, 100, 1920, 1040) };
        let s = Settings::default();
        assert_eq!(preview(&s.presets[1], side), Some((0.0, 0.0, 1.0, 1.0)));
        let mut saved = s.presets[0].clone();
        saved.size = SizeMode::SavedRect { rect: Some(Rect::new(5120 + 960, 100 + 540, 480, 270)) };
        assert_eq!(preview(&saved, side), Some((0.5, 0.5, 0.25, 0.25)));
    }

    #[test]
    fn delete_warnings() {
        let mut s = Settings::default();
        assert_eq!(delete_warning(&s, PresetId(3)), None, "unused");
        assert_eq!(
            delete_warning(&s, PresetId(2)).unwrap(),
            "Used by Ctrl+Alt+Shift+F. Deleting it removes its hotkeys, and those apps switch to “Borderless”."
        );
        s.bindings.push(Binding {
            hotkey: "Ctrl+Alt+B".parse().unwrap(),
            action: Action::TogglePreset { preset: PresetId(1) },
        });
        s.profiles.push(Profile {
            id: ProfileId(1),
            name: "Hades II".into(),
            exe: "hades2.exe".into(),
            class_contains: None,
            title_contains: None,
            preset: PresetId(1),
            auto_apply: true,
            delay_ms: 0,
            wont_stay: false,
        });
        assert_eq!(
            delete_warning(&s, PresetId(1)).unwrap(),
            "Used by Ctrl+Alt+F, Ctrl+Alt+B and Hades II. Deleting it removes its hotkeys, and those apps switch to “Borderless fullscreen”."
        );
        s.presets.truncate(1);
        assert_eq!(delete_warning(&s, PresetId(1)).unwrap(), "You need at least one preset.");
        assert_eq!(join_and(&[]), "");
    }

    #[test]
    fn names_and_hotkeys() {
        let mut s = Settings::default();
        assert_eq!(unique_name(&s, "New preset"), "New preset");
        assert_eq!(unique_name(&s, "borderless"), "borderless 2");
        s.presets[1].name = "Borderless 2".into();
        assert_eq!(unique_name(&s, "Borderless"), "Borderless 3");
        assert_eq!(preset_hotkeys(&s, PresetId(1)), "Ctrl+Alt+F");
        assert_eq!(preset_hotkeys(&s, PresetId(3)), "");

        assert_eq!(free_hotkey(&s).to_string(), "Ctrl+Alt+1");
        s.bindings.push(Binding { hotkey: "Ctrl+Alt+1".parse().unwrap(), action: Action::Pause });
        assert_eq!(free_hotkey(&s).to_string(), "Ctrl+Alt+2");
        for d in 2..=9 {
            s.bindings
                .push(Binding { hotkey: format!("Ctrl+Alt+{d}").parse().unwrap(), action: Action::Pause });
        }
        assert_eq!(free_hotkey(&s).to_string(), "Ctrl+Alt+Shift+1");
        for d in 1..=9 {
            s.bindings.push(Binding {
                hotkey: Hotkey::new(true, true, true, false, &d.to_string()),
                action: Action::Pause,
            });
        }
        assert_eq!(free_hotkey(&s).to_string(), "Ctrl+Alt+Shift+9", "all taken: last candidate");
    }

    #[test]
    fn misc() {
        assert_eq!(spot_text(Rect::new(1288, 16, 2544, 1360)), "1288, 16 — 2544 × 1360");
        let mut s = Settings::default();
        let mut p = Profile {
            id: ProfileId(1),
            name: "x".into(),
            exe: "x.exe".into(),
            class_contains: None,
            title_contains: None,
            preset: PresetId(3),
            auto_apply: true,
            delay_ms: 0,
            wont_stay: false,
        };
        assert_eq!(profile_preset_index(&s, &p), 2);
        p.preset = PresetId(42);
        assert_eq!(profile_preset_index(&s, &p), 0);
        s.presets.clear();
        assert_eq!(profile_preset_index(&s, &p), 0);

        assert_eq!(normalize_exe("Hades2"), Some("Hades2.exe".into()));
        assert_eq!(normalize_exe(" game.EXE "), Some("game.EXE".into()));
        assert_eq!(normalize_exe(r#""C:\Games\Hades II\Hades2.exe""#), Some("Hades2.exe".into()));
        assert_eq!(normalize_exe("/opt/x/thing"), Some("thing.exe".into()));
        assert_eq!(normalize_exe("   "), None);
        assert_eq!(normalize_exe(r"C:\Games\"), None);
    }
}
