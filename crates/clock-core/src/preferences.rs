//! Editable Settings drafts and immutable, validated runtime preferences.
use crate::{CompiledFormat, FormatError, Names};
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Monitors {
    Primary,
    All,
}
/// The clock theme that saved settings and version 1 links are written with: the
/// clock always matches the taskbar.
pub const CLOCK_THEME: &str = "taskbar";

/// Whether a saved or linked clock theme can be read. Older versions offered a
/// choice; each of its names now means [`CLOCK_THEME`].
pub fn is_clock_theme(name: &str) -> bool {
    matches!(name, "system" | "light" | "dark" | CLOCK_THEME)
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
/// The colors that ship with the app for the ElevenClock calendar.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BuiltInTheme {
    Harbor,
    Paper,
    Forest,
    Plum,
}
impl BuiltInTheme {
    pub const ALL: [Self; 4] = [Self::Harbor, Self::Paper, Self::Forest, Self::Plum];

    /// The name stored in preferences.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Harbor => "harbor",
            Self::Paper => "paper",
            Self::Forest => "forest",
            Self::Plum => "plum",
        }
    }

    /// The name shown to the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Harbor => "Harbor",
            Self::Paper => "Paper",
            Self::Forest => "Forest",
            Self::Plum => "Plum",
        }
    }
}

/// Longest theme file name, extension included, in characters.
pub const THEME_FILE_NAME_MAX: usize = 64;

/// The name of one `.json` file directly inside the themes folder. It can only be
/// made from a name that cannot mean anything else to Windows: no separators,
/// drive letters, alternate streams, `..` or device names.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ThemeFileName(String);
impl ThemeFileName {
    pub fn new(name: &str) -> Option<Self> {
        let stem_length = name.len().checked_sub(".json".len())?;
        let json = name
            .get(stem_length..)
            .is_some_and(|end| end.eq_ignore_ascii_case(".json"));
        let plain = |c: char| !c.is_control() && !r#"/\:*?"<>|"#.contains(c);
        (json
            && stem_length > 0
            && name.chars().count() <= THEME_FILE_NAME_MAX
            && !name.starts_with('.')
            && name.chars().all(plain)
            && !is_device_name(name))
        .then(|| Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Windows treats these as devices in every folder, whatever follows a dot.
fn is_device_name(name: &str) -> bool {
    let first = name.split('.').next().unwrap_or_default();
    let first = first.trim_end_matches(' ').to_ascii_uppercase();
    matches!(
        first.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || first
        .strip_prefix("COM")
        .or_else(|| first.strip_prefix("LPT"))
        .is_some_and(|number| {
            let mut digits = number.chars();
            matches!(
                digits.next(),
                Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}')
            ) && digits.next().is_none()
        })
}

/// What the ElevenClock calendar looks like.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub enum CalendarTheme {
    /// Light or dark with the Windows mode. No theme file or folder is read.
    #[default]
    FollowWindows,
    BuiltIn(BuiltInTheme),
    /// A file in the themes folder beside the preferences.
    File(ThemeFileName),
}
impl CalendarTheme {
    const FILE_PREFIX: &str = "file:";

    /// Read a stored choice. `None` for anything that is not one.
    pub fn from_stored(stored: &str) -> Option<Self> {
        match stored.strip_prefix(Self::FILE_PREFIX) {
            Some(name) => ThemeFileName::new(name).map(Self::File),
            None => BuiltInTheme::ALL
                .into_iter()
                .find(|theme| theme.id() == stored)
                .map(Self::BuiltIn),
        }
    }

    /// What to store; nothing for the default.
    pub fn stored(&self) -> Option<String> {
        match self {
            Self::FollowWindows => None,
            Self::BuiltIn(theme) => Some(theme.id().to_owned()),
            Self::File(name) => Some(format!("{}{}", Self::FILE_PREFIX, name.as_str())),
        }
    }
}

/// The size of the ElevenClock calendar's cells, gaps and text.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum CalendarSpacing {
    /// Smaller cells and gaps.
    Compact,
    #[default]
    Comfortable,
    /// Bigger cells, gaps and text.
    Large,
}

impl CalendarSpacing {
    /// From the smallest up.
    pub const ALL: [Self; 3] = [Self::Compact, Self::Comfortable, Self::Large];

    /// The spacing that `stored` names; the default is never stored.
    pub fn from_stored(stored: &str) -> Option<Self> {
        match stored {
            "compact" => Some(Self::Compact),
            "large" => Some(Self::Large),
            _ => None,
        }
    }

    /// What to store; nothing for the default.
    pub const fn stored(self) -> Option<&'static str> {
        match self {
            Self::Compact => Some("compact"),
            Self::Comfortable => None,
            Self::Large => Some("large"),
        }
    }
}

/// Which days the ElevenClock calendar has on screen.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum CalendarView {
    /// The six weeks of one month.
    #[default]
    Month,
    /// Ten weeks in one grid, around the month of the selected day.
    Continuous,
    /// Ten rows under month headings: the selected day's month, the end of the
    /// one before and the start of the one after.
    Stacked,
    /// The previous, the selected day's and the next month beside each other.
    SideBySide,
}

impl CalendarView {
    /// In the order Settings lists them.
    pub const ALL: [Self; 4] = [
        Self::Month,
        Self::Continuous,
        Self::Stacked,
        Self::SideBySide,
    ];

    /// The view that `stored` names; the default is never stored.
    pub fn from_stored(stored: &str) -> Option<Self> {
        match stored {
            "continuous" => Some(Self::Continuous),
            "stacked" => Some(Self::Stacked),
            "side_by_side" => Some(Self::SideBySide),
            _ => None,
        }
    }

    /// What to store; nothing for the default.
    pub const fn stored(self) -> Option<&'static str> {
        match self {
            Self::Month => None,
            Self::Continuous => Some("continuous"),
            Self::Stacked => Some("stacked"),
            Self::SideBySide => Some("side_by_side"),
        }
    }

    /// Whether it is one of the two that show ten rows of weeks.
    pub const fn is_tall(self) -> bool {
        matches!(self, Self::Continuous | Self::Stacked)
    }
}

/// How the ElevenClock calendar is spaced, which of its parts it shows and which
/// view. The default is comfortable, with everything shown, one month.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct CalendarOptions {
    pub spacing: CalendarSpacing,
    /// Leave out the Today button.
    pub hide_today: bool,
    /// Leave out the selected day in the clock format and its Copy button.
    pub hide_selected_day: bool,
    /// Leave out the column of ISO week numbers and its dividing line.
    pub hide_week_numbers: bool,
    pub view: CalendarView,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Preferences {
    pub format: String,
    pub monitors: Monitors,
    pub font_size_pt: u8,
    pub update_check_enabled: bool,
    /// `None` uses the text color that goes with the background.
    pub font_color: Option<FontColor>,
    /// Fills the clock and its notification-area strip in place of the taskbar's
    /// color. `None` matches the taskbar.
    pub background_color: Option<FontColor>,
    pub text_style: TextStyle,
    /// `None` uses the system message font. Whether the family exists on the
    /// machine is checked by the Windows settings layer, not here.
    pub font_family: Option<String>,
    /// What clicking the overlay does. Structural checks only; whether the path
    /// exists is the shell's answer at click time.
    pub click_action: ClickAction,
    /// The colors of the ElevenClock calendar.
    pub calendar_theme: CalendarTheme,
    /// The spacing and parts of the ElevenClock calendar.
    pub calendar_options: CalendarOptions,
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
    /// Write day, month and AM/PM names as the Windows regional format does.
    /// Off, they are English.
    pub windows_date_names: bool,
    /// Show a tooltip while the pointer is over the clock.
    pub tooltip: bool,
    /// What the tooltip says, in the clock's format language. Kept while the
    /// tooltip is off.
    pub tooltip_format: String,
    /// The Windows key name of the zone for the parts between `%{` and `%}`.
    /// Whether this PC has that zone is not checked here.
    pub second_zone: Option<String>,
}

/// The longest key name Windows can hold.
const SECOND_ZONE_MAX: usize = 127;

/// The tooltip's format unless the user chose another: the full date.
pub const TOOLTIP_FORMAT: &str = "%A %-d %B %Y";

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
            update_check_enabled: false,
            cover_notifications: false,
            font_color: None,
            background_color: None,
            text_style: TextStyle::default(),
            font_family: None,
            click_action: ClickAction::default(),
            calendar_theme: CalendarTheme::default(),
            calendar_options: CalendarOptions::default(),
            extra_width_dip: 0,
            x_offset_dip: 0,
            clock_on_left: false,
            cover_windows_clock: false,
            second_clock: false,
            location: ClockLocation::default(),
            y_offset_dip: 0,
            pin_to_desktop: false,
            windows_date_names: false,
            tooltip: true,
            tooltip_format: TOOLTIP_FORMAT.into(),
            second_zone: None,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PreferencesError {
    FontSizeOutOfRange(i64),
    Format(FormatError),
    TooltipFormat(FormatError),
    InvalidSecondZone,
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
            Self::TooltipFormat(e) => write!(f, "Invalid tooltip format: {e}"),
            Self::InvalidSecondZone => f.write_str("Unrecognized second time zone."),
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
    /// Boxed to keep the reducer's events small.
    draft: Box<Preferences>,
    compiled: CompiledFormat,
    /// Boxed to keep the reducer's events small.
    tooltip: Box<CompiledFormat>,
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
        // Checked while off too, so that turning it on cannot fail.
        let tooltip = CompiledFormat::parse(&self.tooltip_format)
            .map_err(PreferencesError::TooltipFormat)?
            .into();
        self.tooltip_format = self.tooltip_format.replace("\r\n", "\n");
        if self.second_zone.as_ref().is_some_and(|zone| {
            zone.is_empty()
                || zone.chars().count() > SECOND_ZONE_MAX
                || zone.chars().any(char::is_control)
        }) {
            return Err(PreferencesError::InvalidSecondZone);
        }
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
            draft: Box::new(self),
            compiled,
            tooltip,
        })
    }
}
impl ValidatedPreferences {
    pub fn draft(&self) -> Preferences {
        (*self.draft).clone()
    }
    pub fn format(&self) -> &CompiledFormat {
        &self.compiled
    }
    /// The same preferences writing `names`. They are not part of the saved
    /// value: whoever runs the clock adds them, when
    /// [`Self::windows_date_names`] asks for them.
    pub fn with_names(mut self, names: Names) -> Self {
        self.compiled = self.compiled.with_names(names.clone());
        *self.tooltip = self.tooltip.as_ref().clone().with_names(names);
        self
    }
    pub fn windows_date_names(&self) -> bool {
        self.draft.windows_date_names
    }
    /// What the tooltip shows, with the clock's names; `None` while it is off.
    pub fn tooltip(&self) -> Option<&CompiledFormat> {
        self.draft.tooltip.then_some(&*self.tooltip)
    }
    pub fn tooltip_format_source(&self) -> &str {
        &self.draft.tooltip_format
    }
    /// The saved second zone, whether or not anything shows it.
    pub fn second_zone(&self) -> Option<&str> {
        self.draft.second_zone.as_deref()
    }
    /// The zone whose time the clock or its tooltip needs, if any.
    pub fn zone_in_use(&self) -> Option<&str> {
        let used = self.format().uses_second_zone()
            || self.tooltip().is_some_and(CompiledFormat::uses_second_zone);
        self.second_zone().filter(|_| used)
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
    pub fn font_color(&self) -> Option<FontColor> {
        self.draft.font_color
    }
    pub fn background_color(&self) -> Option<FontColor> {
        self.draft.background_color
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
    pub fn calendar_theme(&self) -> &CalendarTheme {
        &self.draft.calendar_theme
    }
    pub fn calendar_options(&self) -> CalendarOptions {
        self.draft.calendar_options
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
impl PartialEq for ValidatedPreferences {
    fn eq(&self, other: &Self) -> bool {
        self.draft == other.draft && self.compiled.names() == other.compiled.names()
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
    fn theme_file_names_cannot_become_anything_but_a_file_in_the_folder() {
        for name in [
            "ocean.json",
            "My theme (2).JSON",
            "a.b.json",
            "console.json",
            "com10.json",
            "h\u{e9}t.json",
        ] {
            assert!(ThemeFileName::new(name).is_some(), "{name}");
        }
        let long = format!("{}.json", "a".repeat(THEME_FILE_NAME_MAX - 5));
        assert!(ThemeFileName::new(&long).is_some());
        assert!(ThemeFileName::new(&format!("a{long}")).is_none());
        for name in [
            "",
            ".json",
            "ocean",
            "ocean.txt",
            "..json",
            "..\\x.json",
            "../x.json",
            "sub/x.json",
            r"sub\x.json",
            r"C:\x.json",
            "C:x.json",
            "x.json:stream",
            "x:y.json",
            ".hidden.json",
            "a\0.json",
            "a\n.json",
            "a?.json",
            "a*.json",
            "CON.json",
            "nul.json",
            "Aux .json",
            "com1.json",
            "LPT9.old.json",
            "COM\u{b9}.json",
            "conin$.json",
        ] {
            assert!(ThemeFileName::new(name).is_none(), "{name:?}");
        }
    }
    #[test]
    fn theme_choices_round_trip_and_nonsense_is_none() {
        assert_eq!(CalendarTheme::default().stored(), None);
        let mut choices: Vec<_> = BuiltInTheme::ALL.map(CalendarTheme::BuiltIn).into();
        choices.push(CalendarTheme::File(
            ThemeFileName::new("ocean.json").unwrap(),
        ));
        for choice in choices {
            let stored = choice.stored().unwrap();
            assert_eq!(CalendarTheme::from_stored(&stored), Some(choice));
        }
        for stored in [
            "",
            "Harbor",
            "unknown",
            "file:",
            r"file:..\x.json",
            "ocean.json",
        ] {
            assert_eq!(CalendarTheme::from_stored(stored), None, "{stored}");
        }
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
        for name in ["system", "light", "dark", CLOCK_THEME] {
            assert!(is_clock_theme(name), "{name}");
        }
        assert!(!is_clock_theme("unknown") && !is_clock_theme(""));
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
