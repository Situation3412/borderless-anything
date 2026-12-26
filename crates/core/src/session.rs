use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::geom::Rect;
use crate::geometry::Measured;
use crate::platform::{CurtainId, WindowId};
use crate::settings::{Preset, ProfileId, SizeMode};

/// How a window looked before we touched it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub rect: Rect,
    pub style: u32,
    pub ex_style: u32,
    pub topmost: bool,
    /// Visible outline and game area before we changed anything.
    pub outline: Rect,
    pub client: Rect,
}

impl Snapshot {
    pub fn measured(&self) -> Measured {
        Measured { outline: self.outline, client: self.client }
    }
}

/// One window we've made borderless.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub window: WindowId,
    /// Executable name, used to reject a reused HWND after a restart.
    pub exe: Option<String>,
    pub original: Snapshot,
    /// The preset as it was applied (a copy, so editing or deleting the preset
    /// later doesn't strand the window).
    pub preset: Preset,
    /// The profile that auto-applied it, if any.
    pub profile: Option<ProfileId>,
    /// Where the borderless window should sit (its whole outer rect).
    pub footprint: Rect,
    /// Effective extras: start from the preset, can be toggled by hotkeys.
    pub topmost: bool,
    pub lock_cursor: bool,
    /// When (ms) the game put its frame back recently. Not saved to disk.
    #[serde(skip)]
    pub reapplied: VecDeque<u64>,
    #[serde(skip)]
    pub curtain: Option<CurtainId>,
    /// Where the curtain was last shown, to avoid re-placing it every tick.
    #[serde(skip)]
    pub curtain_shown_at: Option<Rect>,
}

impl Session {
    /// Record that the frame came back at `now`; returns how many times that
    /// happened within the last `window_ms`.
    pub fn note_reapplied(&mut self, now: u64, window_ms: u64) -> usize {
        while self.reapplied.front().is_some_and(|&t| now.saturating_sub(t) > window_ms) {
            self.reapplied.pop_front();
        }
        self.reapplied.push_back(now);
        self.reapplied.len()
    }

    /// The borderless window was moved/resized to `now_at`: adopt it as the
    /// footprint and shift the original window (and its measurements) by the
    /// same amount, so restoring puts the frame around where the window is now.
    /// Resizes carry over too, but only where the footprint came from the
    /// original window. A filled or centered window says nothing about it.
    pub fn track_move(&mut self, now_at: Rect) -> bool {
        let f = self.footprint;
        if now_at == f {
            return false;
        }
        let (dx, dy) = (now_at.x - f.x, now_at.y - f.y);
        let (dw, dh) = match self.preset.size {
            SizeMode::KeepOutline | SizeMode::KeepGameSize | SizeMode::SavedRect { rect: None } => {
                (now_at.w - f.w, now_at.h - f.h)
            }
            _ => (0, 0),
        };
        for r in [&mut self.original.rect, &mut self.original.outline, &mut self.original.client] {
            r.x += dx;
            r.y += dy;
            r.w = (r.w + dw).max(1);
            r.h = (r.h + dh).max(1);
        }
        self.footprint = now_at;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::PresetId;

    fn session() -> Session {
        let r = Rect::new(100, 100, 800, 600);
        Session {
            window: WindowId(1),
            exe: None,
            original: Snapshot { rect: r, style: 0, ex_style: 0, topmost: false, outline: r, client: r },
            preset: Preset::new(PresetId(1), "p", SizeMode::KeepOutline),
            profile: None,
            footprint: r,
            topmost: false,
            lock_cursor: false,
            reapplied: VecDeque::new(),
            curtain: None,
            curtain_shown_at: None,
        }
    }

    #[test]
    fn reapply_window_slides() {
        let mut s = session();
        assert_eq!(s.note_reapplied(0, 1000), 1);
        assert_eq!(s.note_reapplied(500, 1000), 2);
        assert_eq!(s.note_reapplied(1000, 1000), 3, "exactly at the edge still counts");
        assert_eq!(s.note_reapplied(1001, 1000), 3, "the first one aged out");
        assert_eq!(s.note_reapplied(5000, 1000), 1);
    }

    #[test]
    fn track_move_shifts_everything() {
        let mut s = session();
        assert!(!s.track_move(s.footprint));
        assert!(s.track_move(Rect::new(90, 120, 810, 580)));
        let expect = Rect::new(90, 120, 810, 580);
        assert_eq!(s.footprint, expect);
        assert_eq!(s.original.rect, expect);
        assert_eq!(s.original.outline, expect);
        assert_eq!(s.original.client, expect);

        // Never collapses to nothing.
        s.original.client.h = 10;
        s.track_move(Rect::new(90, 120, 5, 5));
        assert_eq!((s.original.client.w, s.original.client.h), (5, 1));
    }

    #[test]
    fn resizing_a_filled_window_keeps_the_original_size() {
        for size in [SizeMode::FillMonitor, SizeMode::SavedRect { rect: Some(Rect::new(0, 0, 9, 9)) }] {
            let mut s = session();
            s.preset.size = size;
            s.footprint = Rect::new(0, 0, 5120, 1440);
            assert!(s.track_move(Rect::new(10, 20, 1280, 720)));
            assert_eq!(s.footprint, Rect::new(10, 20, 1280, 720));
            assert_eq!(s.original.rect, Rect::new(110, 120, 800, 600));
        }
        let mut s = session();
        s.preset.size = SizeMode::SavedRect { rect: None };
        s.track_move(Rect::new(100, 100, 900, 650));
        assert_eq!(s.original.rect, Rect::new(100, 100, 900, 650));
    }
}
