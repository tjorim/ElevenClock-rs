//! Physical pixel geometry and DPI conversion.

pub const BASE_DPI: u32 = 96;

/// Round-to-nearest conversion of a 96-DPI length, saturating at the i32 range.
pub fn scale_dip(dip: i32, dpi: u32) -> i32 {
    let scaled =
        (i64::from(dip) * i64::from(dpi) + i64::from(BASE_DPI) / 2).div_euclid(i64::from(BASE_DPI));
    scaled.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Rectangle in physical pixels. Client rectangles start at the window's top left.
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
