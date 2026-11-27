//! In-memory pretend windows for tests. Frame sizes mimic Windows 11 at 100%
//! scaling: 8 px side/bottom frame (7 px of it invisible) and a 31 px title bar.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use super::{
    ApiError, ApiResult, BorderColor, CornerPreference, CurtainId, ShowState, WindowApi, WindowId, style,
};
use crate::geom::Rect;
use crate::geometry::Monitor;

pub const FRAME_SIDE: i32 = 8;
pub const FRAME_TOP: i32 = 31;
pub const INVISIBLE: i32 = 7;

/// Normal captioned window style (WS_OVERLAPPEDWINDOW | WS_VISIBLE).
pub const NORMAL_STYLE: u32 = 0x14CF_0000;
pub const NORMAL_EX_STYLE: u32 = 0x0000_0100;

/// The user's 5120x1440 ultrawide (48 px taskbar) and a 1080p monitor to its right.
pub const ULTRAWIDE: Monitor =
    Monitor { bounds: Rect::new(0, 0, 5120, 1440), work: Rect::new(0, 0, 5120, 1392) };
pub const SIDE: Monitor =
    Monitor { bounds: Rect::new(5120, 0, 1920, 1080), work: Rect::new(5120, 0, 1920, 1040) };

#[derive(Debug, Clone)]
pub struct FakeWindow {
    pub style: u32,
    pub ex_style: u32,
    /// Outer window rect (GetWindowRect).
    pub rect: Rect,
    pub exe: String,
    pub class: String,
    pub title: String,
    pub pid: u32,
    pub visible: bool,
    pub show: ShowState,
    /// Re-adds its frame the instant it's removed, like Guild Wars 2.
    pub fights: bool,
    /// Rejects changes, like an elevated window.
    pub access_denied: bool,
    pub corner: CornerPreference,
    pub border: BorderColor,
    /// Moving fails (after the style change succeeded).
    pub fail_moves: bool,
    /// The window closes the moment it's moved.
    pub vanish_on_move: bool,
    /// DWM can't report the visible outline.
    pub no_dwm: bool,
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
            class: "GameWindowClass".into(),
            title: exe.trim_end_matches(".exe").to_owned(),
            pid: 100,
            visible: true,
            show: ShowState::Normal,
            fights: false,
            access_denied: false,
            corner: CornerPreference::Default,
            border: BorderColor::Default,
            fail_moves: false,
            vanish_on_move: false,
            no_dwm: false,
        }
    }

    pub fn framed(&self) -> bool {
        self.style & style::WS_CAPTION != 0
    }

    pub fn topmost(&self) -> bool {
        self.ex_style & style::WS_EX_TOPMOST != 0
    }

    pub fn client(&self) -> Rect {
        let r = self.rect;
        if self.framed() {
            Rect::new(r.x + FRAME_SIDE, r.y + FRAME_TOP, r.w - 2 * FRAME_SIDE, r.h - FRAME_TOP - FRAME_SIDE)
        } else {
            r
        }
    }

    pub fn visible_outline(&self) -> Rect {
        let r = self.rect;
        if self.framed() { Rect::new(r.x + INVISIBLE, r.y, r.w - 2 * INVISIBLE, r.h - INVISIBLE) } else { r }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeCurtain {
    pub rgb: u32,
    /// Where it's shown and which window it sits beneath, if visible.
    pub shown: Option<(Rect, WindowId)>,
}

pub struct FakeApi {
    windows: RefCell<BTreeMap<WindowId, FakeWindow>>,
    next_id: Cell<isize>,
    foreground: Cell<Option<WindowId>>,
    monitors: RefCell<Vec<Monitor>>,
    clip: Cell<Option<Rect>>,
    curtains: RefCell<BTreeMap<CurtainId, FakeCurtain>>,
    /// Curtain creation fails (e.g. out of resources).
    pub curtains_fail: Cell<bool>,
    /// Counts SetWindowPos-style curtain placements, to check we don't spam them.
    pub curtain_placements: Cell<u32>,
}

impl Default for FakeApi {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeApi {
    pub fn new() -> Self {
        Self {
            windows: RefCell::default(),
            next_id: Cell::new(0x1000),
            foreground: Cell::new(None),
            monitors: RefCell::new(vec![ULTRAWIDE]),
            clip: Cell::new(None),
            curtains: RefCell::default(),
            curtains_fail: Cell::new(false),
            curtain_placements: Cell::new(0),
        }
    }

    fn next(&self) -> isize {
        let id = self.next_id.get();
        self.next_id.set(id + 0x10);
        id
    }

    /// Add a window and make it the foreground window.
    pub fn add(&self, w: FakeWindow) -> WindowId {
        let id = WindowId(self.next());
        self.windows.borrow_mut().insert(id, w);
        self.foreground.set(Some(id));
        id
    }

    pub fn set_monitors(&self, m: Vec<Monitor>) {
        *self.monitors.borrow_mut() = m;
    }

    pub fn set_foreground(&self, w: Option<WindowId>) {
        self.foreground.set(w);
    }

    pub fn clip(&self) -> Option<Rect> {
        self.clip.get()
    }

    pub fn curtains(&self) -> Vec<FakeCurtain> {
        self.curtains.borrow().values().cloned().collect()
    }

    /// Snapshot of a window's current state.
    pub fn get(&self, id: WindowId) -> FakeWindow {
        self.windows.borrow()[&id].clone()
    }

    /// Mutate a window in place (e.g. simulate the game moving itself).
    pub fn with<R>(&self, id: WindowId, f: impl FnOnce(&mut FakeWindow) -> R) -> R {
        f(self.windows.borrow_mut().get_mut(&id).expect("no such fake window"))
    }

    pub fn close(&self, id: WindowId) {
        self.windows.borrow_mut().remove(&id);
        if self.foreground.get() == Some(id) {
            self.foreground.set(None);
        }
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
        // Like Windows: the topmost bit can't be changed through the style.
        self.write(w, |w| w.ex_style = (new & !style::WS_EX_TOPMOST) | (w.ex_style & style::WS_EX_TOPMOST))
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
        self.read(w, |w| (!w.no_dwm).then(|| w.visible_outline())).ok().flatten()
    }

    fn move_window(&self, w: WindowId, r: Rect) -> ApiResult<()> {
        if self.read(w, |x| x.vanish_on_move)? {
            self.close(w);
            return Err(ApiError::Gone);
        }
        if self.read(w, |x| x.fail_moves)? {
            return Err(ApiError::Other("move failed".into()));
        }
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

    fn class_name(&self, w: WindowId) -> Option<String> {
        self.read(w, |w| w.class.clone()).ok()
    }

    fn title(&self, w: WindowId) -> Option<String> {
        self.read(w, |w| w.title.clone()).ok()
    }

    fn set_corner_preference(&self, w: WindowId, pref: CornerPreference) {
        let _ = self.write(w, |w| w.corner = pref);
    }

    fn set_border_color(&self, w: WindowId, color: BorderColor) {
        let _ = self.write(w, |w| w.border = color);
    }

    fn is_topmost(&self, w: WindowId) -> bool {
        self.read(w, |w| w.topmost()).unwrap_or(false)
    }

    fn set_topmost(&self, w: WindowId, on: bool) -> ApiResult<()> {
        self.write(w, |w| {
            if on {
                w.ex_style |= style::WS_EX_TOPMOST;
            } else {
                w.ex_style &= !style::WS_EX_TOPMOST;
            }
        })
    }

    fn foreground(&self) -> Option<WindowId> {
        self.foreground.get()
    }

    fn monitor_of(&self, w: WindowId) -> Option<Monitor> {
        let r = self.window_rect(w).ok()?;
        let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
        let monitors = self.monitors.borrow();
        monitors
            .iter()
            .find(|m| {
                let b = m.bounds;
                cx >= b.x && cx < b.right() && cy >= b.y && cy < b.bottom()
            })
            .or(monitors.first())
            .copied()
    }

    fn monitors(&self) -> Vec<Monitor> {
        self.monitors.borrow().clone()
    }

    fn clip_cursor(&self, r: Option<Rect>) {
        self.clip.set(r);
    }

    fn top_level_windows(&self) -> Vec<WindowId> {
        self.windows.borrow().iter().filter(|(_, w)| w.visible).map(|(id, _)| *id).collect()
    }

    fn windows_of_process(&self, w: WindowId) -> Vec<WindowId> {
        let Ok(pid) = self.read(w, |w| w.pid) else {
            return Vec::new();
        };
        self.windows.borrow().iter().filter(|(_, w)| w.pid == pid).map(|(id, _)| *id).collect()
    }

    fn create_curtain(&self, rgb: u32) -> Option<CurtainId> {
        if self.curtains_fail.get() {
            return None;
        }
        let id = CurtainId(self.next());
        self.curtains.borrow_mut().insert(id, FakeCurtain { rgb, shown: None });
        Some(id)
    }

    fn show_curtain(&self, c: CurtainId, r: Rect, below: WindowId) {
        self.curtain_placements.set(self.curtain_placements.get() + 1);
        if let Some(c) = self.curtains.borrow_mut().get_mut(&c) {
            c.shown = Some((r, below));
        }
    }

    fn hide_curtain(&self, c: CurtainId) {
        if let Some(c) = self.curtains.borrow_mut().get_mut(&c) {
            c.shown = None;
        }
    }

    fn destroy_curtain(&self, c: CurtainId) {
        self.curtains.borrow_mut().remove(&c);
    }
}
