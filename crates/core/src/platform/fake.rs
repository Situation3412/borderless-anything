//! In-memory pretend windows for tests. Frame sizes mimic Windows 11 at 100%
//! scaling: 8 px side/bottom frame (7 px of it invisible) and a 31 px title bar.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::{ApiError, ApiResult, CornerPreference, ShowState, WindowApi, WindowId, style};
use crate::geom::Rect;

pub const FRAME_SIDE: i32 = 8;
pub const FRAME_TOP: i32 = 31;
pub const INVISIBLE: i32 = 7;

/// Normal captioned window style (WS_OVERLAPPEDWINDOW | WS_VISIBLE).
pub const NORMAL_STYLE: u32 = 0x14CF_0000;
pub const NORMAL_EX_STYLE: u32 = 0x0000_0100;

#[derive(Debug, Clone)]
pub struct FakeWindow {
    pub style: u32,
    pub ex_style: u32,
    /// Outer window rect (GetWindowRect).
    pub rect: Rect,
    pub exe: String,
    pub show: ShowState,
    /// Re-adds its frame the instant it's removed, like Guild Wars 2.
    pub fights: bool,
    /// Rejects changes, like an elevated window.
    pub access_denied: bool,
    pub corner: CornerPreference,
}

impl FakeWindow {
    /// A normal captioned window whose client area is `client`.
    pub fn captioned(exe: &str, client: Rect) -> Self {
        Self {
            style: NORMAL_STYLE,
            ex_style: NORMAL_EX_STYLE,
            rect: Rect::new(
                client.x - FRAME_SIDE,
                client.y - FRAME_TOP,
                client.w + 2 * FRAME_SIDE,
                client.h + FRAME_TOP + FRAME_SIDE,
            ),
            exe: exe.to_owned(),
            show: ShowState::Normal,
            fights: false,
            access_denied: false,
            corner: CornerPreference::Default,
        }
    }

    fn framed(&self) -> bool {
        self.style & style::WS_CAPTION != 0
    }

    pub fn client(&self) -> Rect {
        let r = self.rect;
        if self.framed() {
            Rect::new(
                r.x + FRAME_SIDE,
                r.y + FRAME_TOP,
                r.w - 2 * FRAME_SIDE,
                r.h - FRAME_TOP - FRAME_SIDE,
            )
        } else {
            r
        }
    }

    pub fn visible(&self) -> Rect {
        let r = self.rect;
        if self.framed() {
            Rect::new(r.x + INVISIBLE, r.y, r.w - 2 * INVISIBLE, r.h - INVISIBLE)
        } else {
            r
        }
    }
}

#[derive(Default)]
pub struct FakeApi {
    windows: RefCell<HashMap<WindowId, FakeWindow>>,
    next_id: Cell<isize>,
    foreground: Cell<Option<WindowId>>,
}

impl FakeApi {
    pub fn new() -> Self {
        Self {
            next_id: Cell::new(0x1000),
            ..Default::default()
        }
    }

    pub fn add(&self, w: FakeWindow) -> WindowId {
        let id = WindowId(self.next_id.get());
        self.next_id.set(id.0 + 0x10);
        self.windows.borrow_mut().insert(id, w);
        self.foreground.set(Some(id));
        id
    }

    /// Snapshot of a window's current state.
    pub fn get(&self, id: WindowId) -> FakeWindow {
        self.windows.borrow()[&id].clone()
    }

    /// Mutate a window in place (e.g. simulate the game moving itself).
    pub fn with<R>(&self, id: WindowId, f: impl FnOnce(&mut FakeWindow) -> R) -> R {
        f(self
            .windows
            .borrow_mut()
            .get_mut(&id)
            .expect("no such fake window"))
    }

    pub fn close(&self, id: WindowId) {
        self.windows.borrow_mut().remove(&id);
    }

    fn read<R>(&self, id: WindowId, f: impl FnOnce(&FakeWindow) -> R) -> ApiResult<R> {
        self.windows.borrow().get(&id).map(f).ok_or(ApiError::Gone)
    }

    fn write(&self, id: WindowId, f: impl FnOnce(&mut FakeWindow)) -> ApiResult<()> {
        let mut map = self.windows.borrow_mut();
        let w = map.get_mut(&id).ok_or(ApiError::Gone)?;
        if w.access_denied {
            return Err(ApiError::AccessDenied);
        }
        f(w);
        Ok(())
    }
}

impl WindowApi for FakeApi {
    fn is_window(&self, w: WindowId) -> bool {
        self.windows.borrow().contains_key(&w)
    }

    fn style(&self, w: WindowId) -> ApiResult<u32> {
        self.read(w, |w| w.style)
    }

    fn ex_style(&self, w: WindowId) -> ApiResult<u32> {
        self.read(w, |w| w.ex_style)
    }

    fn set_style(&self, w: WindowId, new: u32) -> ApiResult<()> {
        self.write(w, |w| {
            w.style = new;
            if w.fights {
                w.style |= style::FRAME; // "no, I want my title bar"
            }
        })
    }

    fn set_ex_style(&self, w: WindowId, new: u32) -> ApiResult<()> {
        self.write(w, |w| w.ex_style = new)
    }

    fn refresh_frame(&self, w: WindowId) -> ApiResult<()> {
        self.read(w, |_| ())
    }

    fn window_rect(&self, w: WindowId) -> ApiResult<Rect> {
        self.read(w, |w| w.rect)
    }

    fn client_rect(&self, w: WindowId) -> ApiResult<Rect> {
        self.read(w, |w| w.client())
    }

    fn visible_bounds(&self, w: WindowId) -> Option<Rect> {
        self.read(w, |w| w.visible()).ok()
    }

    fn move_window(&self, w: WindowId, r: Rect) -> ApiResult<()> {
        self.write(w, |w| w.rect = r)
    }

    fn show_state(&self, w: WindowId) -> ShowState {
        self.read(w, |w| w.show).unwrap_or(ShowState::Normal)
    }

    fn restore_show_state(&self, w: WindowId) {
        let _ = self.write(w, |w| w.show = ShowState::Normal);
    }

    fn process_name(&self, w: WindowId) -> Option<String> {
        self.read(w, |w| w.exe.clone()).ok()
    }

    fn set_corner_preference(&self, w: WindowId, pref: CornerPreference) {
        let _ = self.write(w, |w| w.corner = pref);
    }

    fn foreground(&self) -> Option<WindowId> {
        self.foreground.get()
    }
}
