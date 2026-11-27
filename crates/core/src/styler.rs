//! The actual window surgery: strip the frame, fit the footprint, put it back.

use crate::geom::Rect;
use crate::platform::{ApiResult, CornerPreference, WindowApi, WindowId, style};
use crate::session::{Session, Snapshot};

/// Options that affect how a window is made borderless.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyleOptions {
    pub corners: CornerPreference,
    pub strip_edges: bool,
}

impl Default for StyleOptions {
    fn default() -> Self {
        Self {
            corners: CornerPreference::Round,
            strip_edges: true,
        }
    }
}

/// The footprint that keeps the window's visible outline: the game area grows
/// into the space the title bar and borders used to occupy.
pub fn keep_outline_footprint(api: &impl WindowApi, w: WindowId) -> ApiResult<Rect> {
    if let Some(v) = api.visible_bounds(w).filter(|r| !r.is_empty()) {
        return Ok(v);
    }
    // Fallback approximation: client area's sides/bottom, the window's top.
    let win = api.window_rect(w)?;
    let client = api.client_rect(w)?;
    Ok(Rect::new(
        client.x,
        win.y,
        client.w,
        client.bottom() - win.y,
    ))
}

/// Capture what we need to undo our changes later.
pub fn snapshot(api: &impl WindowApi, w: WindowId) -> ApiResult<Snapshot> {
    Ok(Snapshot {
        rect: api.window_rect(w)?,
        style: api.style(w)?,
        ex_style: api.ex_style(w)?,
    })
}

/// Strip the frame and fit the window to the session's footprint.
///
/// Starts from the window's *current* styles, so anything the game changed
/// meanwhile (other than the frame) is left as the game wants it.
pub fn apply(api: &impl WindowApi, s: &Session, opts: StyleOptions) -> ApiResult<()> {
    let w = s.window;
    api.set_style(w, api.style(w)? & !style::FRAME)?;
    if opts.strip_edges {
        api.set_ex_style(w, api.ex_style(w)? & !style::WS_EX_EDGES)?;
    }
    api.refresh_frame(w)?;
    api.move_window(w, s.footprint)?;
    api.set_corner_preference(w, opts.corners);
    Ok(())
}

/// Put the original styles and rect back.
pub fn restore(api: &impl WindowApi, s: &Session) -> ApiResult<()> {
    let w = s.window;
    if api.show_state(w) != crate::platform::ShowState::Normal {
        api.restore_show_state(w);
    }
    api.set_style(w, s.original.style)?;
    api.set_ex_style(w, s.original.ex_style)?;
    api.refresh_frame(w)?;
    api.move_window(w, s.original.rect)?;
    api.set_corner_preference(w, CornerPreference::Default);
    Ok(())
}

/// Best-effort undo after a failed `apply`: styles only, errors ignored.
pub fn rollback_styles(api: &impl WindowApi, s: &Session) {
    let w = s.window;
    let _ = api.set_style(w, s.original.style);
    let _ = api.set_ex_style(w, s.original.ex_style);
    let _ = api.refresh_frame(w);
}
