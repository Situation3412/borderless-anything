//! Owns the borderless sessions and implements every action, the watcher
//! tick, give-up, profiles, extras (always on top, cursor lock, black-out)
//! and persistence. Time is passed in (milliseconds) so tests can control it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::geom::Rect;
use crate::geometry::{self, Monitor};
use crate::platform::{ApiError, ShowState, WindowApi, WindowId, style};
use crate::session::Session;
use crate::settings::{Action, Preset, PresetId, Profile, ProfileId, Settings, SizeMode};
use crate::store;
use crate::styler;

/// Something the user should hear about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// We couldn't change the window, most likely because it runs elevated.
    AccessDenied { exe: Option<String> },
    /// The game kept re-adding its title bar, so we put it back to normal.
    WontStayBorderless { exe: Option<String>, profile: Option<ProfileId> },
}

/// Why a hotkey did nothing. Shown to the user, since otherwise it looks broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// On the excluded-apps list.
    Excluded,
    /// No title bar to remove (already borderless, or exclusive fullscreen).
    NoTitleBar,
    Maximized,
    Minimized,
    /// Cursor lock only works on windows we made borderless.
    NotBorderless,
    OneMonitor,
}

/// What a window looks like, for creating an app profile from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub exe: String,
    pub class: Option<String>,
    pub title: Option<String>,
    /// The preset it currently uses, if it's borderless.
    pub preset: Option<PresetId>,
    /// Its current outline (for presets that use a saved spot).
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    /// Switched an already-borderless window to a different preset.
    Switched,
    Restored,
    /// The action ran (restore all, pause, always on top, ...).
    Done,
    /// Nothing to do: no such window or preset.
    Ignored,
    /// Deliberately left alone, for a reason worth telling the user.
    Skipped {
        exe: Option<String>,
        reason: Skip,
    },
    Failed(Notice),
    /// "Save the active window as an app profile": the caller owns the settings.
    SaveProfile(WindowInfo),
}

/// A short description of a borderless window, for the tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    pub window: WindowId,
    pub title: String,
    pub preset: String,
}

#[derive(Debug, Clone, Copy)]
struct Pending {
    window: WindowId,
    due_ms: u64,
    /// Keep retrying until then if the window isn't ready yet.
    until_ms: u64,
}

/// Games often open a bare window first and add the frame or the final title
/// later, so a profile that can't apply yet is retried for a while.
const RETRY_EVERY_MS: u64 = 500;
const RETRY_FOR_MS: u64 = 15_000;

pub struct Engine<A: WindowApi> {
    api: A,
    settings: Settings,
    sessions: BTreeMap<WindowId, Session>,
    state_path: Option<PathBuf>,
    paused: bool,
    pending: Vec<Pending>,
    /// Windows the user restored (or that fought back): profiles leave them
    /// alone until they close or the profile is switched on again.
    dismissed: BTreeSet<WindowId>,
    /// Check every open window against the profiles on the next tick.
    rescan: bool,
    /// When `tick` last ran. The watcher's schedule hangs off this, so other
    /// wake-ups (window events, a recording) can't keep pushing it back.
    last_tick_ms: u64,
    /// The window we've confined the cursor to.
    clipped: Option<WindowId>,
}

impl<A: WindowApi> Engine<A> {
    /// Create the engine and pick back up any windows still borderless from a
    /// previous run (skipping ones that closed or whose HWND now belongs to a
    /// different program).
    pub fn new(api: A, settings: Settings, state_path: Option<PathBuf>) -> Self {
        let mut sessions = BTreeMap::new();
        if let Some(path) = &state_path {
            for s in store::load(path) {
                if api.is_window(s.window) && api.process_name(s.window) == s.exe {
                    sessions.insert(s.window, s);
                }
            }
        }
        let mut engine = Self {
            api,
            settings,
            sessions,
            state_path,
            paused: false,
            pending: Vec::new(),
            dismissed: BTreeSet::new(),
            rescan: false,
            last_tick_ms: 0,
            clipped: None,
        };
        engine.persist();
        engine.refresh_extras();
        engine
    }

    pub fn api(&self) -> &A {
        &self.api
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values()
    }

    pub fn session(&self, w: WindowId) -> Option<&Session> {
        self.sessions.get(&w)
    }

    pub fn is_borderless(&self, w: WindowId) -> bool {
        self.sessions.contains_key(&w)
    }

    pub fn summaries(&self) -> Vec<SessionSummary> {
        self.sessions
            .values()
            .map(|s| SessionSummary {
                window: s.window,
                title: self
                    .api
                    .title(s.window)
                    .filter(|t| !t.is_empty())
                    .or_else(|| s.exe.clone())
                    .unwrap_or_else(|| s.window.to_string()),
                preset: s.preset.name.clone(),
            })
            .collect()
    }

    /// New settings from the UI. Borderless windows whose preset was edited
    /// pick up the change straight away.
    pub fn set_settings(&mut self, settings: Settings) {
        let old = std::mem::replace(&mut self.settings, settings);
        // Profiles just added or switched on apply to games already running,
        // even ones restored by hand earlier.
        let switched_on: Vec<String> = self
            .settings
            .profiles
            .iter()
            .filter(|p| p.is_active() && !old.profiles.iter().any(|o| o.id == p.id && o.is_active()))
            .map(|p| p.exe.clone())
            .collect();
        if !switched_on.is_empty() {
            let api = &self.api;
            self.dismissed.retain(|w| {
                let exe = api.process_name(*w).unwrap_or_default();
                !switched_on.iter().any(|x| x.eq_ignore_ascii_case(&exe))
            });
            self.rescan = !self.paused;
        }
        let edited: Vec<(WindowId, Preset)> = self
            .sessions
            .values()
            .filter_map(|s| match self.settings.preset(s.preset.id) {
                Some(p) if *p != s.preset => Some((s.window, p.clone())),
                _ => None,
            })
            .collect();
        for (w, preset) in edited {
            self.switch(w, preset);
        }
        self.refresh_extras();
    }

    /// Run a hotkey/tray action. `target` is the foreground window for actions
    /// that need one.
    pub fn run(&mut self, action: Action, target: Option<WindowId>) -> Outcome {
        match action {
            Action::RestoreAll => {
                self.restore_all();
                return Outcome::Done;
            }
            Action::Pause => {
                self.set_paused(!self.paused);
                return Outcome::Done;
            }
            _ => {}
        }
        let Some(w) = target.filter(|w| self.api.is_window(*w)) else {
            return Outcome::Ignored;
        };
        match action {
            Action::TogglePreset { preset } => self.toggle_preset(w, preset, None),
            Action::ToggleAlwaysOnTop => self.toggle_topmost(w),
            Action::NextMonitor => self.next_monitor(w),
            Action::ToggleCursorLock => self.toggle_cursor_lock(w),
            Action::SaveActiveAsProfile => self.window_info(w).map_or(Outcome::Ignored, Outcome::SaveProfile),
            Action::RestoreAll | Action::Pause => unreachable!("handled above"),
        }
    }

    /// Apply `preset`; the same preset again restores; a different preset
    /// switches. Keyed on whether *we* changed this window, so windows that
    /// were already borderless on their own are never given a frame.
    pub fn toggle_preset(&mut self, w: WindowId, preset: PresetId, profile: Option<ProfileId>) -> Outcome {
        let Some(p) = self.settings.preset(preset).cloned() else {
            return Outcome::Ignored;
        };
        match self.sessions.get(&w) {
            Some(s) if s.preset.id == preset => {
                self.restore(w);
                Outcome::Restored
            }
            Some(_) => {
                self.switch(w, p);
                Outcome::Switched
            }
            None => self.apply_new(w, p, profile),
        }
    }

    fn apply_new(&mut self, w: WindowId, preset: Preset, profile: Option<ProfileId>) -> Outcome {
        let exe = self.api.process_name(w);
        let skipped = |reason| Outcome::Skipped { exe: exe.clone(), reason };
        if self.settings.behavior.is_excluded(exe.as_deref()) {
            return skipped(Skip::Excluded);
        }
        match self.api.style(w) {
            Ok(s) if s & style::WS_CAPTION != 0 => {}
            Ok(_) => return skipped(Skip::NoTitleBar),
            Err(_) => return Outcome::Ignored,
        }
        match self.api.show_state(w) {
            ShowState::Normal => {}
            ShowState::Maximized if !self.settings.behavior.ignore_maximized => {
                self.api.restore_show_state(w);
            }
            ShowState::Maximized => return skipped(Skip::Maximized),
            ShowState::Minimized => return skipped(Skip::Minimized),
        }
        let Ok(original) = styler::snapshot(&self.api, w) else {
            return Outcome::Ignored;
        };
        let monitor = self.monitor_for(w, original.outline);
        let footprint = geometry::resolve(&preset.size, original.measured(), monitor);
        let session = Session {
            window: w,
            exe: exe.clone(),
            original,
            topmost: preset.always_on_top || original.topmost,
            lock_cursor: preset.lock_cursor,
            preset,
            profile,
            footprint,
            reapplied: Default::default(),
            curtain: None,
            curtain_shown_at: None,
        };

        if let Err(e) = styler::apply(&self.api, &session) {
            styler::rollback_styles(&self.api, &session);
            tracing::warn!(window = %w, ?exe, error = %e, "couldn't make window borderless");
            return match e {
                ApiError::Gone => Outcome::Ignored,
                _ => Outcome::Failed(Notice::AccessDenied { exe }),
            };
        }
        tracing::info!(window = %w, ?exe, preset = %session.preset.name, "made borderless");
        self.sessions.insert(w, session);
        self.dismissed.remove(&w);
        self.persist();
        self.refresh_extras();
        Outcome::Applied
    }

    /// Re-apply an already-borderless window with a different (or edited) preset.
    fn switch(&mut self, w: WindowId, preset: Preset) {
        let Some(s) = self.sessions.get(&w) else {
            return;
        };
        let monitor = self.monitor_for(w, s.footprint);
        let s = self.sessions.get_mut(&w).expect("checked above");
        s.footprint = geometry::resolve(&preset.size, s.original.measured(), monitor);
        s.topmost = preset.always_on_top || s.original.topmost;
        s.lock_cursor = preset.lock_cursor;
        if !preset.black_out || preset.black_out_color != s.preset.black_out_color {
            if let Some(c) = s.curtain.take() {
                self.api.destroy_curtain(c);
            }
            s.curtain_shown_at = None;
        }
        s.preset = preset;
        if let Err(e) = styler::apply(&self.api, s) {
            tracing::warn!(window = %w, error = %e, "couldn't switch preset");
        }
        self.persist();
        self.refresh_extras();
    }

    /// Restore one window. Returns false if we weren't tracking it.
    pub fn restore(&mut self, w: WindowId) -> bool {
        let Some(session) = self.sessions.remove(&w) else {
            return false;
        };
        // Games re-show their windows all the time (alt-tab, loading screens);
        // that mustn't undo a restore.
        let api = &self.api;
        self.dismissed.retain(|w| api.is_window(*w));
        self.dismissed.insert(w);
        if let Some(c) = session.curtain {
            self.api.destroy_curtain(c);
        }
        if let Err(e) = styler::restore(&self.api, &session) {
            tracing::warn!(window = %w, error = %e, "couldn't restore window");
        }
        self.persist();
        self.refresh_extras();
        true
    }

    pub fn restore_all(&mut self) {
        let ids: Vec<_> = self.sessions.keys().copied().collect();
        for w in ids {
            self.restore(w);
        }
    }

    /// Leave windows as they are (no restoring) but release everything we hold:
    /// cursor clip and curtains. Used when exiting without restoring.
    pub fn release_extras(&mut self) {
        for s in self.sessions.values_mut() {
            if let Some(c) = s.curtain.take() {
                self.api.destroy_curtain(c);
            }
            s.curtain_shown_at = None;
        }
        if self.clipped.take().is_some() {
            self.api.clip_cursor(None);
        }
    }

    /// Paused: no watcher, no auto-apply, cursor released, curtains hidden.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.pending.clear();
        // On resuming, pick up games that started meanwhile.
        self.rescan = !paused;
        self.refresh_extras();
    }

    fn toggle_topmost(&mut self, w: WindowId) -> Outcome {
        let on = !self.api.is_topmost(w);
        if let Some(s) = self.sessions.get_mut(&w) {
            s.topmost = on;
        }
        match self.api.set_topmost(w, on) {
            Ok(()) => {
                self.persist();
                Outcome::Done
            }
            Err(ApiError::AccessDenied) => {
                Outcome::Failed(Notice::AccessDenied { exe: self.api.process_name(w) })
            }
            Err(_) => Outcome::Ignored,
        }
    }

    fn toggle_cursor_lock(&mut self, w: WindowId) -> Outcome {
        let Some(s) = self.sessions.get_mut(&w) else {
            return Outcome::Skipped { exe: self.api.process_name(w), reason: Skip::NotBorderless };
        };
        s.lock_cursor = !s.lock_cursor;
        self.persist();
        self.refresh_extras();
        Outcome::Done
    }

    fn next_monitor(&mut self, w: WindowId) -> Outcome {
        let Some(current) = self.api.monitor_of(w) else {
            return Outcome::Ignored;
        };
        let Some(next) = geometry::next_monitor(&self.api.monitors(), current) else {
            return Outcome::Skipped { exe: self.api.process_name(w), reason: Skip::OneMonitor };
        };
        if let Some(s) = self.sessions.get_mut(&w) {
            s.footprint = match s.preset.size {
                SizeMode::KeepOutline | SizeMode::KeepGameSize | SizeMode::SavedRect { .. } => {
                    geometry::map_to_monitor(s.footprint, current, next)
                }
                mode => geometry::resolve(&mode, s.original.measured(), next),
            };
            // Keep the restore target on the same monitor as the window.
            s.original.rect = geometry::map_to_monitor(s.original.rect, current, next);
            s.original.outline = geometry::map_to_monitor(s.original.outline, current, next);
            s.original.client = geometry::map_to_monitor(s.original.client, current, next);
            s.curtain_shown_at = None;
            let r = s.footprint;
            if self.api.move_window(w, r).is_err() {
                return Outcome::Ignored;
            }
            self.persist();
            self.refresh_extras();
            return Outcome::Done;
        }
        let Ok(r) = self.api.window_rect(w) else {
            return Outcome::Ignored;
        };
        if self.api.show_state(w) != ShowState::Normal {
            return Outcome::Ignored;
        }
        match self.api.move_window(w, geometry::map_to_monitor(r, current, next)) {
            Ok(()) => Outcome::Done,
            Err(_) => Outcome::Ignored,
        }
    }

    fn window_info(&self, w: WindowId) -> Option<WindowInfo> {
        let exe = self.api.process_name(w)?;
        if self.settings.behavior.is_excluded(Some(&exe)) {
            return None;
        }
        let rect = match self.sessions.get(&w) {
            Some(s) => s.footprint,
            None => styler::visible_outline(&self.api, w).ok()?,
        };
        Some(WindowInfo {
            exe,
            class: self.api.class_name(w),
            title: self.api.title(w),
            preset: self.sessions.get(&w).map(|s| s.preset.id),
            rect,
        })
    }

    fn monitor_for(&self, w: WindowId, fallback: Rect) -> Monitor {
        self.api.monitor_of(w).unwrap_or(Monitor { bounds: fallback, work: fallback })
    }

    /// A window appeared (or the app just started and found it). If an app
    /// profile matches, schedule its preset after the profile's delay.
    pub fn window_shown(&mut self, w: WindowId, now_ms: u64) {
        if self.paused
            || self.sessions.contains_key(&w)
            || self.dismissed.contains(&w)
            || self.pending.iter().any(|p| p.window == w)
        {
            return;
        }
        let exe = self.api.process_name(w);
        if self.settings.behavior.is_excluded(exe.as_deref()) {
            return;
        }
        let profile = match self.matching_profile(w) {
            Some(p) if p.is_active() => p,
            Some(_) => return,
            // The title may not be set yet: the program alone is enough to
            // schedule a look, and the full match is checked again then.
            None => match self.settings.active_profile_for_exe(exe.as_deref()) {
                Some(p) => p,
                None => return,
            },
        };
        let due_ms = now_ms + u64::from(profile.delay_ms);
        self.pending.push(Pending { window: w, due_ms, until_ms: due_ms + RETRY_FOR_MS });
    }

    fn matching_profile(&self, w: WindowId) -> Option<&Profile> {
        let (exe, class, title) = (self.api.process_name(w), self.api.class_name(w), self.api.title(w));
        self.settings.profile_for(exe.as_deref(), class.as_deref(), title.as_deref())
    }

    /// Apply the matching profile now. False if the window isn't ready yet.
    fn auto_apply(&mut self, w: WindowId, notices: &mut Vec<Notice>) -> bool {
        // (Pausing clears pending applies.)
        if self.sessions.contains_key(&w) || self.dismissed.contains(&w) || !self.api.is_window(w) {
            return true;
        }
        let (profile, preset) = match self.matching_profile(w) {
            Some(p) if p.is_active() => (p.id, p.preset),
            Some(_) => return true,
            None => {
                // Still worth waiting for, unless its profile was removed.
                let exe = self.api.process_name(w);
                return self.settings.active_profile_for_exe(exe.as_deref()).is_none();
            }
        };
        let Some(preset) = self.settings.preset(preset).cloned() else {
            return true;
        };
        match self.apply_new(w, preset, Some(profile)) {
            Outcome::Skipped { reason: Skip::NoTitleBar | Skip::Maximized | Skip::Minimized, .. } => false,
            Outcome::Failed(n) => {
                notices.push(n);
                true
            }
            _ => true,
        }
    }

    /// Check every existing window against the profiles (at startup).
    pub fn scan_existing(&mut self, now_ms: u64) {
        for w in self.api.top_level_windows() {
            self.window_shown(w, now_ms);
        }
    }

    /// When the engine next needs `tick`, if at all.
    pub fn next_wakeup(&self, now_ms: u64) -> Option<u64> {
        if self.rescan {
            return Some(now_ms);
        }
        let watching = (!self.sessions.is_empty())
            .then(|| self.last_tick_ms + u64::from(self.settings.behavior.interval_ms));
        let pending = self.pending.iter().map(|p| p.due_ms).min();
        watching.into_iter().chain(pending).min()
    }

    /// The watcher, run every interval while any window is borderless, and
    /// whenever a pending auto-apply is due.
    pub fn tick(&mut self, now_ms: u64) -> Vec<Notice> {
        let mut notices = Vec::new();
        let mut changed = false;
        self.last_tick_ms = now_ms;
        if std::mem::take(&mut self.rescan) {
            self.scan_existing(now_ms);
        }

        // Forget windows that closed.
        let api = &self.api;
        let closed: Vec<WindowId> = self.sessions.keys().copied().filter(|w| !api.is_window(*w)).collect();
        for w in closed {
            if let Some(s) = self.sessions.remove(&w)
                && let Some(c) = s.curtain
            {
                self.api.destroy_curtain(c);
            }
            // (A cursor clip on it is released by refresh_extras below.)
            changed = true;
        }

        // Due profile auto-applies.
        let (due, later): (Vec<_>, Vec<_>) = self.pending.drain(..).partition(|p| p.due_ms <= now_ms);
        self.pending = later;
        for p in due {
            if !self.auto_apply(p.window, &mut notices) && now_ms < p.until_ms {
                self.pending.push(Pending { due_ms: now_ms + RETRY_EVERY_MS, ..p });
            }
        }

        if !self.paused {
            let behavior = &self.settings.behavior;
            let mut give_up = Vec::new();
            for (w, s) in self.sessions.iter_mut() {
                if self.api.show_state(*w) != ShowState::Normal {
                    continue;
                }
                let Ok(current) = self.api.style(*w) else {
                    continue;
                };

                if current & style::FRAME == 0 {
                    // Still borderless: remember if it was moved (FancyZones, Win+arrows).
                    if let Ok(r) = self.api.window_rect(*w)
                        && s.track_move(r)
                    {
                        s.curtain_shown_at = None;
                        changed = true;
                    }
                    if s.topmost && !self.api.is_topmost(*w) {
                        let _ = self.api.set_topmost(*w, true);
                    }
                    continue;
                }
                if !behavior.watch {
                    continue;
                }
                // The frame came back.
                let count = s.note_reapplied(now_ms, u64::from(behavior.give_up_window_ms));
                if count > behavior.give_up_count as usize {
                    give_up.push(*w);
                } else if let Err(e) = styler::apply(&self.api, s) {
                    tracing::debug!(window = %w, error = %e, "re-strip failed");
                }
            }

            for w in give_up {
                let (exe, profile) =
                    self.sessions.get(&w).map(|s| (s.exe.clone(), s.profile)).unwrap_or_default();
                tracing::info!(window = %w, ?exe, "game keeps re-adding its frame; restoring");
                self.restore(w);
                notices.push(Notice::WontStayBorderless { exe, profile });
            }
        }

        self.refresh_extras();
        if changed {
            self.persist();
        }
        notices
    }

    /// Bring the curtains and cursor clip in line with the foreground window.
    /// Call on every foreground change (and it runs on every tick).
    pub fn refresh_extras(&mut self) {
        let fg = self.api.foreground();
        let paused = self.paused;
        let mut clip_to = None;

        for (w, s) in self.sessions.iter_mut() {
            let active = !paused && fg == Some(*w);
            if active && s.lock_cursor {
                clip_to = self.api.client_rect(*w).ok();
            }
            // Black-out curtain, only while the game is in front.
            if active && s.preset.black_out {
                if s.curtain.is_none() {
                    s.curtain = self.api.create_curtain(s.preset.black_out_color);
                }
                let area = self.api.monitor_of(*w).map_or(s.footprint, |m| m.bounds);
                if let Some(c) = s.curtain
                    && s.curtain_shown_at != Some(area)
                {
                    self.api.show_curtain(c, area, *w);
                    s.curtain_shown_at = Some(area);
                }
            } else if let Some(c) = s.curtain
                && s.curtain_shown_at.take().is_some()
            {
                self.api.hide_curtain(c);
            }
        }

        match clip_to {
            Some(r) => {
                self.api.clip_cursor(Some(r));
                self.clipped = fg;
            }
            None if self.clipped.take().is_some() => self.api.clip_cursor(None),
            None => {}
        }
    }

    fn persist(&self) {
        if let Some(path) = &self.state_path
            && let Err(e) = store::save(path, self.sessions.values())
        {
            tracing::warn!(error = %e, path = %path.display(), "couldn't save state");
        }
    }
}

#[cfg(test)]
mod tests;
