//! Where a borderless window goes for each size mode.

use crate::geom::Rect;
use crate::settings::{CenteredSize, SizeMode};

/// A display: its full bounds and its work area (bounds minus the taskbar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    pub bounds: Rect,
    pub work: Rect,
}

/// Measurements of the window taken before we changed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measured {
    /// Visible outline (no invisible resize borders).
    pub outline: Rect,
    /// Game (client) area.
    pub client: Rect,
}

/// The borderless window's rect for `mode` on `monitor`.
pub fn resolve(mode: &SizeMode, m: Measured, monitor: Monitor) -> Rect {
    match *mode {
        SizeMode::KeepOutline => m.outline,
        SizeMode::KeepGameSize => m.client,
        SizeMode::FillMonitor => monitor.bounds,
        SizeMode::FillWorkArea => monitor.work,
        SizeMode::Centered { size, within_work_area } => {
            let area = if within_work_area { monitor.work } else { monitor.bounds };
            let (w, h) = match size {
                CenteredSize::Fixed { w, h } => (w.min(area.w), h.min(area.h)),
                CenteredSize::Aspect { w, h } => fit_aspect(w, h, area.w, area.h),
            };
            center(w.max(1), h.max(1), area)
        }
        SizeMode::SavedRect { rect } => rect.unwrap_or(m.outline),
    }
}

/// The largest `aw:ah` rectangle that fits in `max_w` x `max_h`.
pub fn fit_aspect(aw: i32, ah: i32, max_w: i32, max_h: i32) -> (i32, i32) {
    let (aw, ah) = (i64::from(aw.max(1)), i64::from(ah.max(1)));
    let (mw, mh) = (i64::from(max_w), i64::from(max_h));
    // Width-limited if the area is relatively taller than the ratio.
    if mw * ah <= mh * aw { (max_w, (mw * ah / aw) as i32) } else { ((mh * aw / ah) as i32, max_h) }
}

pub fn center(w: i32, h: i32, area: Rect) -> Rect {
    Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h)
}

/// Map a rect from one monitor to the same relative spot on another,
/// scaling with the monitors' sizes.
pub fn map_to_monitor(r: Rect, from: Monitor, to: Monitor) -> Rect {
    let (f, t) = (from.bounds, to.bounds);
    let sx = |v: i32| (i64::from(v) * i64::from(t.w) / i64::from(f.w.max(1))) as i32;
    let sy = |v: i32| (i64::from(v) * i64::from(t.h) / i64::from(f.h.max(1))) as i32;
    Rect::new(t.x + sx(r.x - f.x), t.y + sy(r.y - f.y), sx(r.w), sy(r.h))
}

/// The monitor after `current` in left-to-right, top-to-bottom order (wrapping).
pub fn next_monitor(monitors: &[Monitor], current: Monitor) -> Option<Monitor> {
    if monitors.len() < 2 {
        return None;
    }
    let mut sorted = monitors.to_vec();
    sorted.sort_by_key(|m| (m.bounds.x, m.bounds.y));
    let i = sorted.iter().position(|m| *m == current)?;
    Some(sorted[(i + 1) % sorted.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    // The user's 5120x1440 super-ultrawide with a 48 px taskbar.
    const ULTRA: Monitor = Monitor { bounds: Rect::new(0, 0, 5120, 1440), work: Rect::new(0, 0, 5120, 1392) };
    const SIDE: Monitor =
        Monitor { bounds: Rect::new(5120, 0, 1920, 1080), work: Rect::new(5120, 0, 1920, 1040) };
    const M: Measured =
        Measured { outline: Rect::new(1288, 16, 2544, 1360), client: Rect::new(1289, 47, 2542, 1328) };

    #[test]
    fn simple_modes() {
        assert_eq!(resolve(&SizeMode::KeepOutline, M, ULTRA), M.outline);
        assert_eq!(resolve(&SizeMode::KeepGameSize, M, ULTRA), M.client);
        assert_eq!(resolve(&SizeMode::FillMonitor, M, ULTRA), ULTRA.bounds);
        assert_eq!(resolve(&SizeMode::FillWorkArea, M, ULTRA), ULTRA.work);
        assert_eq!(resolve(&SizeMode::SavedRect { rect: None }, M, ULTRA), M.outline);
        let r = Rect::new(10, 20, 300, 400);
        assert_eq!(resolve(&SizeMode::SavedRect { rect: Some(r) }, M, ULTRA), r);
    }

    #[test]
    fn centered_16_9_on_the_ultrawide() {
        let mode = SizeMode::Centered { size: CenteredSize::Aspect { w: 16, h: 9 }, within_work_area: false };
        assert_eq!(resolve(&mode, M, ULTRA), Rect::new(1280, 0, 2560, 1440));
        let in_work =
            SizeMode::Centered { size: CenteredSize::Aspect { w: 16, h: 9 }, within_work_area: true };
        // 1392 tall -> 2474.67 wide, floored.
        assert_eq!(resolve(&in_work, M, ULTRA), Rect::new(1323, 0, 2474, 1392));
    }

    #[test]
    fn centered_fixed_is_clamped_to_the_area() {
        let mode =
            SizeMode::Centered { size: CenteredSize::Fixed { w: 1920, h: 1080 }, within_work_area: false };
        assert_eq!(resolve(&mode, M, ULTRA), Rect::new(1600, 180, 1920, 1080));
        let huge =
            SizeMode::Centered { size: CenteredSize::Fixed { w: 9999, h: 9999 }, within_work_area: true };
        assert_eq!(resolve(&huge, M, ULTRA), ULTRA.work);
        let tiny = SizeMode::Centered { size: CenteredSize::Fixed { w: 0, h: -5 }, within_work_area: false };
        assert_eq!(resolve(&tiny, M, SIDE).w, 1);
    }

    #[test]
    fn aspect_fitting() {
        assert_eq!(fit_aspect(16, 9, 5120, 1440), (2560, 1440), "height-limited");
        assert_eq!(fit_aspect(21, 9, 1920, 1080), (1920, 822), "width-limited");
        assert_eq!(fit_aspect(16, 9, 1920, 1080), (1920, 1080), "exact");
        assert_eq!(fit_aspect(4, 3, 1600, 1200), (1600, 1200), "exact, other ratio");
        assert_eq!(fit_aspect(0, 0, 100, 50), (50, 50), "bad ratio treated as 1:1");
        assert_eq!(fit_aspect(1, 1, 300, 200), (200, 200));
        assert_eq!(fit_aspect(1, 1, 200, 300), (200, 200));
    }

    #[test]
    fn centering() {
        assert_eq!(center(100, 50, Rect::new(10, 20, 300, 150)), Rect::new(110, 70, 100, 50));
        assert_eq!(center(300, 150, Rect::new(10, 20, 300, 150)), Rect::new(10, 20, 300, 150));
    }

    #[test]
    fn mapping_between_monitors() {
        let r = Rect::new(1280, 0, 2560, 1440); // centered half of the ultrawide
        assert_eq!(map_to_monitor(r, ULTRA, SIDE), Rect::new(5120 + 480, 0, 960, 1080));
        assert_eq!(map_to_monitor(Rect::new(5120 + 480, 0, 960, 1080), SIDE, ULTRA), r);
        let offset = Rect::new(100, 200, 300, 400);
        let same = map_to_monitor(offset, ULTRA, ULTRA);
        assert_eq!(same, offset);
    }

    #[test]
    fn mapping_with_vertical_offsets() {
        let top = Monitor { bounds: Rect::new(0, -1080, 1920, 1080), work: Rect::new(0, -1080, 1920, 1040) };
        let low = Monitor { bounds: Rect::new(0, 200, 1920, 1080), work: Rect::new(0, 200, 1920, 1040) };
        let r = Rect::new(100, -980, 800, 600);
        assert_eq!(map_to_monitor(r, top, low), Rect::new(100, 300, 800, 600));
    }

    #[test]
    fn next_monitor_order() {
        let left = Monitor { bounds: Rect::new(-1920, 0, 1920, 1080), work: Rect::new(-1920, 0, 1920, 1040) };
        let all = [SIDE, ULTRA, left];
        assert_eq!(next_monitor(&all, left), Some(ULTRA));
        assert_eq!(next_monitor(&all, ULTRA), Some(SIDE));
        assert_eq!(next_monitor(&all, SIDE), Some(left), "wraps around");
        assert_eq!(next_monitor(&[ULTRA], ULTRA), None);
        assert_eq!(next_monitor(&[ULTRA, SIDE], left), None, "unknown current monitor");
    }
}
