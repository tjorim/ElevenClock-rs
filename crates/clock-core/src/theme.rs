//! What a calendar theme of one's own may say: the rules that theme files and
//! version 2 share links have in common. Reading a file or a link is elsewhere.
use crate::FontColor;

/// Longest theme `name`, in characters.
pub const NAME_MAX: usize = 48;
/// Longest `font`, in characters.
pub const FONT_MAX: usize = 128;
/// Largest `corner_radius`, in 96-DPI pixels.
pub const CORNER_RADIUS_MAX: u8 = 12;
/// The colors a theme states, in the order they are written.
pub const COLOR_FIELDS: [&str; 7] = [
    "background",
    "text",
    "muted_text",
    "week_numbers",
    "today",
    "selected",
    "border",
];

/// The rule a theme breaks. It names a field at most, never a value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThemeRule {
    Name,
    Color(&'static str),
    Font,
    CornerRadius,
}

/// A theme that follows the rules.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomTheme {
    name: String,
    colors: [FontColor; 7],
    font: Option<String>,
    corner_radius: Option<u8>,
}

fn color(value: &str) -> Option<FontColor> {
    let hex = value
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
    let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some(FontColor::new(r, g, b))
}

fn plain_name(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value == value.trim()
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

impl CustomTheme {
    /// `colors` are written `#RRGGBB`, in the order of [`COLOR_FIELDS`]. The first
    /// broken rule is reported: the name, the colors in order, the font, the
    /// corner radius.
    pub fn new(
        name: String,
        colors: [&str; 7],
        font: Option<String>,
        corner_radius: Option<u64>,
    ) -> Result<Self, ThemeRule> {
        if !plain_name(&name, NAME_MAX) {
            return Err(ThemeRule::Name);
        }
        let mut read = [FontColor::new(0, 0, 0); 7];
        for ((slot, value), field) in read.iter_mut().zip(colors).zip(COLOR_FIELDS) {
            *slot = color(value).ok_or(ThemeRule::Color(field))?;
        }
        if font
            .as_deref()
            .is_some_and(|font| !plain_name(font, FONT_MAX))
        {
            return Err(ThemeRule::Font);
        }
        let corner_radius = corner_radius
            .map(|radius| {
                u8::try_from(radius)
                    .ok()
                    .filter(|radius| *radius <= CORNER_RADIUS_MAX)
                    .ok_or(ThemeRule::CornerRadius)
            })
            .transpose()?;
        Ok(Self {
            name,
            colors: read,
            font,
            corner_radius,
        })
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    /// In the order of [`COLOR_FIELDS`].
    pub fn colors(&self) -> [FontColor; 7] {
        self.colors
    }
    pub fn font(&self) -> Option<&str> {
        self.font.as_deref()
    }
    pub fn corner_radius(&self) -> Option<u8> {
        self.corner_radius
    }
}
