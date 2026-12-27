//! Calendar themes: the built-in ones, the user's files in the `themes` folder
//! beside the preferences, and what the pop-up and Settings make of a choice.
//!
//! Theme files are untrusted. Each is one bounded JSON object with a fixed set of
//! fields; it can name colors, an installed font family and a corner radius, and
//! nothing else. Only regular files directly in the folder are read, never a link
//! or other reparse point. The file format is documented in
//! `docs/calendar-themes.md`.
//!
//! Nothing here watches the folder or caches between openings, and with *Follow
//! the clock* nothing here reads anything.
use super::CalendarColors;
use crate::theme::{Rgb, SystemAppearance, contrast_ratio};
use clock_core::{BuiltInTheme, CalendarTheme, Theme, ThemeFileName};
use serde::{Deserialize, Deserializer};
use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::Path,
    sync::Arc,
};

/// The version of the file format this app reads.
pub const FORMAT_VERSION: u64 = 1;
/// The largest theme file that is read.
pub const MAX_BYTES: u64 = 8 * 1024;
/// How many theme files Settings lists, the first by file name.
pub const MAX_FILES: usize = 50;
/// How many folder entries are looked at, whatever they are.
const MAX_ENTRIES: usize = 500;
/// Longest theme `name`, in characters.
pub const NAME_MAX: usize = 48;
/// Longest `font`, in characters.
pub const FONT_MAX: usize = 128;
/// Largest `corner_radius`, in 96-DPI pixels.
pub const CORNER_RADIUS_MAX: u8 = 12;
/// Below this ratio text is called hard to read (WCAG AA for normal text).
pub const READABLE: f64 = 4.5;

/// What a theme says about color. The rest the pop-up needs is derived from
/// these by [`ThemeColors::calendar_colors`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ThemeColors {
    pub background: Rgb,
    pub text: Rgb,
    pub muted_text: Rgb,
    pub week_numbers: Rgb,
    pub today: Rgb,
    pub selected: Rgb,
    pub border: Rgb,
}

/// `amount` percent of the way from `from` to `to`.
fn mix(from: Rgb, to: Rgb, amount: u16) -> Rgb {
    let channel = |a: u8, b: u8| {
        let mixed = u16::from(a) * (100 - amount) + u16::from(b) * amount;
        u8::try_from((mixed + 50) / 100).unwrap_or(u8::MAX)
    };
    Rgb::new(
        channel(from.r, to.r),
        channel(from.g, to.g),
        channel(from.b, to.b),
    )
}

impl ThemeColors {
    /// The only place where colors a theme does not state are made.
    ///
    /// * Text on the selected day is the theme's text or background color,
    ///   whichever reads better on `selected`; if neither is readable there, black
    ///   or white, one of which always is.
    /// * The fill under the pointer is the background moved a little towards the
    ///   text, as long as text that was readable stays readable on it. Otherwise it
    ///   is the background, and the pop-up draws an outline instead.
    pub fn calendar_colors(&self) -> CalendarColors {
        let best = |surface: Rgb, candidates: [Rgb; 2]| {
            candidates
                .into_iter()
                .max_by(|a, b| contrast_ratio(surface, *a).total_cmp(&contrast_ratio(surface, *b)))
                .unwrap_or(candidates[0])
        };
        let own = best(self.selected, [self.text, self.background]);
        let selected_text = if contrast_ratio(self.selected, own) >= READABLE {
            own
        } else {
            best(self.selected, [Rgb::new(0, 0, 0), Rgb::new(255, 255, 255)])
        };
        let keeps_text_readable = |fill: Rgb| {
            [self.text, self.muted_text, self.today]
                .into_iter()
                .all(|color| {
                    contrast_ratio(self.background, color) < READABLE
                        || contrast_ratio(fill, color) >= READABLE
                })
        };
        let hover = [8, 4]
            .into_iter()
            .map(|amount| mix(self.background, self.text, amount))
            .find(|fill| keeps_text_readable(*fill))
            .unwrap_or(self.background);
        CalendarColors {
            background: self.background,
            text: self.text,
            muted_text: self.muted_text,
            week_numbers: self.week_numbers,
            today: self.today,
            selected: self.selected,
            selected_text,
            border: self.border,
            hover,
        }
    }

    /// The kinds of text that are hard to read on the background, in words.
    /// Text on the selected day is derived and always readable; button text is
    /// the normal text.
    pub fn hard_to_read(&self) -> Vec<&'static str> {
        [
            (self.text, "text"),
            (self.muted_text, "muted text"),
            (self.week_numbers, "week numbers"),
            (self.today, "today"),
        ]
        .into_iter()
        .filter(|(color, _)| contrast_ratio(self.background, *color) < READABLE)
        .map(|(_, what)| what)
        .collect()
    }
}

/// The colors of a built-in theme.
pub const fn built_in(theme: BuiltInTheme) -> ThemeColors {
    const fn rgb(value: u32) -> Rgb {
        let [_, r, g, b] = value.to_be_bytes();
        Rgb::new(r, g, b)
    }
    match theme {
        BuiltInTheme::Harbor => ThemeColors {
            background: rgb(0x14213D),
            text: rgb(0xF1F5F9),
            muted_text: rgb(0xA5B4CB),
            week_numbers: rgb(0x7DD3C0),
            today: rgb(0xFFB454),
            selected: rgb(0x34558A),
            border: rgb(0x3A4A6B),
        },
        BuiltInTheme::Paper => ThemeColors {
            background: rgb(0xFAF6EE),
            text: rgb(0x2B2620),
            muted_text: rgb(0x6B6257),
            week_numbers: rgb(0x2F5D62),
            today: rgb(0xA63A1E),
            selected: rgb(0xE8D5A8),
            border: rgb(0xD8CFBF),
        },
        BuiltInTheme::Forest => ThemeColors {
            background: rgb(0x14261C),
            text: rgb(0xEAF4EC),
            muted_text: rgb(0x9DB8A5),
            week_numbers: rgb(0xB9D98B),
            today: rgb(0xF2C14E),
            selected: rgb(0x2F5D43),
            border: rgb(0x365443),
        },
        BuiltInTheme::Plum => ThemeColors {
            background: rgb(0x231A2E),
            text: rgb(0xF4EEF8),
            muted_text: rgb(0xB5A6C4),
            week_numbers: rgb(0xD9A7E0),
            today: rgb(0xFF9E9E),
            selected: rgb(0x563A70),
            border: rgb(0x4A3A5C),
        },
    }
}

/// A theme file that was read and is valid.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ThemeDocument {
    pub name: String,
    pub colors: ThemeColors,
    pub font: Option<String>,
    pub corner_radius: Option<u8>,
}

/// Why a theme file cannot be used. The words never repeat anything from the file
/// or its name, so they can go into the log and the diagnostics report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThemeError {
    Missing,
    Unreadable(io::ErrorKind),
    /// A link, another reparse point, a folder or a device.
    NotAFile,
    /// A file name that is not allowed; only found while listing the folder.
    FileName,
    TooLarge,
    NotJson,
    /// A missing, unknown or repeated field, or a value of the wrong type.
    Fields,
    Version,
    Name,
    Color(&'static str),
    Font,
    CornerRadius,
}
impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("the file is missing"),
            Self::Unreadable(kind) => write!(f, "the file cannot be read ({kind:?})"),
            Self::NotAFile => f.write_str("it is a link or not a file"),
            Self::FileName => f.write_str("the file name is not allowed"),
            Self::TooLarge => f.write_str("the file is larger than 8 KB"),
            Self::NotJson => f.write_str("it is not valid JSON"),
            Self::Fields => f.write_str(
                "a field is missing, unknown or repeated, or has the wrong kind of value",
            ),
            Self::Version => f.write_str("its version is not supported"),
            Self::Name => f.write_str("the name must be 1 to 48 characters"),
            Self::Color(field) => write!(f, "{field} is not a color like #1A2B3C"),
            Self::Font => f.write_str("the font must be a family name of 1 to 128 characters"),
            Self::CornerRadius => f.write_str("corner_radius must be 0 to 12"),
        }
    }
}

/// A field that may be left out but, when written, must have a value.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

/// Read first, so that a newer file is called that rather than "unknown field".
#[derive(Deserialize)]
struct VersionOnly {
    version: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    #[serde(rename = "version")]
    _version: u64,
    name: String,
    background: String,
    text: String,
    muted_text: String,
    week_numbers: String,
    today: String,
    selected: String,
    border: String,
    #[serde(default, deserialize_with = "present")]
    font: Option<String>,
    #[serde(default, deserialize_with = "present")]
    corner_radius: Option<u64>,
}

fn color(value: &str, field: &'static str) -> Result<Rgb, ThemeError> {
    value
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .map(|value| {
            let [_, r, g, b] = value.to_be_bytes();
            Rgb::new(r, g, b)
        })
        .ok_or(ThemeError::Color(field))
}

fn plain_name(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value == value.trim()
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

/// Check the contents of one theme file.
pub fn parse(bytes: &[u8]) -> Result<ThemeDocument, ThemeError> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ThemeError::TooLarge);
    }
    // Notepad can save UTF-8 with a byte order mark.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let reason = |error: serde_json::Error| {
        if error.is_data() {
            ThemeError::Fields
        } else {
            ThemeError::NotJson
        }
    };
    let VersionOnly { version } = serde_json::from_slice(bytes).map_err(reason)?;
    if version != FORMAT_VERSION {
        return Err(ThemeError::Version);
    }
    let fields: Fields = serde_json::from_slice(bytes).map_err(reason)?;
    if !plain_name(&fields.name, NAME_MAX) {
        return Err(ThemeError::Name);
    }
    let colors = ThemeColors {
        background: color(&fields.background, "background")?,
        text: color(&fields.text, "text")?,
        muted_text: color(&fields.muted_text, "muted_text")?,
        week_numbers: color(&fields.week_numbers, "week_numbers")?,
        today: color(&fields.today, "today")?,
        selected: color(&fields.selected, "selected")?,
        border: color(&fields.border, "border")?,
    };
    if fields
        .font
        .as_deref()
        .is_some_and(|font| !plain_name(font, FONT_MAX))
    {
        return Err(ThemeError::Font);
    }
    let corner_radius = fields
        .corner_radius
        .map(|radius| {
            u8::try_from(radius)
                .ok()
                .filter(|radius| *radius <= CORNER_RADIUS_MAX)
                .ok_or(ThemeError::CornerRadius)
        })
        .transpose()?;
    Ok(ThemeDocument {
        name: fields.name,
        colors,
        font: fields.font,
        corner_radius,
    })
}

fn io_reason(error: &io::Error) -> ThemeError {
    if error.kind() == io::ErrorKind::NotFound {
        ThemeError::Missing
    } else {
        ThemeError::Unreadable(error.kind())
    }
}

/// Whether the entry is itself a link or another reparse point.
fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & crate::bindings::FILE_ATTRIBUTE_REPARSE_POINT as u32 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// The folder itself must be a real folder, not a link to one elsewhere.
pub fn check_folder(folder: &Path) -> Result<(), ThemeError> {
    let metadata = fs::symlink_metadata(folder).map_err(|error| io_reason(&error))?;
    if is_link(&metadata) || !metadata.is_dir() {
        return Err(ThemeError::NotAFile);
    }
    Ok(())
}

/// Open the entry itself: a link is opened as the link and then refused.
fn open_no_follow(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(crate::bindings::FILE_FLAG_OPEN_REPARSE_POINT as u32);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Non-blocking, so that a pipe cannot hold the calendar up.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    options.open(path)
}

fn read_file(path: &Path) -> Result<ThemeDocument, ThemeError> {
    // Looked at before opening, so that what is plainly wrong gets a plain reason.
    let entry = fs::symlink_metadata(path).map_err(|error| io_reason(&error))?;
    if is_link(&entry) || !entry.is_file() {
        return Err(ThemeError::NotAFile);
    }
    let file = open_no_follow(path).map_err(|error| io_reason(&error))?;
    // And again on what was actually opened, which is what gets read.
    let metadata = file.metadata().map_err(|error| io_reason(&error))?;
    if is_link(&metadata) || !metadata.is_file() {
        return Err(ThemeError::NotAFile);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| io_reason(&error))?;
    parse(&bytes)
}

/// Read one theme file of `folder`.
pub fn load(folder: &Path, name: &ThemeFileName) -> Result<ThemeDocument, ThemeError> {
    check_folder(folder)?;
    // A `ThemeFileName` is one component, so this stays inside the folder.
    read_file(&folder.join(name.as_str()))
}

/// The `themes` folder beside the preferences.
#[cfg(windows)]
pub fn folder() -> io::Result<std::path::PathBuf> {
    Ok(crate::preferences_store::app_data_dir()?.join("themes"))
}

/// What Settings found in the folder.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Scan {
    /// Sorted by file name.
    pub themes: Vec<(ThemeFileName, ThemeDocument)>,
    /// Files that end in `.json` but cannot be used, sorted by file name.
    pub broken: Vec<(String, ThemeError)>,
    /// There were more files than are listed.
    pub more: bool,
}

/// Read the theme files of `folder`. A missing folder is an empty one.
pub fn scan(folder: &Path) -> Scan {
    let mut scan = Scan::default();
    if check_folder(folder).is_err() {
        return scan;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return scan;
    };
    let mut names = Vec::new();
    for (index, entry) in entries.enumerate() {
        if index == MAX_ENTRIES {
            scan.more = true;
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.to_ascii_lowercase().ends_with(".json") {
            names.push(name);
        }
    }
    names.sort();
    scan.more |= names.len() > MAX_FILES;
    for name in names.into_iter().take(MAX_FILES) {
        match ThemeFileName::new(&name) {
            Some(file) => match read_file(&folder.join(file.as_str())) {
                Ok(theme) => scan.themes.push((file, theme)),
                Err(error) => scan.broken.push((name, error)),
            },
            None => scan.broken.push((name, ThemeError::FileName)),
        }
    }
    scan
}

/// What the pop-up is drawn with.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarStyle {
    pub colors: CalendarColors,
    /// `None` uses the font the calendar uses without a theme. A family that is
    /// not installed is drawn in the system font.
    pub font: Option<Arc<str>>,
    /// In 96-DPI pixels; `None` keeps the usual corners.
    pub corner_radius: Option<u8>,
}
impl From<CalendarColors> for CalendarStyle {
    fn from(colors: CalendarColors) -> Self {
        Self {
            colors,
            font: None,
            corner_radius: None,
        }
    }
}

/// The theme of one open calendar. Make a new one for every opening: a theme file
/// is read at most once by each, and again only when another choice is applied.
#[derive(Debug, Default)]
pub struct OpeningTheme {
    loaded: Option<(CalendarTheme, Option<CalendarStyle>)>,
}
impl OpeningTheme {
    /// The style for `choice`. High contrast always wins, and then nothing is
    /// read; so does *Follow the clock*. A theme that cannot be read is logged
    /// without its name and the calendar follows the clock.
    pub fn style(
        &mut self,
        choice: &CalendarTheme,
        preference: Theme,
        system: SystemAppearance,
        sample: Option<(Rgb, Rgb)>,
        load: impl FnOnce(&ThemeFileName) -> Result<ThemeDocument, ThemeError>,
        log: impl FnOnce(&str),
    ) -> CalendarStyle {
        let clock = || CalendarColors::for_clock(preference, system, sample).into();
        if matches!(system, SystemAppearance::HighContrast { .. }) {
            return clock();
        }
        if let CalendarTheme::FollowClock = choice {
            return clock();
        }
        if self.loaded.as_ref().is_none_or(|(of, _)| of != choice) {
            let style = match choice {
                CalendarTheme::FollowClock => None,
                CalendarTheme::BuiltIn(theme) => Some(built_in(*theme).calendar_colors().into()),
                CalendarTheme::File(name) => match load(name) {
                    Ok(theme) => Some(CalendarStyle {
                        colors: theme.colors.calendar_colors(),
                        font: theme.font.map(Into::into),
                        corner_radius: theme.corner_radius,
                    }),
                    Err(error) => {
                        log(&fallback_message(error));
                        None
                    }
                },
            };
            self.loaded = Some((choice.clone(), style));
        }
        self.loaded
            .as_ref()
            .and_then(|(_, style)| style.clone())
            .unwrap_or_else(clock)
    }
}

/// The log line for a theme that could not be used: no file name, path or content.
pub fn fallback_message(error: ThemeError) -> String {
    format!("calendar theme not used, following the clock: {error}")
}

pub const FOLLOW_LABEL: &str = "Follow the clock";

/// The entries of Settings' theme list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Menu {
    pub entries: Vec<(String, CalendarTheme)>,
    pub selected: usize,
}

/// The list for `chosen`. Without a `scan` the folder has not been read, so only
/// the choices that need no file are listed, and the chosen file by its name.
pub fn menu(scan: Option<&Scan>, chosen: &CalendarTheme) -> Menu {
    let mut entries = vec![(FOLLOW_LABEL.to_owned(), CalendarTheme::FollowClock)];
    entries.extend(
        BuiltInTheme::ALL.map(|theme| (theme.name().to_owned(), CalendarTheme::BuiltIn(theme))),
    );
    if let Some(scan) = scan {
        let fixed: Vec<String> = entries
            .iter()
            .map(|(name, _)| name.to_lowercase())
            .collect();
        for (file, theme) in &scan.themes {
            let name = theme.name.to_lowercase();
            let shared = fixed.contains(&name)
                || scan
                    .themes
                    .iter()
                    .any(|(other, o)| other != file && o.name.to_lowercase() == name);
            let label = if shared {
                format!("{} ({})", theme.name, file.as_str())
            } else {
                theme.name.clone()
            };
            entries.push((label, CalendarTheme::File(file.clone())));
        }
    }
    if let CalendarTheme::File(file) = chosen
        && !entries.iter().any(|(_, choice)| choice == chosen)
    {
        let label = if scan.is_some() {
            format!("{} (cannot be used)", file.as_str())
        } else {
            file.as_str().to_owned()
        };
        entries.push((label, chosen.clone()));
    }
    let selected = entries
        .iter()
        .position(|(_, choice)| choice == chosen)
        .unwrap_or(0);
    Menu { entries, selected }
}

/// What Settings says below the list: the problem with the chosen theme, a
/// warning about it, a file that could not be listed, or else what always holds.
/// The last element says whether it is a problem or warning worth announcing.
pub fn notice(
    scan: Option<&Scan>,
    chosen: &CalendarTheme,
    font_exists: impl FnOnce(&str) -> bool,
) -> (String, bool) {
    if let CalendarTheme::File(file) = chosen
        && let Some(scan) = scan
    {
        match scan.themes.iter().find(|(name, _)| name == file) {
            Some((_, theme)) => {
                let hard = theme.colors.hard_to_read();
                if !hard.is_empty() {
                    return (
                        format!("Hard to read on its background: {}.", hard.join(", ")),
                        true,
                    );
                }
                if theme.font.as_deref().is_some_and(|font| !font_exists(font)) {
                    return (
                        "The theme's font is not installed; the system font is used.".to_owned(),
                        true,
                    );
                }
            }
            None => {
                let why = scan
                    .broken
                    .iter()
                    .find(|(name, _)| name == file.as_str())
                    .map_or(ThemeError::Missing, |(_, error)| *error);
                return (
                    format!("This theme cannot be used: {why}. The calendar follows the clock."),
                    true,
                );
            }
        }
    }
    if let CalendarTheme::BuiltIn(theme) = chosen {
        let hard = built_in(*theme).hard_to_read();
        if !hard.is_empty() {
            return (
                format!("Hard to read on its background: {}.", hard.join(", ")),
                true,
            );
        }
    }
    if let Some(scan) = scan {
        if let Some((name, error)) = scan.broken.first() {
            let others = match scan.broken.len() - 1 {
                0 => String::new(),
                1 => " (1 more file cannot be used.)".to_owned(),
                count => format!(" ({count} more files cannot be used.)"),
            };
            return (format!("{name} cannot be used: {error}.{others}"), true);
        }
        if scan.more {
            return (
                format!("Only the first {MAX_FILES} theme files are listed."),
                true,
            );
        }
    }
    (
        "Windows high contrast always replaces the theme.".to_owned(),
        false,
    )
}

#[cfg(test)]
mod tests;
