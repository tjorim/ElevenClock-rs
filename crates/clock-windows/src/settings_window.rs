//! The self-drawn Settings window. The app opens it from
//! `settings_app`; the `settings_window` example in `clock-app` shows it alone.
//!
//! Portable: [`scene`] (where everything is), [`view`] (focus, pointer, keys and
//! the open list), [`paint`] (a list of drawing commands), [`theme`] and
//! [`session`] (the draft, through `settings_model`). Windows only: `native` (the
//! window, its child controls and the Direct2D drawing) and `provider` (UI
//! Automation). Every rule about a setting is in `settings_model`.
#[cfg(windows)]
mod native;
pub mod paint;
#[cfg(windows)]
mod provider;
pub mod scene;
pub mod session;
pub mod theme;
pub mod view;

#[cfg(windows)]
pub(crate) use native::window_monitor;
#[cfg(windows)]
pub use native::{
    SettingsWindow, copy_to_clipboard, open_in_windows, preview_taskbar, system_appearance,
};

#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
pub(crate) use native::{FRAMES, WAITS, main_window, scrolled};

use clock_core::TextAlignment;

pub const TITLE: &str = "ElevenClock-rs Settings";

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Page {
    /// A page of the program that contains the clock.
    Container(u8),
    Clock,
    Position,
    Calendar,
    General,
    Support,
    /// The guide of the program that contains the clock (`container::Guide`).
    Guide,
}
impl Page {
    /// The clock's own pages.
    pub const ALL: [Self; 5] = [
        Self::Clock,
        Self::Position,
        Self::Calendar,
        Self::General,
        Self::Support,
    ];
    pub const fn title(self) -> &'static str {
        match self {
            // Comes with the page.
            Self::Container(_) | Self::Guide => "",
            Self::Clock => "Clock",
            Self::Position => "Position",
            Self::Calendar => "Calendar",
            Self::General => "General",
            Self::Support => "Support",
        }
    }
    const fn icon(self) -> scene::Icon {
        match self {
            Self::Container(_) | Self::Guide => scene::Icon::Program,
            Self::Clock => scene::Icon::Clock,
            Self::Position => scene::Icon::Position,
            Self::Calendar => scene::Icon::Calendar,
            Self::General => scene::Icon::General,
            Self::Support => scene::Icon::Support,
        }
    }
}

/// Which widget. Stable across layouts, so focus survives a relayout.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Id {
    Nav(Page),
    Exit,
    Preview,
    /// The picture of the ElevenClock calendar in the preview.
    CalendarPreview,
    Banner,
    BannerWhatsNew,
    BannerDismiss,
    // Clock
    Format,
    FormatMessage,
    /// The zone of the parts between `%{` and `%}`.
    SecondZone,
    ZoneMessage,
    /// Day and month names follow the Windows regional format.
    WindowsNames,
    Tooltip,
    TooltipFormat,
    TooltipMessage,
    StartFrom,
    /// One of `FORMAT_PARTS`.
    Insert(u8),
    More,
    Font,
    Size,
    SizeUp,
    SizeDown,
    FontMessage,
    Bold,
    Italic,
    Align(TextAlignment),
    TextColor,
    TextColorSwitch,
    Background,
    BackgroundSwitch,
    ColorMessage,
    SaveName,
    Save,
    SavedList,
    Delete,
    Share,
    Website,
    Link,
    Review,
    IncludeCalendar,
    /// What the link in the field would change.
    LinkChanges,
    // Position
    Displays,
    OnLeft,
    SecondClock,
    CoverClock,
    CoverNotifications,
    Location,
    Pin,
    ExtraWidth,
    ExtraWidthMessage,
    Offset,
    OffsetMessage,
    VerticalOffset,
    VerticalOffsetMessage,
    // Calendar
    Click,
    Path,
    PathMessage,
    Browse,
    View,
    Spacing,
    Theme,
    ThemesFolder,
    ThemeMessage,
    WeekNumbers,
    TodayButton,
    SelectedDay,
    // General
    Startup,
    StartupInfo,
    Repair,
    StartupMessage,
    TemplateLinks,
    WhatsNew,
    AutoUpdate,
    // Support
    StatusInfo,
    Refresh,
    Restart,
    Report,
    Copy,
    Problem,
    LogFolder,
    UserGuide,
    CheckNow,
    Releases,
    SupportMessage,
    /// A row of a container's page.
    Container(u16),
    /// An entry of the list on a page of the containing program.
    Entry(u16),
    /// The field of a text row, and what is wrong with it.
    ContainerText(u16),
    ContainerMessage(u16),
    // The guide of the containing program
    /// How far along it is.
    GuideProgress,
    GuideStep,
    GuideTitle,
    GuideBack,
    /// Between the questions and the format itself.
    GuideWrite,
    /// One of the questions that make the format.
    Question(Question),
    GuideSeconds,
    /// A click on the clock opens the ElevenClock calendar.
    GuideCalendar,
    GuideStartup,
    /// The link with this place among the parts of the step.
    GuideLink(u8),
    /// Opens the guide again, on the General page.
    OpenGuide,
    // Below the pages
    Status,
    Reset,
    Ok,
    Cancel,
    Apply,
    Heading(u16),
    Card(u16),
    Label(u16),
}

/// What the guide asks about the clock, each with a list of answers.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Question {
    Time,
    Week,
    Weekday,
    Date,
}

/// The text styles of the window, in 96-DPI pixel sizes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Font {
    Body,
    Small,
    Heading,
    /// Of a page of the guide.
    Title,
    /// The format editor's.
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
