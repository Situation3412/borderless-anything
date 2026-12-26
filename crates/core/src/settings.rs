//! The user's settings: presets, hotkey bindings, app profiles and behaviour.
//! Saved as JSON in %APPDATA%\Borderless\settings.json.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::geom::Rect;
use crate::platform::CornerPreference;

pub const SETTINGS_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub general: General,
    pub behavior: Behavior,
    pub presets: Vec<Preset>,
    pub bindings: Vec<Binding>,
    pub profiles: Vec<Profile>,
    /// Games made borderless by hand, to offer a profile for the regulars.
    pub usage: Vec<Usage>,
}

/// How often one program was made borderless by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub exe: String,
    /// The preset used last.
    pub preset: PresetId,
    pub count: u32,
    /// The user said no; don't offer again.
    #[serde(default)]
    pub declined: bool,
}

/// Offer a profile once a program has been made borderless this often.
pub const SUGGEST_AFTER: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub start_with_windows: bool,
    pub run_as_admin: bool,
    pub notifications: bool,
    pub restore_on_exit: bool,
    /// The first-run banner has been dismissed.
    pub welcomed: bool,
    /// Ask GitHub for a newer release at startup. Off unless the user wants it.
    pub check_updates: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            run_as_admin: false,
            notifications: true,
            restore_on_exit: true,
            welcomed: false,
            check_updates: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Behavior {
    /// Re-strip the frame if a game puts it back.
    pub watch: bool,
    pub interval_ms: u32,
    /// More than `give_up_count` returns within `give_up_window_ms` = give up.
    pub give_up_count: u32,
    pub give_up_window_ms: u32,
    pub ignore_maximized: bool,
    /// Executable names (case-insensitive) Borderless never touches.
    pub excluded_apps: Vec<String>,
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            watch: true,
            interval_ms: 100,
            give_up_count: 3,
            give_up_window_ms: 3000,
            ignore_maximized: true,
            excluded_apps: Vec::new(),
        }
    }
}

impl Behavior {
    pub fn is_excluded(&self, exe: Option<&str>) -> bool {
        exe.is_some_and(|exe| self.excluded_apps.iter().any(|x| x.eq_ignore_ascii_case(exe)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PresetId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProfileId(pub u32);

/// How big the borderless window is and where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SizeMode {
    /// Keep the window's visible outline; the game grows into the title bar's space.
    KeepOutline,
    /// Keep the game area exactly as it was (resolution unchanged).
    KeepGameSize,
    /// Cover the whole monitor (borderless fullscreen).
    FillMonitor,
    /// Cover the monitor except the taskbar.
    FillWorkArea,
    /// A fixed size or an aspect ratio, centered on the monitor.
    Centered { size: CenteredSize, within_work_area: bool },
    /// A specific spot (captured from a window), or the outline if not set yet.
    SavedRect { rect: Option<Rect> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CenteredSize {
    Fixed { w: i32, h: i32 },
    Aspect { w: i32, h: i32 },
}

impl SizeMode {
    pub fn is_fill(&self) -> bool {
        matches!(self, SizeMode::FillMonitor | SizeMode::FillWorkArea)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corners {
    Rounded,
    Small,
    Square,
}

impl Corners {
    pub fn preference(self) -> CornerPreference {
        match self {
            Corners::Rounded => CornerPreference::Round,
            Corners::Small => CornerPreference::RoundSmall,
            Corners::Square => CornerPreference::DoNotRound,
        }
    }
}

/// DWM border around the window (Windows 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Border {
    MatchWindows,
    Hidden,
    /// 0xRRGGBB
    Color {
        rgb: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub id: PresetId,
    pub name: String,
    pub size: SizeMode,
    pub corners: Corners,
    pub border: Border,
    pub strip_edges: bool,
    pub always_on_top: bool,
    pub lock_cursor: bool,
    pub black_out: bool,
    /// 0xRRGGBB
    pub black_out_color: u32,
}

impl Preset {
    pub fn new(id: PresetId, name: &str, size: SizeMode) -> Self {
        Self {
            id,
            name: name.to_owned(),
            size,
            corners: if size.is_fill() { Corners::Square } else { Corners::Rounded },
            border: Border::MatchWindows,
            strip_edges: true,
            always_on_top: false,
            lock_cursor: false,
            black_out: false,
            black_out_color: 0x000000,
        }
    }
}

/// What a hotkey does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    TogglePreset { preset: PresetId },
    RestoreAll,
    ToggleAlwaysOnTop,
    NextMonitor,
    ToggleCursorLock,
    SaveActiveAsProfile,
    Pause,
}

impl Action {
    /// Whether the action works on the foreground window.
    pub fn targets_window(&self) -> bool {
        !matches!(self, Action::RestoreAll | Action::Pause)
    }
}

/// A key combination like Ctrl+Alt+F. `key` uses the names from
/// [`KEY_NAMES`] (e.g. "F", "F5", "Enter", "Num0").
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: String,
}

/// Keys a hotkey can use.
pub const KEY_NAMES: &[&str] = &[
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
    "0",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "F13",
    "F14",
    "F15",
    "F16",
    "F17",
    "F18",
    "F19",
    "F20",
    "F21",
    "F22",
    "F23",
    "F24",
    "Num0",
    "Num1",
    "Num2",
    "Num3",
    "Num4",
    "Num5",
    "Num6",
    "Num7",
    "Num8",
    "Num9",
    "NumAdd",
    "NumSubtract",
    "NumMultiply",
    "NumDivide",
    "NumDecimal",
    "-",
    "=",
    "[",
    "]",
    "\\",
    ";",
    "'",
    "`",
    ",",
    ".",
    "/",
    "Up",
    "Down",
    "Left",
    "Right",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Insert",
    "Delete",
    "Space",
    "Enter",
    "Tab",
    "Backspace",
    "Pause",
    "ScrollLock",
];

/// Canonical spelling of a key name (case-insensitive), if it's supported.
pub fn canonical_key(name: &str) -> Option<&'static str> {
    KEY_NAMES.iter().copied().find(|k| k.eq_ignore_ascii_case(name))
}

impl Hotkey {
    pub fn new(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> Self {
        Self { ctrl, alt, shift, win, key: key.to_owned() }
    }

    /// A global hotkey needs at least one of Ctrl/Alt/Win (Shift alone would
    /// steal ordinary typing), except for F-keys, Pause and ScrollLock.
    pub fn is_valid(&self) -> bool {
        let Some(key) = canonical_key(&self.key) else {
            return false;
        };
        let standalone_ok = key.starts_with('F') && key.len() > 1 || key == "Pause" || key == "ScrollLock";
        self.ctrl || self.alt || self.win || standalone_ok
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Win")] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&self.key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseHotkeyError(pub String);

impl fmt::Display for ParseHotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid hotkey: {}", self.0)
    }
}

impl std::error::Error for ParseHotkeyError {}

impl FromStr for Hotkey {
    type Err = ParseHotkeyError;

    /// Parses "Ctrl+Alt+F", "win + shift + f5", etc.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut hk = Hotkey::new(false, false, false, false, "");
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        let (key, mods) = parts.split_last().ok_or_else(|| ParseHotkeyError(s.into()))?;
        for m in mods {
            let flag = match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => &mut hk.ctrl,
                "alt" => &mut hk.alt,
                "shift" => &mut hk.shift,
                "win" | "meta" | "super" => &mut hk.win,
                _ => return Err(ParseHotkeyError(s.into())),
            };
            *flag = true;
        }
        hk.key = canonical_key(key).ok_or_else(|| ParseHotkeyError(s.into()))?.to_owned();
        Ok(hk)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub hotkey: Hotkey,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: ProfileId,
    /// Shown in the UI; defaults to the exe name.
    pub name: String,
    /// Executable name, matched case-insensitively, e.g. "hades2.exe".
    pub exe: String,
    /// Optional extra matching (case-insensitive "contains").
    pub class_contains: Option<String>,
    pub title_contains: Option<String>,
    pub preset: PresetId,
    pub auto_apply: bool,
    pub delay_ms: u32,
    /// Set when the game kept putting its title bar back.
    pub wont_stay: bool,
}

impl Profile {
    /// Whether it applies by itself.
    pub fn is_active(&self) -> bool {
        self.auto_apply && !self.wont_stay
    }

    pub fn matches(&self, exe: Option<&str>, class: Option<&str>, title: Option<&str>) -> bool {
        fn contains(hay: Option<&str>, needle: &Option<String>) -> bool {
            match needle.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                None => true,
                Some(n) => hay.is_some_and(|h| h.to_lowercase().contains(&n.to_lowercase())),
            }
        }
        exe.is_some_and(|e| e.eq_ignore_ascii_case(&self.exe))
            && contains(class, &self.class_contains)
            && contains(title, &self.title_contains)
    }
}

impl Default for Settings {
    fn default() -> Self {
        let borderless = Preset::new(PresetId(1), "Borderless", SizeMode::KeepOutline);
        let fullscreen = Preset::new(PresetId(2), "Borderless fullscreen", SizeMode::FillMonitor);
        let centered = Preset {
            black_out: true,
            lock_cursor: true,
            ..Preset::new(
                PresetId(3),
                "Centered 16:9",
                SizeMode::Centered { size: CenteredSize::Aspect { w: 16, h: 9 }, within_work_area: false },
            )
        };
        let bind = |s: &str, action| Binding { hotkey: s.parse().expect("valid default hotkey"), action };
        Self {
            version: SETTINGS_VERSION,
            general: General::default(),
            behavior: Behavior::default(),
            bindings: vec![
                bind("Ctrl+Alt+F", Action::TogglePreset { preset: borderless.id }),
                bind("Ctrl+Alt+Shift+F", Action::TogglePreset { preset: fullscreen.id }),
                bind("Ctrl+Alt+R", Action::RestoreAll),
            ],
            presets: vec![borderless, fullscreen, centered],
            profiles: Vec::new(),
            usage: Vec::new(),
        }
    }
}

impl Settings {
    pub fn preset(&self, id: PresetId) -> Option<&Preset> {
        self.presets.iter().find(|p| p.id == id)
    }

    pub fn preset_mut(&mut self, id: PresetId) -> Option<&mut Preset> {
        self.presets.iter_mut().find(|p| p.id == id)
    }

    pub fn profile_mut(&mut self, id: ProfileId) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.id == id)
    }

    pub fn next_preset_id(&self) -> PresetId {
        PresetId(self.presets.iter().map(|p| p.id.0).max().unwrap_or(0) + 1)
    }

    pub fn next_profile_id(&self) -> ProfileId {
        ProfileId(self.profiles.iter().map(|p| p.id.0).max().unwrap_or(0) + 1)
    }

    /// The first matching profile for a window.
    pub fn profile_for(
        &self,
        exe: Option<&str>,
        class: Option<&str>,
        title: Option<&str>,
    ) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.matches(exe, class, title))
    }

    /// An active profile for this program, whatever its class and title filters say.
    pub fn active_profile_for_exe(&self, exe: Option<&str>) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.is_active() && exe.is_some_and(|e| e.eq_ignore_ascii_case(&p.exe)))
    }

    /// Count a window made borderless by hand. True when it's time to offer
    /// a profile (once; the Apps page keeps showing the offer after that).
    pub fn note_manual_use(&mut self, exe: &str, preset: PresetId) -> bool {
        if self.profiles.iter().any(|p| p.exe.eq_ignore_ascii_case(exe)) {
            return false;
        }
        let i = self.usage.iter().position(|u| u.exe.eq_ignore_ascii_case(exe)).unwrap_or_else(|| {
            self.usage.push(Usage { exe: exe.to_owned(), preset, count: 0, declined: false });
            self.usage.len() - 1
        });
        let u = &mut self.usage[i];
        u.preset = preset;
        u.count = u.count.saturating_add(1);
        !u.declined && u.count == SUGGEST_AFTER
    }

    /// The program to offer a profile for, if any.
    pub fn suggestion(&self) -> Option<&Usage> {
        self.usage.iter().filter(|u| !u.declined && u.count >= SUGGEST_AFTER).max_by_key(|u| u.count)
    }

    /// Turn a suggestion into a profile. False if it's no longer on offer.
    pub fn accept_suggestion(&mut self, exe: &str) -> bool {
        let Some(u) = self.usage.iter().find(|u| u.exe.eq_ignore_ascii_case(exe)).cloned() else {
            return false;
        };
        self.upsert_profile(&crate::engine::WindowInfo {
            exe: u.exe,
            class: None,
            title: None,
            preset: Some(u.preset),
            rect: Rect::default(),
        });
        true
    }

    pub fn decline_suggestion(&mut self, exe: &str) -> bool {
        match self.usage.iter_mut().find(|u| u.exe.eq_ignore_ascii_case(exe)) {
            Some(u) => !std::mem::replace(&mut u.declined, true),
            None => false,
        }
    }

    /// Bindings and profiles that use a preset (shown before deleting it).
    pub fn preset_usage(&self, id: PresetId) -> (Vec<&Binding>, Vec<&Profile>) {
        let bindings =
            self.bindings.iter().filter(|b| b.action == Action::TogglePreset { preset: id }).collect();
        let profiles = self.profiles.iter().filter(|p| p.preset == id).collect();
        (bindings, profiles)
    }

    /// Delete a preset, along with the bindings that used it. Profiles that
    /// used it switch to the first remaining preset. The last preset can't be
    /// deleted.
    pub fn delete_preset(&mut self, id: PresetId) -> bool {
        if self.presets.len() <= 1 || self.preset(id).is_none() {
            return false;
        }
        self.presets.retain(|p| p.id != id);
        self.bindings.retain(|b| b.action != Action::TogglePreset { preset: id });
        let fallback = self.presets[0].id;
        for p in self.profiles.iter_mut().filter(|p| p.preset == id) {
            p.preset = fallback;
        }
        true
    }

    /// Bindings whose hotkey is used more than once.
    pub fn duplicate_hotkeys(&self) -> Vec<usize> {
        (0..self.bindings.len())
            .filter(|&i| {
                self.bindings.iter().enumerate().any(|(j, b)| j != i && b.hotkey == self.bindings[i].hotkey)
            })
            .collect()
    }

    /// Create or update the profile for a window ("save the active window as
    /// an app profile"). Uses the window's current preset, else the first one.
    pub fn upsert_profile(&mut self, info: &crate::engine::WindowInfo) -> ProfileId {
        self.usage.retain(|u| !u.exe.eq_ignore_ascii_case(&info.exe));
        let preset = info.preset.filter(|id| self.preset(*id).is_some()).unwrap_or(self.presets[0].id);
        if let Some(p) = self.profiles.iter_mut().find(|p| p.exe.eq_ignore_ascii_case(&info.exe)) {
            p.preset = preset;
            p.wont_stay = false;
            return p.id;
        }
        let id = self.next_profile_id();
        let name = info
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map_or_else(|| info.exe.trim_end_matches(".exe").to_owned(), str::to_owned);
        self.profiles.push(Profile {
            id,
            name,
            exe: info.exe.clone(),
            class_contains: None,
            title_contains: None,
            preset,
            auto_apply: true,
            delay_ms: 2000,
            wont_stay: false,
        });
        id
    }

    /// Flag a profile whose game won't stay borderless (stops auto-applying).
    pub fn mark_wont_stay(&mut self, id: ProfileId) -> bool {
        match self.profile_mut(id) {
            Some(p) if !p.wont_stay => {
                p.wont_stay = true;
                true
            }
            _ => false,
        }
    }

    /// Repair anything a hand-edited or older file might get wrong.
    pub fn sanitize(&mut self) {
        self.version = SETTINGS_VERSION;
        if self.presets.is_empty() {
            self.presets = Settings::default().presets;
        }
        // Unique preset ids.
        let mut seen = std::collections::HashSet::new();
        let mut next = self.presets.iter().map(|p| p.id.0).max().unwrap_or(0);
        for p in &mut self.presets {
            if !seen.insert(p.id) {
                next += 1;
                p.id = PresetId(next);
                seen.insert(p.id);
            }
        }
        let ids: Vec<PresetId> = self.presets.iter().map(|p| p.id).collect();
        self.bindings.retain(|b| match b.action {
            Action::TogglePreset { preset } => ids.contains(&preset),
            _ => true,
        });
        self.bindings.retain(|b| b.hotkey.is_valid());
        for b in &mut self.bindings {
            if let Some(k) = canonical_key(&b.hotkey.key) {
                b.hotkey.key = k.to_owned();
            }
        }
        for p in &mut self.profiles {
            if !ids.contains(&p.preset) {
                p.preset = ids[0];
            }
            p.delay_ms = p.delay_ms.min(60_000);
        }
        let b = &mut self.behavior;
        b.interval_ms = b.interval_ms.clamp(20, 2000);
        b.give_up_count = b.give_up_count.clamp(1, 100);
        b.give_up_window_ms = b.give_up_window_ms.clamp(500, 60_000);
        for p in &mut self.presets {
            if let SizeMode::Centered {
                size: CenteredSize::Fixed { w, h } | CenteredSize::Aspect { w, h },
                ..
            } = &mut p.size
            {
                *w = (*w).max(1);
                *h = (*h).max(1);
            }
        }
    }
}

/// Load settings. Missing file = defaults. A file that can't be parsed is
/// kept as `settings.json.bad` and defaults are used, so nothing is lost silently.
pub fn load(path: &Path) -> Settings {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Settings::default(),
    };
    match serde_json::from_str::<Settings>(&text) {
        Ok(mut s) => {
            s.sanitize();
            s
        }
        Err(e) => {
            tracing::warn!(error = %e, "settings file unreadable; using defaults");
            let _ = fs::rename(path, path.with_extension("json.bad"));
            Settings::default()
        }
    }
}

/// Save settings atomically.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_plan() {
        let s = Settings::default();
        assert_eq!(s.presets.len(), 3);
        assert_eq!(s.presets[0].size, SizeMode::KeepOutline);
        assert_eq!(s.presets[0].corners, Corners::Rounded);
        assert_eq!(s.presets[1].size, SizeMode::FillMonitor);
        assert_eq!(s.presets[1].corners, Corners::Square, "fill modes default to square corners");
        assert!(s.presets[2].black_out && s.presets[2].lock_cursor);
        let toggle = &s.bindings[0];
        assert_eq!(toggle.hotkey.to_string(), "Ctrl+Alt+F");
        assert_eq!(toggle.action, Action::TogglePreset { preset: PresetId(1) });
        assert_eq!(s.bindings[1].hotkey.to_string(), "Ctrl+Alt+Shift+F");
        assert_eq!(s.bindings[2].action, Action::RestoreAll);
        assert!(s.general.restore_on_exit && s.general.notifications);
        assert!(!s.general.start_with_windows && !s.general.run_as_admin && !s.general.welcomed);
    }

    #[test]
    fn hotkeys_parse_and_format() {
        let hk: Hotkey = "win + shift + f5".parse().unwrap();
        assert_eq!(hk, Hotkey::new(false, false, true, true, "F5"));
        assert_eq!(hk.to_string(), "Shift+Win+F5");
        assert_eq!("Control+Alt+num3".parse::<Hotkey>().unwrap().to_string(), "Ctrl+Alt+Num3");
        assert_eq!("Ctrl+Alt+Shift+Win+X".parse::<Hotkey>().unwrap().to_string(), "Ctrl+Alt+Shift+Win+X");
        assert_eq!("ctrl+alt+-".parse::<Hotkey>().unwrap().to_string(), "Ctrl+Alt+-");
        assert_eq!("Ctrl+numadd".parse::<Hotkey>().unwrap().to_string(), "Ctrl+NumAdd");
        assert!("Ctrl+Hyper+F".parse::<Hotkey>().is_err());
        assert!("Ctrl+Alt+Banana".parse::<Hotkey>().is_err());
        assert!("".parse::<Hotkey>().is_err());
        assert_eq!("Ctrl+Nope".parse::<Hotkey>().unwrap_err().to_string(), "invalid hotkey: Ctrl+Nope");
    }

    #[test]
    fn hotkey_validity() {
        assert!(Hotkey::new(true, false, false, false, "F").is_valid());
        assert!(Hotkey::new(false, true, false, false, "F").is_valid());
        assert!(Hotkey::new(false, false, false, true, "F").is_valid());
        assert!(!Hotkey::new(false, false, true, false, "F").is_valid(), "Shift+F would steal typing");
        assert!(!Hotkey::new(false, false, false, false, "F").is_valid());
        assert!(Hotkey::new(false, false, false, false, "F9").is_valid());
        assert!(Hotkey::new(false, false, true, false, "F12").is_valid());
        assert!(Hotkey::new(false, false, false, false, "Pause").is_valid());
        assert!(Hotkey::new(false, false, false, false, "ScrollLock").is_valid());
        assert!(!Hotkey::new(true, true, false, false, "Nope").is_valid());
    }

    #[test]
    fn profile_matching() {
        let mut p = Profile {
            id: ProfileId(1),
            name: "Hades".into(),
            exe: "Hades2.exe".into(),
            class_contains: None,
            title_contains: Some(" ".into()),
            preset: PresetId(1),
            auto_apply: true,
            delay_ms: 2000,
            wont_stay: false,
        };
        assert!(p.matches(Some("hades2.EXE"), None, None), "blank filters match anything");
        assert!(!p.matches(Some("other.exe"), None, None));
        assert!(!p.matches(None, None, None));
        p.class_contains = Some("Unity".into());
        assert!(p.matches(Some("hades2.exe"), Some("UnityWndClass"), None));
        assert!(!p.matches(Some("hades2.exe"), Some("SDL_app"), None));
        assert!(!p.matches(Some("hades2.exe"), None, None));
        p.title_contains = Some("hades ii".into());
        assert!(p.matches(Some("hades2.exe"), Some("unitywndclass"), Some("Hades II")));
        assert!(!p.matches(Some("hades2.exe"), Some("unitywndclass"), Some("Launcher")));
    }

    #[test]
    fn exclusions_are_case_insensitive() {
        let b = Behavior { excluded_apps: vec!["OBS64.exe".into()], ..Default::default() };
        assert!(b.is_excluded(Some("obs64.exe")));
        assert!(!b.is_excluded(Some("game.exe")));
        assert!(!b.is_excluded(None));
    }

    #[test]
    fn deleting_a_preset_cleans_up_references() {
        let mut s = Settings::default();
        s.profiles.push(Profile {
            id: ProfileId(1),
            name: "x".into(),
            exe: "x.exe".into(),
            class_contains: None,
            title_contains: None,
            preset: PresetId(2),
            auto_apply: true,
            delay_ms: 0,
            wont_stay: false,
        });
        let (b, p) = s.preset_usage(PresetId(2));
        assert_eq!((b.len(), p.len()), (1, 1));
        assert!(s.delete_preset(PresetId(2)));
        assert!(s.preset(PresetId(2)).is_none());
        assert!(!s.bindings.iter().any(|b| b.action == Action::TogglePreset { preset: PresetId(2) }));
        assert_eq!(s.bindings.len(), 2);
        assert_eq!(s.profiles[0].preset, PresetId(1));
        assert!(!s.delete_preset(PresetId(99)));
        assert!(s.delete_preset(PresetId(3)));
        assert!(!s.delete_preset(PresetId(1)), "the last preset stays");
    }

    #[test]
    fn ids_and_duplicates() {
        let mut s = Settings::default();
        assert_eq!(s.next_preset_id(), PresetId(4));
        assert_eq!(s.next_profile_id(), ProfileId(1));
        assert!(s.duplicate_hotkeys().is_empty());
        let dup = s.bindings[0].clone();
        s.bindings.push(dup);
        assert_eq!(s.duplicate_hotkeys(), vec![0, 3]);
    }

    #[test]
    fn sanitize_repairs_bad_data() {
        let mut s = Settings { version: 0, ..Default::default() };
        s.presets[1].id = PresetId(1); // duplicate id
        s.bindings.push(Binding {
            hotkey: Hotkey::new(true, true, false, false, "q"),
            action: Action::TogglePreset { preset: PresetId(42) },
        });
        s.bindings
            .push(Binding { hotkey: Hotkey::new(false, false, false, false, "Q"), action: Action::Pause });
        s.bindings
            .push(Binding { hotkey: Hotkey::new(true, false, false, false, "q"), action: Action::Pause });
        s.profiles.push(Profile {
            id: ProfileId(1),
            name: "x".into(),
            exe: "x.exe".into(),
            class_contains: None,
            title_contains: None,
            preset: PresetId(42),
            auto_apply: true,
            delay_ms: 999_999,
            wont_stay: false,
        });
        s.behavior.interval_ms = 1;
        s.behavior.give_up_count = 0;
        s.behavior.give_up_window_ms = 10_000_000;
        s.presets[2].size =
            SizeMode::Centered { size: CenteredSize::Aspect { w: 0, h: -3 }, within_work_area: false };
        s.sanitize();

        assert_eq!(s.version, SETTINGS_VERSION);
        let ids: Vec<_> = s.presets.iter().map(|p| p.id.0).collect();
        assert_eq!(ids, vec![1, 4, 3], "duplicate id renumbered");
        assert!(!s.bindings.iter().any(|b| b.action == Action::TogglePreset { preset: PresetId(42) }));
        assert!(!s.bindings.iter().any(|b| !b.hotkey.is_valid()));
        assert_eq!(s.bindings.last().unwrap().hotkey.key, "Q", "key canonicalised");
        assert_eq!(s.profiles[0].preset, PresetId(1));
        assert_eq!(s.profiles[0].delay_ms, 60_000);
        assert_eq!(s.behavior.interval_ms, 20);
        assert_eq!(s.behavior.give_up_count, 1);
        assert_eq!(s.behavior.give_up_window_ms, 60_000);
        assert_eq!(
            s.presets[2].size,
            SizeMode::Centered { size: CenteredSize::Aspect { w: 1, h: 1 }, within_work_area: false }
        );

        let mut empty = Settings { presets: vec![], ..Settings::default() };
        empty.sanitize();
        assert_eq!(empty.presets.len(), 3);
    }

    #[test]
    fn save_load_round_trip_and_bad_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("settings.json");
        assert_eq!(load(&path), Settings::default(), "missing file gives defaults");

        let mut s = Settings::default();
        s.general.start_with_windows = true;
        s.presets[0].border = Border::Color { rgb: 0x112233 };
        s.presets[1].size = SizeMode::SavedRect { rect: Some(Rect::new(1, 2, 3, 4)) };
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);

        fs::write(&path, "{ not json").unwrap();
        assert_eq!(load(&path), Settings::default());
        assert!(path.with_extension("json.bad").exists(), "bad file kept for inspection");

        // Missing fields fall back to defaults.
        fs::write(&path, r#"{"general":{"notifications":false}}"#).unwrap();
        let partial = load(&path);
        assert!(!partial.general.notifications);
        assert!(partial.general.restore_on_exit);
        assert_eq!(partial.presets.len(), 3);
    }

    #[test]
    fn upserting_profiles() {
        use crate::engine::WindowInfo;
        let mut s = Settings::default();
        let info = WindowInfo {
            exe: "Hades2.exe".into(),
            class: Some("x".into()),
            title: Some("  Hades II ".into()),
            preset: None,
            rect: Rect::new(0, 0, 1, 1),
        };
        let id = s.upsert_profile(&info);
        assert_eq!(id, ProfileId(1));
        let p = &s.profiles[0];
        assert_eq!((p.name.as_str(), p.exe.as_str(), p.preset), ("Hades II", "Hades2.exe", PresetId(1)));
        assert!(p.auto_apply && !p.wont_stay);
        assert_eq!(p.delay_ms, 2000);

        s.profiles[0].wont_stay = true;
        let again = WindowInfo { exe: "hades2.EXE".into(), preset: Some(PresetId(3)), ..info.clone() };
        assert_eq!(s.upsert_profile(&again), id, "same exe updates the existing profile");
        assert_eq!(s.profiles.len(), 1);
        assert_eq!(s.profiles[0].preset, PresetId(3));
        assert!(!s.profiles[0].wont_stay);

        let untitled = WindowInfo { exe: "x.exe".into(), title: None, preset: Some(PresetId(99)), ..info };
        let id2 = s.upsert_profile(&untitled);
        assert_eq!(id2, ProfileId(2));
        assert_eq!(s.profiles[1].name, "x");
        assert_eq!(s.profiles[1].preset, PresetId(1), "unknown preset falls back");

        assert!(s.mark_wont_stay(id2));
        assert!(!s.mark_wont_stay(id2), "already marked");
        assert!(!s.mark_wont_stay(ProfileId(50)));
        assert!(s.profiles[1].wont_stay);
    }

    #[test]
    fn action_targets() {
        assert!(Action::TogglePreset { preset: PresetId(1) }.targets_window());
        assert!(Action::NextMonitor.targets_window());
        assert!(Action::SaveActiveAsProfile.targets_window());
        assert!(!Action::RestoreAll.targets_window());
        assert!(!Action::Pause.targets_window());
    }

    #[test]
    fn corner_mapping() {
        assert_eq!(Corners::Rounded.preference(), CornerPreference::Round);
        assert_eq!(Corners::Small.preference(), CornerPreference::RoundSmall);
        assert_eq!(Corners::Square.preference(), CornerPreference::DoNotRound);
    }

    #[test]
    fn regulars_get_a_profile_suggestion_once() {
        let mut s = Settings::default();
        assert!(!s.note_manual_use("Wow.exe", PresetId(1)));
        assert!(!s.note_manual_use("wow.EXE", PresetId(1)));
        assert_eq!(s.suggestion(), None);
        assert!(s.note_manual_use("Wow.exe", PresetId(2)), "third time");
        assert!(!s.note_manual_use("Wow.exe", PresetId(2)), "only offered once");
        for _ in 0..3 {
            s.note_manual_use("poe.exe", PresetId(1));
        }
        let u = s.suggestion().unwrap();
        assert_eq!((u.exe.as_str(), u.count, u.preset), ("Wow.exe", 4, PresetId(2)), "the most used");

        assert!(s.accept_suggestion("WOW.exe"));
        assert_eq!((s.profiles[0].exe.as_str(), s.profiles[0].preset), ("Wow.exe", PresetId(2)));
        assert_eq!(s.profiles[0].name, "Wow");
        assert!(s.profiles[0].is_active());
        assert!(!s.accept_suggestion("Wow.exe"), "used up");
        assert!(!s.note_manual_use("wow.exe", PresetId(1)), "it has a profile now");
        assert_eq!(s.suggestion().unwrap().exe, "poe.exe");

        assert!(s.decline_suggestion("POE.exe"));
        assert!(!s.decline_suggestion("poe.exe"), "already declined");
        assert!(!s.decline_suggestion("nope.exe"));
        assert_eq!(s.suggestion(), None);

        s.usage.clear();
        s.note_manual_use("x.exe", PresetId(1));
        assert!(s.decline_suggestion("x.exe"));
        assert!(!s.note_manual_use("x.exe", PresetId(1)));
        assert!(!s.note_manual_use("x.exe", PresetId(1)), "declined early: never offered");
    }

    #[test]
    fn active_profiles_by_program() {
        let mut s = Settings::default();
        s.note_manual_use("a.exe", PresetId(1));
        assert!(s.accept_suggestion("a.exe"));
        assert!(s.active_profile_for_exe(Some("A.EXE")).is_some());
        assert!(s.active_profile_for_exe(Some("b.exe")).is_none());
        assert!(s.active_profile_for_exe(None).is_none());
        s.profiles[0].wont_stay = true;
        assert!(s.active_profile_for_exe(Some("a.exe")).is_none());
        s.profiles[0].wont_stay = false;
        s.profiles[0].auto_apply = false;
        assert!(s.active_profile_for_exe(Some("a.exe")).is_none());
    }
}
