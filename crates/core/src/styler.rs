//! The actual window surgery: strip the frame, fit the footprint, put it back.

use crate::geom::Rect;
use crate::platform::{ApiResult, BorderColor, CornerPreference, ShowState, WindowApi, WindowId, style};
use crate::session::{Session, Snapshot};
use crate::settings::Border;

/// The window's visible outline (what the user sees as "the window"). Falls
/// back to an approximation when DWM can't say: the client area's
/// sides/bottom and the window's top.
pub fn visible_outline(api: &impl WindowApi, w: WindowId) -> ApiResult<Rect> {
    if let Some(v) = api.visible_bounds(w).filter(|r| !r.is_empty()) {
        return Ok(v);
    }
    let win = api.window_rect(w)?;
    let client = api.client_rect(w)?;
    Ok(Rect::new(client.x, win.y, client.w, client.bottom() - win.y))
}

/// Capture what we need to undo our changes later.
pub fn snapshot(api: &impl WindowApi, w: WindowId) -> ApiResult<Snapshot> {
    Ok(Snapshot {
        rect: api.window_rect(w)?,
        style: api.style(w)?,
        ex_style: api.ex_style(w)?,
        topmost: api.is_topmost(w),
        outline: visible_outline(api, w)?,
        client: api.client_rect(w)?,
    })
}

pub fn border_color(b: Border) -> BorderColor {
    match b {
        Border::MatchWindows => BorderColor::Default,
        Border::Hidden => BorderColor::None,
        Border::Color { rgb } => BorderColor::Rgb(rgb),
    }
}

/// Strip the frame and fit the window to the session's footprint, with the
/// preset's appearance and the session's topmost state.
///
/// Starts from the window's *current* styles, so anything the game changed
/// meanwhile (other than the frame) is left as the game wants it.
pub fn apply(api: &impl WindowApi, s: &Session) -> ApiResult<()> {
    let w = s.window;
    api.set_style(w, api.style(w)? & !style::FRAME)?;
    if s.preset.strip_edges {
        api.set_ex_style(w, api.ex_style(w)? & !style::WS_EX_EDGES)?;
    }
    api.refresh_frame(w)?;
    api.move_window(w, s.footprint)?;
    api.set_corner_preference(w, s.preset.corners.preference());
    api.set_border_color(w, border_color(s.preset.border));
    if api.is_topmost(w) != s.topmost {
        api.set_topmost(w, s.topmost)?;
    }
    Ok(())
}

/// Put the original styles, rect and topmost state back.
pub fn restore(api: &impl WindowApi, s: &Session) -> ApiResult<()> {
    let w = s.window;
    if api.show_state(w) != ShowState::Normal {
        api.restore_show_state(w);
    }
    api.set_style(w, s.original.style)?;
    api.set_ex_style(w, s.original.ex_style)?;
    api.refresh_frame(w)?;
    api.move_window(w, s.original.rect)?;
    api.set_corner_preference(w, CornerPreference::Default);
    api.set_border_color(w, BorderColor::Default);
    if api.is_topmost(w) != s.original.topmost {
        api.set_topmost(w, s.original.topmost)?;
    }
    Ok(())
}

/// Best-effort undo after a failed `apply`: styles only, errors ignored.
pub fn rollback_styles(api: &impl WindowApi, s: &Session) {
    let w = s.window;
    let _ = api.set_style(w, s.original.style);
    let _ = api.set_ex_style(w, s.original.ex_style);
    let _ = api.refresh_frame(w);
}
