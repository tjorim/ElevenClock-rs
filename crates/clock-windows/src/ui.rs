//! What the app's own drawn windows (the calendar pop-up and Settings) share:
//! their rectangle, and on Windows their Direct2D target and the plumbing of a
//! UI Automation provider.

#[cfg(windows)]
pub(crate) mod dialogs;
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

/// The turns of the mouse wheel not yet used: a precision touchpad sends a
/// notch in small parts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Wheel {
    part: i32,
}
impl Wheel {
    /// One notch, `WHEEL_DELTA`.
    pub const NOTCH: i32 = 120;

    /// Take one message's `delta`, positive away from the user, and return the
    /// steps to move: negative for earlier ones, as turning away is. What is
    /// left of a step is kept, until the wheel turns the other way. For more
    /// than one step a notch, pass `delta` times their number.
    pub fn turn(&mut self, delta: i32) -> i32 {
        if delta.signum() == -self.part.signum() {
            self.part = 0;
        }
        let total = self.part.saturating_add(delta);
        self.part = total % Self::NOTCH;
        -(total / Self::NOTCH)
    }
}
