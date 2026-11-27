use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::geom::Rect;
use crate::platform::WindowId;

/// How a window looked before we touched it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub rect: Rect,
    pub style: u32,
    pub ex_style: u32,
}

/// One window we've made borderless.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub window: WindowId,
    /// Executable name, used to reject a reused HWND after a restart.
    pub exe: Option<String>,
    pub original: Snapshot,
    /// Where the borderless window should sit (its whole outer rect).
    pub footprint: Rect,
    /// When (ms) the game put its frame back recently. Not saved to disk.
    #[serde(skip)]
    pub reapplied: VecDeque<u64>,
}

impl Session {
    /// Record that the frame came back at `now`; returns how many times that
    /// happened within the last `window_ms`.
    pub fn note_reapplied(&mut self, now: u64, window_ms: u64) -> usize {
        while self
            .reapplied
            .front()
            .is_some_and(|&t| now.saturating_sub(t) > window_ms)
        {
            self.reapplied.pop_front();
        }
        self.reapplied.push_back(now);
        self.reapplied.len()
    }

    /// The borderless window was moved/resized to `now_at`: adopt it as the
    /// footprint and shift the original rect by the same amount, so restoring
    /// puts the frame around where the window is now.
    pub fn track_move(&mut self, now_at: Rect) -> bool {
        let f = self.footprint;
        if now_at == f {
            return false;
        }
        let o = &mut self.original.rect;
        o.x += now_at.x - f.x;
        o.y += now_at.y - f.y;
        o.w += now_at.w - f.w;
        o.h += now_at.h - f.h;
        self.footprint = now_at;
        true
    }
}
