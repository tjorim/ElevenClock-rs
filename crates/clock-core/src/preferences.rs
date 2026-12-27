//! Editable Settings drafts and immutable, validated runtime preferences.
use crate::{CompiledFormat, FormatError};
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Monitors {
    Primary,
    All,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Theme {
    System,
    Light,
    Dark,
    /// Sample the composited taskbar and paint its colour (phase 5a).
    TaskbarMatch,
}
/// Where the clock sits vertically.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ClockLocation {
    /// In the taskbar's row.
    #[default]
    Taskbar,
    /// Against the top edge of the screen.
    ScreenTop,
    /// Against the bottom edge of the screen.
    ScreenBottom,
}
/// A user-chosen text color. Components are sRGB bytes; there is no alpha.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FontColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}
impl FontColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}
/// Where each line of text sits within the clock's area.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum TextAlignment {
    Left,
    #[default]
    Center,
    Right,
}
/// How the text is set. Emphasis is part of measurement (bold text is wider, so
/// the fit check must see it); alignment only moves the lines.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub alignment: TextAlignment,
}
/// What a left click, or a screen-reader Invoke, on an overlay does.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum ClickAction {
    /// Open the Windows calendar (the historical behaviour).
    #[default]
    Calendar,
    /// Open the app's own month pop-up, with ISO week numbers.
    AppCalendar,
    /// Launch the user's program or document at this path via the shell.
    Launch(String),
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Preferences {
    pub format: String,
    pub monitors: Monitors,
    pub font_size_pt: u8,
    pub theme: Theme,
    pub update_check_enabled: bool,
    /// `None` follows the theme's text color.
    pub font_color: Option<FontColor>,
    pub text_style: TextStyle,
    /// `None` uses the system message font. Whether the family exists on the
    /// machine is checked by the Windows settings layer, not here.
    pub font_family: Option<String>,
    /// What clicking the overlay does. Structural checks only; whether the path
    /// exists is the shell's answer at click time.
    pub click_action: ClickAction,
    /// Phase 5b: grow the overlay right across the notification area so the
    /// strip reads clean. A click on the covered strip opens the notification
    /// center; Show Desktop is never covered.
    pub cover_notifications: bool,
    /// Extra width in 96-DPI pixels, added on the side away from Show Desktop.
    /// The overlay never becomes narrower than the native clock.
    pub extra_width_dip: u16,
    /// Horizontal shift in 96-DPI pixels. Negative moves left. The overlay still
    /// covers the native clock when it replaces that slot, and stays on the
    /// taskbar.
    pub x_offset_dip: i16,
    /// Place the visible clock on the left of the taskbar.
    pub clock_on_left: bool,
    /// Cover the Windows clock. Default false. Used when the custom clock is
    /// not in its place (on the left of the taskbar, or off the taskbar);
    /// replacement placement always covers that slot.
    pub cover_windows_clock: bool,
    /// Show a second clock at the other end of the taskbar: one over the Windows
    /// clock and one at the far end, whatever `clock_on_left` says.
    pub second_clock: bool,
    pub location: ClockLocation,
    /// Vertical shift in 96-DPI pixels. Negative moves up.
    pub y_offset_dip: i16,
    /// Keep a clock that is off the taskbar behind other windows.
    pub pin_to_desktop: bool,
}

/// Inclusive bounds for extra clock width, in 96-DPI pixels.
pub const EXTRA_WIDTH_MAX: u16 = 200;
/// Inclusive bounds for the horizontal clock offset, in 96-DPI pixels.
pub const X_OFFSET_MAX: i16 = 200;
/// Inclusive bounds for the vertical clock offset, in 96-DPI pixels.
pub const Y_OFFSET_MAX: i16 = 200;
impl Default for Preferences {
    fn default() -> Self {
        Self {
            format: "%H:%M\n%g%V.%u".into(),
            monitors: Monitors::Primary,
            font_size_pt: 9,
            theme: Theme::System,
            update_check_enabled: false,
            cover_notifications: false,
            font_color: None,
            text_style: TextStyle::default(),
            font_family: None,
            click_action: ClickAction::default(),
            extra_width_dip: 0,
            x_offset_dip: 0,
            clock_on_left: false,
            cover_windows_clock: false,
            second_clock: false,
            location: ClockLocation::default(),
            y_offset_dip: 0,
            pin_to_desktop: false,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PreferencesError {
    FontSizeOutOfRange(i64),
    Format(FormatError),
    InvalidMonitors(String),
    InvalidTheme(String),
    InvalidAlignment(String),
    InvalidFontFamily,
    InvalidClickPath,
    ExtraWidthOutOfRange(i64),
    OffsetOutOfRange(i64),
    VerticalOffsetOutOfRange(i64),
    InvalidLocation(String),
}
impl fmt::Display for PreferencesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FontSizeOutOfRange(_) => f.write_str("Font size must be between 6 and 24 pt."),
            Self::Format(e) => write!(f, "Invalid clock format: {e}"),
            Self::InvalidMonitors(_) => f.write_str("Unrecognized display selection."),
            Self::InvalidTheme(_) => f.write_str("Unrecognized theme."),
            Self::InvalidAlignment(_) => f.write_str("Unrecognized text alignment."),
            Self::InvalidFontFamily => f.write_str("Invalid font family name."),
            Self::InvalidClickPath => f.write_str("Invalid program path."),
            Self::ExtraWidthOutOfRange(_) => {
                f.write_str("Extra width must be between 0 and 200 px.")
            }
            Self::OffsetOutOfRange(_) => {
                f.write_str("Horizontal offset must be between -200 and 200 px.")
            }
            Self::VerticalOffsetOutOfRange(_) => {
                f.write_str("Vertical offset must be between -200 and 200 px.")
            }
            Self::InvalidLocation(_) => f.write_str("Unrecognized clock location."),
        }
    }
}
impl std::error::Error for PreferencesError {}
/// Fields are private so runtime consumers cannot bypass validation.
#[derive(Clone, Debug)]
pub struct ValidatedPreferences {
    draft: Preferences,
    compiled: CompiledFormat,
}
/// A launch path as typed or pasted: trimmed, and without the quotes that
/// Explorer's "Copy as path" puts around it.
pub fn unquoted_path(path: &str) -> &str {
    let path = path.trim();
    path.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .map_or(path, str::trim)
}
impl Preferences {
    pub fn validate(mut self) -> Result<ValidatedPreferences, PreferencesError> {
        if !(6..=24).contains(&self.font_size_pt) {
            return Err(PreferencesError::FontSizeOutOfRange(i64::from(
                self.font_size_pt,
            )));
        }
        if self.extra_width_dip > EXTRA_WIDTH_MAX {
            return Err(PreferencesError::ExtraWidthOutOfRange(i64::from(
                self.extra_width_dip,
            )));
        }
        if self.x_offset_dip < -X_OFFSET_MAX || self.x_offset_dip > X_OFFSET_MAX {
            return Err(PreferencesError::OffsetOutOfRange(i64::from(
                self.x_offset_dip,
            )));
        }
        if self.y_offset_dip < -Y_OFFSET_MAX || self.y_offset_dip > Y_OFFSET_MAX {
            return Err(PreferencesError::VerticalOffsetOutOfRange(i64::from(
                self.y_offset_dip,
            )));
        }
        let compiled = CompiledFormat::parse(&self.format).map_err(PreferencesError::Format)?;
        self.format = self.format.replace("\r\n", "\n");
        // Structural check only: existence on the machine is the settings layer's job.
        if let Some(family) = self.font_family.take() {
            let family = family.trim().to_owned();
            if family.is_empty() {
                self.font_family = None;
            } else if family.chars().count() > 128 || family.chars().any(char::is_control) {
                return Err(PreferencesError::InvalidFontFamily);
            } else {
                self.font_family = Some(family);
            }
        }
        // A blank path means the calendar action, like an empty font family.
        self.click_action = match std::mem::replace(&mut self.click_action, ClickAction::Calendar) {
            ClickAction::Launch(path) => {
                let path = unquoted_path(&path);
                if path.is_empty() {
                    ClickAction::Calendar
                } else if path.chars().count() > 1024 || path.chars().any(char::is_control) {
                    return Err(PreferencesError::InvalidClickPath);
                } else {
                    ClickAction::Launch(path.to_owned())
                }
            }
            other => other,
        };
        Ok(ValidatedPreferences {
            draft: self,
            compiled,
        })
    }
}
impl ValidatedPreferences {
    pub fn draft(&self) -> Preferences {
        self.draft.clone()
    }
    pub fn format(&self) -> &CompiledFormat {
        &self.compiled
    }
    pub fn format_source(&self) -> &str {
        &self.draft.format
    }
    pub fn monitors(&self) -> Monitors {
        self.draft.monitors
    }
    pub fn font_size_pt(&self) -> u8 {
        self.draft.font_size_pt
    }
    pub fn update_check_enabled(&self) -> bool {
        self.draft.update_check_enabled
    }
    pub fn theme(&self) -> Theme {
        self.draft.theme
    }
    pub fn font_color(&self) -> Option<FontColor> {
        self.draft.font_color
    }
    pub fn text_style(&self) -> TextStyle {
        self.draft.text_style
    }
    pub fn font_family(&self) -> Option<&str> {
        self.draft.font_family.as_deref()
    }
    pub fn click_action(&self) -> &ClickAction {
        &self.draft.click_action
    }
    pub fn cover_notifications(&self) -> bool {
        self.draft.cover_notifications
    }
    pub fn extra_width_dip(&self) -> u16 {
        self.draft.extra_width_dip
    }
    pub fn x_offset_dip(&self) -> i16 {
        self.draft.x_offset_dip
    }
    pub fn clock_on_left(&self) -> bool {
        self.draft.clock_on_left
    }
    pub fn cover_windows_clock(&self) -> bool {
        self.draft.cover_windows_clock
    }
    pub fn second_clock(&self) -> bool {
        self.draft.second_clock
    }
    pub fn location(&self) -> ClockLocation {
        self.draft.location
    }
    pub fn y_offset_dip(&self) -> i16 {
        self.draft.y_offset_dip
    }
    pub fn pin_to_desktop(&self) -> bool {
        self.draft.pin_to_desktop
    }
}
impl std::str::FromStr for Monitors {
    type Err = PreferencesError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "primary" => Ok(Self::Primary),
            "all" => Ok(Self::All),
            _ => Err(PreferencesError::InvalidMonitors(value.into())),
        }
    }
}
impl std::str::FromStr for TextAlignment {
    type Err = PreferencesError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "left" => Ok(Self::Left),
            "center" => Ok(Self::Center),
            "right" => Ok(Self::Right),
            _ => Err(PreferencesError::InvalidAlignment(value.into())),
        }
    }
}
impl std::str::FromStr for ClockLocation {
    type Err = PreferencesError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "taskbar" => Ok(Self::Taskbar),
            "top" => Ok(Self::ScreenTop),
            "bottom" => Ok(Self::ScreenBottom),
            _ => Err(PreferencesError::InvalidLocation(value.into())),
        }
    }
}
impl std::str::FromStr for Theme {
    type Err = PreferencesError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "system" => Ok(Self::System),
            "light" => Ok(Self::Light),
            "dark" => Ok(Self::Dark),
            "taskbar" => Ok(Self::TaskbarMatch),
            _ => Err(PreferencesError::InvalidTheme(value.into())),
        }
    }
}

impl PartialEq for ValidatedPreferences {
    fn eq(&self, other: &Self) -> bool {
        self.draft == other.draft
    }
}
impl Eq for ValidatedPreferences {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;
    #[test]
    fn placement_options_default_off_and_are_bounded() {
        let p = Preferences::default().validate().unwrap();
        assert!(!p.second_clock());
        assert_eq!(p.location(), ClockLocation::Taskbar);
        assert_eq!(p.y_offset_dip(), 0);
        assert!(!p.pin_to_desktop());
        for y_offset_dip in [-Y_OFFSET_MAX - 1, Y_OFFSET_MAX + 1] {
            assert_eq!(
                Preferences {
                    y_offset_dip,
                    ..Preferences::default()
                }
                .validate()
                .unwrap_err(),
                PreferencesError::VerticalOffsetOutOfRange(i64::from(y_offset_dip))
            );
        }
        assert_eq!("top".parse::<ClockLocation>(), Ok(ClockLocation::ScreenTop));
        assert!("left".parse::<ClockLocation>().is_err());
    }
    #[test]
    fn a_launch_path_loses_the_quotes_copy_as_path_adds() {
        assert_eq!(unquoted_path(r#" "C:\Apps\a b.exe" "#), r"C:\Apps\a b.exe");
        assert_eq!(unquoted_path(r#""unbalanced"#), r#""unbalanced"#);
        assert_eq!(unquoted_path(r#""""#), "");
    }
    #[test]
    fn defaults_and_bounds() {
        let p = Preferences::default().validate().unwrap();
        assert_eq!(p.font_size_pt(), 9);
        assert_eq!(p.monitors(), Monitors::Primary);
        assert_eq!(p.theme(), Theme::System);
        for size in [0, 5, 25, 255] {
            assert_eq!(
                Preferences {
                    font_size_pt: size,
                    ..Preferences::default()
                }
                .validate()
                .unwrap_err(),
                PreferencesError::FontSizeOutOfRange(i64::from(size))
            );
        }
        for size in [6, 24] {
            assert!(
                Preferences {
                    font_size_pt: size,
                    ..Preferences::default()
                }
                .validate()
                .is_ok()
            );
        }
        assert_eq!(p.extra_width_dip(), 0);
        assert_eq!(p.x_offset_dip(), 0);
        assert!(!p.clock_on_left());
        assert!(!p.cover_windows_clock());
        assert!(
            Preferences {
                extra_width_dip: EXTRA_WIDTH_MAX,
                x_offset_dip: -X_OFFSET_MAX,
                ..Preferences::default()
            }
            .validate()
            .is_ok()
        );
        assert_eq!(
            Preferences {
                extra_width_dip: EXTRA_WIDTH_MAX + 1,
                ..Preferences::default()
            }
            .validate()
            .unwrap_err(),
            PreferencesError::ExtraWidthOutOfRange(i64::from(EXTRA_WIDTH_MAX + 1))
        );
        assert_eq!(
            Preferences {
                x_offset_dip: X_OFFSET_MAX + 1,
                ..Preferences::default()
            }
            .validate()
            .unwrap_err(),
            PreferencesError::OffsetOutOfRange(i64::from(X_OFFSET_MAX + 1))
        );
    }
    #[test]
    fn formats_and_enums() {
        assert!(matches!(
            Preferences {
                format: "%n".into(),
                ..Preferences::default()
            }
            .validate(),
            Err(PreferencesError::Format(_))
        ));
        let p = Preferences {
            format: "%H\r\n%M".into(),
            ..Preferences::default()
        }
        .validate()
        .unwrap();
        assert_eq!(p.format_source(), "%H\n%M");
        assert_eq!(
            Theme::from_str("unknown"),
            Err(PreferencesError::InvalidTheme("unknown".into()))
        );
        assert_eq!(Theme::from_str("taskbar"), Ok(Theme::TaskbarMatch));
        assert_eq!(TextAlignment::from_str("right"), Ok(TextAlignment::Right));
        assert_eq!(
            TextAlignment::from_str("justify"),
            Err(PreferencesError::InvalidAlignment("justify".into()))
        );
        assert_eq!(
            Monitors::from_str("secondary"),
            Err(PreferencesError::InvalidMonitors("secondary".into()))
        );
    }
}
