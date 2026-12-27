//! What the app's own drawn windows (the calendar pop-up and Settings) share:
//! their rectangle, and on Windows their Direct2D target and the plumbing of a
//! UI Automation provider.

#[cfg(windows)]
pub(crate) mod native;
#[cfg(windows)]
pub(crate) mod uia;

/// Client-space rectangle in physical pixels (origin at top-left of the window).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub struct ClientRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl ClientRect {
    pub const fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
        Self {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    pub const fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    /// Shrink on every side by `px`, clamped so the rectangle never inverts; a
    /// negative `px` grows it.
    pub fn inset(self, px: i32) -> Self {
        let dx = px.min(self.width() / 2);
        let dy = px.min(self.height() / 2);
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right - dx,
            bottom: self.bottom - dy,
        }
    }
}
