//! Text metrics, drawing commands and edit field geometry.

use crate::{
    geometry::{ClientRect, scale_dip},
    theme::Rgb,
};

/// The text styles of the window, in 96-DPI pixel sizes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Font {
    Body,
    Small,
    Heading,
    /// For page titles.
    Title,
    /// Monospaced text.
    Mono,
}
impl Font {
    pub const fn size_dip(self) -> i32 {
        match self {
            Self::Body | Self::Heading => 14,
            Self::Small => 12,
            Self::Title => 20,
            Self::Mono => 14,
        }
    }
    pub const fn family(self) -> &'static str {
        match self {
            Self::Mono => "Consolas",
            _ => "Segoe UI Variable Text",
        }
    }
    pub const fn bold(self) -> bool {
        matches!(self, Self::Heading | Self::Title)
    }
}

/// Text dimensions from the host's renderer, in physical pixels.
pub trait Measure {
    /// Width of one line.
    fn width(&self, text: &str, font: Font) -> i32;
    /// Height of one line.
    fn line(&self, font: Font) -> i32;
    /// Height of `text` wrapped at `width`.
    fn block(&self, text: &str, font: Font, width: i32) -> i32;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Align {
    Left,
    Center,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Cmd {
    /// A filled and/or outlined rectangle. The outline is inside `rect`.
    Rect {
        rect: ClientRect,
        radius: i32,
        fill: Option<Rgb>,
        stroke: Option<(Rgb, i32)>,
    },
    Line {
        from: (i32, i32),
        to: (i32, i32),
        width: i32,
        color: Rgb,
    },
    /// Text centered vertically in `rect`; wrapped at its width, or cut with an
    /// ellipsis.
    Text {
        rect: ClientRect,
        text: String,
        font: Font,
        color: Rgb,
        align: Align,
        wrap: bool,
    },
    /// The text of an edit control, which draws itself. Only pictures show it.
    EditText {
        rect: ClientRect,
        text: String,
        font: Font,
        color: Rgb,
    },
    Clip(ClientRect),
    Unclip,
}

/// Where the edit control sits inside its frame.
pub fn edit_rect(frame: ClientRect, multiline: bool, line: i32, dpi: u32) -> ClientRect {
    let side = scale_dip(9, dpi);
    if multiline {
        ClientRect {
            left: frame.left + side,
            top: frame.top + scale_dip(8, dpi),
            right: frame.right - side,
            bottom: frame.bottom - scale_dip(7, dpi),
        }
    } else {
        ClientRect::new(
            frame.left + side,
            frame.top + (frame.height() - line) / 2,
            frame.width() - side * 2,
            line,
        )
    }
}
