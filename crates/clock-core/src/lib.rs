//! Platform-independent value contracts. No native handles or filesystem policy.
#![forbid(unsafe_code)]

pub mod calendar;
pub use calendar::{
    CalendarDay, CalendarMove, CalendarState, CalendarWeek, DAYS_PER_WEEK, GRID_WEEKS, IsoWeek,
    MAX_YEAR, MIN_YEAR, MonthGrid, WeekRule, YearMonth,
};

pub mod error;
pub mod format;
pub use format::{CompiledFormat, FormatError, FormatErrorKind};
pub mod model;
pub use error::GeometryError;
pub use model::*;

pub mod preferences;
pub mod template;
pub use preferences::{
    ClickAction, ClockLocation, EXTRA_WIDTH_MAX, FontColor, Monitors, Preferences,
    PreferencesError, TextAlignment, TextStyle, Theme, ValidatedPreferences, X_OFFSET_MAX,
    Y_OFFSET_MAX,
};

pub mod schedule;
pub mod state;
pub use schedule::next_delay;
pub use state::{State, reduce};
