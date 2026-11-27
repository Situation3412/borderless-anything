//! The seam between Borderless's logic and the operating system.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::geom::Rect;
use crate::geometry::Monitor;

#[cfg(any(test, feature = "fake"))]
pub mod fake;
#[cfg(windows)]
pub mod win32;
/// Real test windows for integration/e2e tests.
#[cfg(windows)]
#[path = "win32_testing.rs"]
pub mod win32_testing;

/// A top-level window handle (an HWND), stored as a plain integer so it can be
/// compared, hashed and saved to disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WindowId(pub isize);

impl fmt::Display for WindowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

/// A black-out panel we own (a window of our own, behind the game).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CurtainId(pub isize);

/// Window style bits we care about.
pub mod style {
    /// Title bar plus the thin border (WS_BORDER | WS_DLGFRAME).
    pub const WS_CAPTION: u32 = 0x00C0_0000;
    /// Resize border.
    pub const WS_THICKFRAME: u32 = 0x0004_0000;
    /// Everything we remove from the normal style.
    pub const FRAME: u32 = WS_CAPTION | WS_THICKFRAME;
    /// WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE:
    /// leftover 1-2 px edges some apps add.
    pub const WS_EX_EDGES: u32 = 0x0002_0301;
    /// Always on top. Only ever *changed* via SetWindowPos, never by setting the style.
    pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowState {
    Normal,
    Minimized,
    Maximized,
}

/// Values for DWMWA_WINDOW_CORNER_PREFERENCE (Windows 11; ignored on 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CornerPreference {
    Default = 0,
    DoNotRound = 1,
    Round = 2,
    RoundSmall = 3,
}

/// DWMWA_BORDER_COLOR values (Windows 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderColor {
    Default,
    None,
    /// 0xRRGGBB
    Rgb(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// The window no longer exists.
    Gone,
    /// Usually a window owned by an elevated (administrator) process.
    AccessDenied,
    Other(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Gone => f.write_str("the window no longer exists"),
            ApiError::AccessDenied => {
                f.write_str("access denied (the window may belong to an elevated process)")
            }
            ApiError::Other(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ApiError {}

pub type ApiResult<T> = Result<T, ApiError>;

/// Everything Borderless needs to do to other programs' windows.
///
/// Methods take `&self`: the real implementation is stateless, and the fake
/// uses interior mutability (`RefCell`) for its pretend windows.
pub trait WindowApi {
    fn is_window(&self, w: WindowId) -> bool;
    fn style(&self, w: WindowId) -> ApiResult<u32>;
    fn ex_style(&self, w: WindowId) -> ApiResult<u32>;
    fn set_style(&self, w: WindowId, style: u32) -> ApiResult<()>;
    fn set_ex_style(&self, w: WindowId, ex_style: u32) -> ApiResult<()>;
    /// Make Windows recalculate the frame after a style change
    /// (SetWindowPos with SWP_FRAMECHANGED and no move/size).
    fn refresh_frame(&self, w: WindowId) -> ApiResult<()>;
    /// GetWindowRect: includes the invisible resize borders on Windows 10/11.
    fn window_rect(&self, w: WindowId) -> ApiResult<Rect>;
    /// The client ("game") area in screen coordinates.
    fn client_rect(&self, w: WindowId) -> ApiResult<Rect>;
    /// The window's visible outline (DWMWA_EXTENDED_FRAME_BOUNDS), if available.
    fn visible_bounds(&self, w: WindowId) -> Option<Rect>;
    fn move_window(&self, w: WindowId, r: Rect) -> ApiResult<()>;
    fn show_state(&self, w: WindowId) -> ShowState;
    /// Un-maximize / un-minimize (ShowWindow SW_RESTORE).
    fn restore_show_state(&self, w: WindowId);
    /// Executable file name, e.g. `Gw2-64.exe`.
    fn process_name(&self, w: WindowId) -> Option<String>;
    fn class_name(&self, w: WindowId) -> Option<String>;
    fn title(&self, w: WindowId) -> Option<String>;
    fn set_corner_preference(&self, w: WindowId, pref: CornerPreference);
    fn set_border_color(&self, w: WindowId, color: BorderColor);
    fn is_topmost(&self, w: WindowId) -> bool;
    fn set_topmost(&self, w: WindowId, on: bool) -> ApiResult<()>;
    fn foreground(&self) -> Option<WindowId>;

    /// The monitor the window is mostly on.
    fn monitor_of(&self, w: WindowId) -> Option<Monitor>;
    fn monitors(&self) -> Vec<Monitor>;

    /// Confine the cursor to `r`, or release it with `None`.
    fn clip_cursor(&self, r: Option<Rect>);

    /// Visible top-level windows (for applying profiles at startup).
    fn top_level_windows(&self) -> Vec<WindowId>;
    /// Top-level windows (visible or not) of the process that owns `w`.
    fn windows_of_process(&self, w: WindowId) -> Vec<WindowId>;

    /// Create a hidden, click-through-free, non-activating panel of `rgb`.
    fn create_curtain(&self, rgb: u32) -> Option<CurtainId>;
    /// Show the curtain over `r`, directly beneath `below` in z-order.
    fn show_curtain(&self, c: CurtainId, r: Rect, below: WindowId);
    fn hide_curtain(&self, c: CurtainId);
    fn destroy_curtain(&self, c: CurtainId);
}
