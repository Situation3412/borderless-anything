//! Owns the borderless sessions and implements the toggle, the watcher tick,
//! give-up and persistence. Time is passed in (milliseconds) so tests can
//! control it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::platform::{ApiError, ShowState, WindowApi, WindowId, style};
use crate::session::Session;
use crate::store;
use crate::styler::{self, StyleOptions};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineConfig {
    pub style: StyleOptions,
    /// Re-strip the frame if a game puts it back.
    pub watch: bool,
    /// More than this many returns within `give_up_window_ms` means the game
    /// is fighting back: restore it instead.
    pub give_up_count: usize,
    pub give_up_window_ms: u64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            style: StyleOptions::default(),
            watch: true,
            give_up_count: 3,
            give_up_window_ms: 3000,
        }
    }
}

/// Something the user should hear about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// We couldn't change the window, most likely because it runs elevated.
    AccessDenied { exe: Option<String> },
    /// The game kept re-adding its title bar, so we put it back to normal.
    WontStayBorderless { exe: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToggleOutcome {
    MadeBorderless,
    Restored,
    /// Nothing to do: already borderless on its own, minimized/maximized, or gone.
    Ignored,
    Failed(Notice),
}

pub struct Engine<A: WindowApi> {
    api: A,
    config: EngineConfig,
    sessions: BTreeMap<WindowId, Session>,
    state_path: Option<PathBuf>,
}

impl<A: WindowApi> Engine<A> {
    /// Create the engine and pick back up any windows still borderless from a
    /// previous run (skipping ones that closed or whose HWND now belongs to a
    /// different program).
    pub fn new(api: A, config: EngineConfig, state_path: Option<PathBuf>) -> Self {
        let mut sessions = BTreeMap::new();
        if let Some(path) = &state_path {
            for s in store::load(path) {
                if api.is_window(s.window) && api.process_name(s.window) == s.exe {
                    sessions.insert(s.window, s);
                }
            }
        }
        let engine = Self {
            api,
            config,
            sessions,
            state_path,
        };
        engine.persist();
        engine
    }

    pub fn api(&self) -> &A {
        &self.api
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: EngineConfig) {
        self.config = config;
    }

    pub fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values()
    }

    pub fn is_borderless(&self, w: WindowId) -> bool {
        self.sessions.contains_key(&w)
    }

    /// The hotkey action. Keyed on whether *we* changed this window, not on its
    /// current style, so windows that were already borderless are never given
    /// a frame.
    pub fn toggle(&mut self, w: WindowId) -> ToggleOutcome {
        if self.sessions.contains_key(&w) {
            return if self.restore(w) {
                ToggleOutcome::Restored
            } else {
                ToggleOutcome::Ignored
            };
        }
        match self.api.style(w) {
            Ok(s) if s & style::WS_CAPTION != 0 => self.make_borderless(w),
            _ => ToggleOutcome::Ignored,
        }
    }

    fn make_borderless(&mut self, w: WindowId) -> ToggleOutcome {
        if self.api.show_state(w) != ShowState::Normal {
            return ToggleOutcome::Ignored;
        }
        let exe = self.api.process_name(w);
        let (original, footprint) = match styler::snapshot(&self.api, w)
            .and_then(|o| Ok((o, styler::keep_outline_footprint(&self.api, w)?)))
        {
            Ok(v) => v,
            Err(_) => return ToggleOutcome::Ignored,
        };
        let session = Session {
            window: w,
            exe: exe.clone(),
            original,
            footprint,
            reapplied: Default::default(),
        };

        if let Err(e) = styler::apply(&self.api, &session, self.config.style) {
            styler::rollback_styles(&self.api, &session);
            tracing::warn!(window = %w, ?exe, error = %e, "couldn't make window borderless");
            return match e {
                ApiError::Gone => ToggleOutcome::Ignored,
                _ => ToggleOutcome::Failed(Notice::AccessDenied { exe }),
            };
        }
        tracing::info!(window = %w, ?exe, "made borderless");
        self.sessions.insert(w, session);
        self.persist();
        ToggleOutcome::MadeBorderless
    }

    /// Restore one window. Returns false if we weren't tracking it.
    pub fn restore(&mut self, w: WindowId) -> bool {
        let Some(session) = self.sessions.remove(&w) else {
            return false;
        };
        if let Err(e) = styler::restore(&self.api, &session) {
            tracing::warn!(window = %w, error = %e, "couldn't restore window");
        }
        self.persist();
        true
    }

    pub fn restore_all(&mut self) {
        let ids: Vec<_> = self.sessions.keys().copied().collect();
        for w in ids {
            self.restore(w);
        }
    }

    /// The watcher, run every interval while any window is borderless.
    pub fn tick(&mut self, now_ms: u64) -> Vec<Notice> {
        let mut changed = false;

        // Forget windows that closed.
        let before = self.sessions.len();
        let api = &self.api;
        self.sessions.retain(|w, _| api.is_window(*w));
        changed |= self.sessions.len() != before;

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
                if let Ok(r) = self.api.window_rect(*w) {
                    changed |= s.track_move(r);
                }
                continue;
            }
            if !self.config.watch {
                continue;
            }
            // The frame came back.
            if s.note_reapplied(now_ms, self.config.give_up_window_ms) > self.config.give_up_count {
                give_up.push(*w);
            } else if let Err(e) = styler::apply(&self.api, s, self.config.style) {
                tracing::debug!(window = %w, error = %e, "re-strip failed");
            }
        }

        let mut notices = Vec::new();
        for w in give_up {
            let exe = self.sessions.get(&w).and_then(|s| s.exe.clone());
            tracing::info!(window = %w, ?exe, "game keeps re-adding its frame; restoring");
            self.restore(w);
            notices.push(Notice::WontStayBorderless { exe });
        }

        if changed {
            self.persist();
        }
        notices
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
mod tests {
    use super::*;
    use crate::geom::Rect;
    use crate::platform::CornerPreference;
    use crate::platform::fake::{FakeApi, FakeWindow, NORMAL_EX_STYLE, NORMAL_STYLE};

    // Client 2542x1328 at (1289,47), as in the Guild Wars 2 logs.
    fn game() -> FakeWindow {
        FakeWindow::captioned("game.exe", Rect::new(1289, 47, 2542, 1328))
    }

    fn engine(api: FakeApi) -> Engine<FakeApi> {
        Engine::new(api, EngineConfig::default(), None)
    }

    #[test]
    fn borderless_keeps_visible_outline() {
        let api = FakeApi::new();
        let w = api.add(game());
        let visible_before = api.get(w).visible();
        let mut e = engine(api);

        assert_eq!(e.toggle(w), ToggleOutcome::MadeBorderless);
        let after = e.api().get(w);
        assert_eq!(after.style & style::FRAME, 0);
        assert_eq!(after.ex_style & style::WS_EX_EDGES, 0);
        assert_eq!(
            after.rect, visible_before,
            "window should fill its old visible outline"
        );
        assert_eq!(
            after.client(),
            visible_before,
            "game area grows into the title bar's space"
        );
        assert_eq!(after.corner, CornerPreference::Round);
    }

    #[test]
    fn second_toggle_restores_exactly() {
        let api = FakeApi::new();
        let w = api.add(game());
        let before = api.get(w);
        let mut e = engine(api);

        e.toggle(w);
        assert_eq!(e.toggle(w), ToggleOutcome::Restored);
        let after = e.api().get(w);
        assert_eq!(
            (after.style, after.ex_style, after.rect),
            (before.style, before.ex_style, before.rect)
        );
        assert_eq!(after.corner, CornerPreference::Default);
        assert!(!e.is_borderless(w));
    }

    #[test]
    fn already_borderless_windows_are_left_alone() {
        let api = FakeApi::new();
        let mut popup = game();
        popup.style = 0x9400_0000; // WS_POPUP | WS_VISIBLE
        let w = api.add(popup.clone());
        let mut e = engine(api);

        assert_eq!(e.toggle(w), ToggleOutcome::Ignored);
        assert_eq!(e.api().get(w).style, popup.style, "must never gain a frame");
    }

    #[test]
    fn maximized_windows_are_ignored() {
        let api = FakeApi::new();
        let mut g = game();
        g.show = ShowState::Maximized;
        let w = api.add(g);
        let mut e = engine(api);
        assert_eq!(e.toggle(w), ToggleOutcome::Ignored);
    }

    #[test]
    fn access_denied_rolls_back_and_reports() {
        let api = FakeApi::new();
        let mut g = game();
        g.access_denied = true;
        let w = api.add(g);
        let mut e = engine(api);

        assert_eq!(
            e.toggle(w),
            ToggleOutcome::Failed(Notice::AccessDenied {
                exe: Some("game.exe".into())
            })
        );
        assert!(!e.is_borderless(w));
        assert_eq!(e.api().get(w).style, NORMAL_STYLE);
        assert_eq!(e.api().get(w).ex_style, NORMAL_EX_STYLE);
    }

    #[test]
    fn watcher_restrips_a_returning_frame() {
        let api = FakeApi::new();
        let w = api.add(game());
        let mut e = engine(api);
        e.toggle(w);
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
    fn games_that_fight_back_are_restored_with_a_notice() {
        let api = FakeApi::new();
        let w = api.add(game());
        let before = api.get(w);
        let mut e = engine(api);
        e.toggle(w);
        e.api().with(w, |g| g.fights = true);
        e.api().with(w, |g| g.style |= style::FRAME);

        let mut notices = Vec::new();
        for t in 0..10 {
            notices.extend(e.tick(t * 100));
        }
        assert_eq!(
            notices,
            vec![Notice::WontStayBorderless {
                exe: Some("game.exe".into())
            }]
        );
        assert!(!e.is_borderless(w));
        assert_eq!(
            e.api().get(w).rect,
            before.rect,
            "put back where it started"
        );
    }

    #[test]
    fn occasional_returns_spread_out_do_not_give_up() {
        let api = FakeApi::new();
        let w = api.add(game());
        let mut e = engine(api);
        e.toggle(w);
        for t in 0..10 {
            e.api().with(w, |g| g.style |= style::FRAME);
            assert!(e.tick(t * 5000).is_empty());
        }
        assert!(e.is_borderless(w));
    }

    #[test]
    fn moving_a_borderless_window_moves_the_restore_target() {
        let api = FakeApi::new();
        let w = api.add(game());
        let before = api.get(w);
        let mut e = engine(api);
        e.toggle(w);

        // FancyZones moves it 100 px left and makes it 40 px shorter.
        e.api().with(w, |g| {
            g.rect.x -= 100;
            g.rect.h -= 40;
        });
        e.tick(100);
        e.toggle(w);
        let after = e.api().get(w);
        assert_eq!(
            after.rect,
            Rect::new(
                before.rect.x - 100,
                before.rect.y,
                before.rect.w,
                before.rect.h - 40
            )
        );
    }

    #[test]
    fn closed_windows_are_forgotten() {
        let api = FakeApi::new();
        let w = api.add(game());
        let mut e = engine(api);
        e.toggle(w);
        e.api().close(w);
        e.tick(100);
        assert!(!e.is_borderless(w));
    }

    #[test]
    fn state_survives_a_restart_but_rejects_reused_handles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");

        let api = FakeApi::new();
        let kept = api.add(game());
        let reused = api.add(game());
        let mut e = Engine::new(api, EngineConfig::default(), Some(path.clone()));
        e.toggle(kept);
        e.toggle(reused);
        let before = e.api().get(kept);

        // "Restart": a new engine over the same windows, where one HWND now
        // belongs to a different program.
        let Engine { api, .. } = e;
        api.with(reused, |g| g.exe = "other.exe".into());
        let mut e = Engine::new(api, EngineConfig::default(), Some(path));
        assert!(e.is_borderless(kept));
        assert!(!e.is_borderless(reused));
        assert_eq!(e.api().get(kept).rect, before.rect);
        assert_eq!(e.toggle(kept), ToggleOutcome::Restored);
    }
}
