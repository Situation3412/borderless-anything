use serde::{Deserialize, Serialize};

/// A screen rectangle in physical pixels: position plus size, like
/// `System.Drawing.Rectangle` (not Win32's left/top/right/bottom RECT).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(&self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub const fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_and_emptiness() {
        let r = Rect::new(10, 20, 300, 400);
        assert_eq!((r.right(), r.bottom()), (310, 420));
        assert!(!r.is_empty());
        assert!(Rect::new(0, 0, 0, 5).is_empty());
        assert!(Rect::new(0, 0, 5, 0).is_empty());
        assert!(Rect::new(0, 0, -1, 5).is_empty());
    }
}
