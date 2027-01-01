//! Platform-independent value contracts. No native handles or filesystem policy.
#![forbid(unsafe_code)]

pub mod calendar;
pub mod datetime;
pub mod design;
pub mod error;
pub mod format;
pub use format::{CompiledFormat, FormatError, FormatErrorKind};
pub mod model;
pub use error::GeometryError;
pub use model::*;
pub mod names;
pub use names::{DateName, DateNames, Names};

pub mod preferences;
pub mod questions;
pub mod template;
pub mod theme;
pub use preferences::{
    BuiltInTheme, CLOCK_THEME, CalendarOptions, CalendarSpacing, CalendarTheme, CalendarView,
    ClickAction, ClockLocation, EXTRA_WIDTH_MAX, FontColor, Monitors, Preferences,
    PreferencesError, THEME_FILE_NAME_MAX, TOOLTIP_FORMAT, TextAlignment, TextStyle, ThemeFileName,
    ValidatedPreferences, X_OFFSET_MAX, Y_OFFSET_MAX, is_clock_theme,
};

pub mod schedule;
pub mod state;
pub use schedule::next_delay;
pub use state::{State, reduce};
