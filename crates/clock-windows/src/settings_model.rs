//! Settings drafts and the Apply / Cancel / Reset flow.
//!
//! The native window (`settings`) only reads and writes controls; every rule lives
//! here so it is covered by deterministic tests on any host:
//!
//! * the window edits a [`Draft`], never the active preferences;
//! * [`SettingsController::evaluate`] turns the draft into field messages (parser
//!   errors, font bounds, fit on the selected taskbars) and a live preview;
//! * [`SettingsController::apply`] persists first and only then hands back the
//!   validated value for the runtime, so a failed save changes nothing that is
//!   live and leaves the draft editable;
//! * cancel and close discard the draft, and reset only stages defaults.
//!
//! Fit is checked through [`LayoutCheck`] (implemented by the runtime with the
//! measured clock slots and DirectWrite), so the tests supply a fake layout.
use crate::{
    calendar::themes::READABLE,
    preferences_store::{PreferenceSession, PreferencesStore, StoreError},
    render::Overflow,
    theme::contrast_ratio,
    whats_new,
};
use clock_core::format::{month_abbreviation, weekday_abbreviation};
use clock_core::{
    CalendarOptions, CalendarTheme, ClickAction, ClockLocation, CompiledFormat, EXTRA_WIDTH_MAX,
    FontColor, FormatError, FormatErrorKind, Monitors, Preferences, PreferencesError,
    TextAlignment, TextStyle, ValidatedPreferences, X_OFFSET_MAX, Y_OFFSET_MAX, format::PRESETS,
};
use std::ops::Range;
use time::{Date, Month, OffsetDateTime, UtcOffset};

mod pages;
pub use pages::*;

pub const FONT_MIN: u8 = 6;
pub const FONT_MAX: u8 = 24;
const FONT_MESSAGE: &str = "Font size must be between 6 and 24 pt.";
const FONT_FAMILY_MESSAGE: &str = "Font family not found on this PC.";
const CLICK_PATH_MESSAGE: &str = "Enter the full path of a program or document.";
const EXTRA_WIDTH_MESSAGE: &str = "Extra width must be between 0 and 200 px.";
const OFFSET_MESSAGE: &str = "Horizontal offset must be between -200 and 200 px.";
const VERTICAL_OFFSET_MESSAGE: &str = "Vertical offset must be between -200 and 200 px.";

/// A whole number of pixels within `-max..=max`, as typed.
fn offset(text: &str, max: i16) -> Option<i16> {
    text.trim()
        .parse::<i64>()
        .ok()
        .and_then(|offset| i16::try_from(offset).ok())
        .filter(|offset| (-max..=max).contains(offset))
}

/// What the tokens mean, as shown beside the format editor. Every directive the
/// core accepts is listed (a test keeps the two in step).
pub const TOKEN_HELP: &str = "\
Time: %H hour (00 to 23)   %I hour (01 to 12)   %M minute   %S second   %p AM or PM\n\
Date: %d day   %j day of the year (001 to 366)   %m month   %b short month   %B month   %a short weekday   %A weekday\n\
Calendar year: %Y (2026)   %y (26)\n\
ISO week-year: %G (2026)   %g (26). This is the year the ISO week belongs to, so it \
differs from the calendar year around 1 January.\n\
ISO week and weekday: %V week (01 to 53)   %u weekday (Monday = 1 to Sunday = 7)\n\
No leading zero: add - after the % in %-d %-m %-j %-H %-I %-M %-S %-V\n\
%% shows a percent sign. Press Enter for another line. Text automatically shrinks to fit, down to 6 pt. Other \
text is shown as typed.";

/// The parts of a format offered as buttons, with the token each inserts.
pub const FORMAT_PARTS: [(&str, &str); 7] = [
    ("Hour", "%H"),
    ("Minute", "%M"),
    ("Weekday", "%a"),
    ("Day", "%d"),
    ("Month", "%b"),
    ("ISO week", "%V"),
    ("Year", "%Y"),
];

/// Every token, for the list behind "More…" (a test keeps it in step with the core).
pub const FORMAT_TOKENS: [(&str, &str); 20] = [
    ("%H", "Hour, 00 to 23"),
    ("%I", "Hour, 01 to 12"),
    ("%p", "AM or PM"),
    ("%M", "Minute"),
    ("%S", "Second"),
    ("%a", "Short weekday"),
    ("%A", "Weekday"),
    ("%u", "Weekday number, Monday = 1"),
    ("%d", "Day of the month"),
    ("%j", "Day of the year"),
    ("%m", "Month number"),
    ("%b", "Short month name"),
    ("%B", "Month name"),
    ("%V", "ISO week"),
    ("%Y", "Year"),
    ("%y", "Year, two digits"),
    ("%G", "Year of the ISO week"),
    ("%g", "Year of the ISO week, two digits"),
    ("%-d", "No leading zero: - after % on a number"),
    ("%%", "Percent sign"),
];

/// What the status line says after Apply, in either window.
/// Where the current window's tokens are, as the message about an unknown one
/// says it.
pub const TOKEN_LIST_BELOW: &str = "The token list below shows what you can use.";
pub const APPLIED_STATUS: &str = "Settings applied.";
pub const INVALID_STATUS: &str =
    "Settings were not applied. Fix the message shown next to the highlighted setting.";
pub const DAMAGED_KEPT_STATUS: &str = "Your damaged saved settings were left as they are.";
pub const RECOVERY_QUESTION: &str = "Your saved ElevenClock-rs settings are damaged. \
    ElevenClock-rs will keep a copy of the damaged data and save your new settings. Continue?";

/// The status line after a failed save.
pub fn not_saved_status(reason: &str) -> String {
    format!("Settings were not saved. {reason}")
}

/// The click-action radio buttons. The path is kept apart so that switching
/// between them does not lose what was typed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClickChoice {
    Calendar,
    AppCalendar,
    Launch,
}

/// What the user is editing. Text fields stay text so that half-typed input can be
/// reported next to the control instead of being rejected by the control.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Draft {
    /// Always LF-separated; the edit control's CRLF is normalised on the way in.
    pub format: String,
    pub font_size: String,
    /// Empty means the system message font; otherwise a family name the user
    /// typed. Existence is checked against the machine in `evaluate`.
    pub font_family: String,
    pub monitors: Monitors,
    pub update_check_enabled: bool,
    /// Phase 5b: grow the overlay right across the notification area.
    pub cover_notifications: bool,
    pub text_style: TextStyle,
    /// `None` uses the text color that goes with the background.
    pub font_color: Option<FontColor>,
    /// `None` matches the taskbar.
    pub background_color: Option<FontColor>,
    /// The left-click action.
    pub click: ClickChoice,
    /// The launch path text; only meaningful with [`ClickChoice::Launch`].
    pub click_path: String,
    /// The ElevenClock calendar's colors.
    pub calendar_theme: CalendarTheme,
    /// The ElevenClock calendar's spacing and parts.
    pub calendar_options: CalendarOptions,
    /// Extra clock width in 96-DPI pixels, as typed.
    pub extra_width: String,
    /// Horizontal clock offset in 96-DPI pixels, as typed.
    pub x_offset: String,
    /// Place the visible clock on the left of the taskbar.
    pub clock_on_left: bool,
    /// Cover the Windows clock. Default false.
    pub cover_windows_clock: bool,
    /// A second clock at the other end of the taskbar.
    pub second_clock: bool,
    /// The taskbar's row, or the top or bottom of the screen.
    pub location: ClockLocation,
    /// Vertical clock offset in 96-DPI pixels, as typed.
    pub y_offset: String,
    /// Keep a clock that is off the taskbar behind other windows.
    pub pin_to_desktop: bool,
}
impl Draft {
    pub fn from_preferences(preferences: &Preferences) -> Self {
        Self {
            format: preferences.format.replace("\r\n", "\n"),
            font_size: preferences.font_size_pt.to_string(),
            font_family: preferences.font_family.clone().unwrap_or_default(),
            monitors: preferences.monitors,
            update_check_enabled: preferences.update_check_enabled,
            cover_notifications: preferences.cover_notifications,
            text_style: preferences.text_style,
            font_color: preferences.font_color,
            background_color: preferences.background_color,
            click: match preferences.click_action {
                ClickAction::Calendar => ClickChoice::Calendar,
                ClickAction::AppCalendar => ClickChoice::AppCalendar,
                ClickAction::Launch(_) => ClickChoice::Launch,
            },
            click_path: match &preferences.click_action {
                ClickAction::Launch(path) => path.clone(),
                ClickAction::Calendar | ClickAction::AppCalendar => String::new(),
            },
            calendar_theme: preferences.calendar_theme.clone(),
            calendar_options: preferences.calendar_options,
            extra_width: preferences.extra_width_dip.to_string(),
            x_offset: preferences.x_offset_dip.to_string(),
            clock_on_left: preferences.clock_on_left,
            cover_windows_clock: preferences.cover_windows_clock,
            second_clock: preferences.second_clock,
            location: preferences.location,
            y_offset: preferences.y_offset_dip.to_string(),
            pin_to_desktop: preferences.pin_to_desktop,
        }
    }
    /// Whether these choices can leave the Windows clock's place without a clock,
    /// which is when covering it matters. A second clock keeps one there.
    pub fn leaves_windows_clock_place(&self) -> bool {
        (self.clock_on_left && !self.second_clock)
            || self.location != ClockLocation::Taskbar
            || self.y_offset().is_ok_and(|offset| offset != 0)
    }
    fn font(&self) -> Result<u8, String> {
        self.font_size
            .trim()
            .parse::<i64>()
            .ok()
            .and_then(|size| u8::try_from(size).ok())
            .filter(|size| (FONT_MIN..=FONT_MAX).contains(size))
            .ok_or_else(|| FONT_MESSAGE.to_owned())
    }
    fn extra_width(&self) -> Result<u16, String> {
        self.extra_width
            .trim()
            .parse::<i64>()
            .ok()
            .and_then(|width| u16::try_from(width).ok())
            .filter(|width| *width <= EXTRA_WIDTH_MAX)
            .ok_or_else(|| EXTRA_WIDTH_MESSAGE.to_owned())
    }
    fn x_offset(&self) -> Result<i16, String> {
        offset(&self.x_offset, X_OFFSET_MAX).ok_or_else(|| OFFSET_MESSAGE.to_owned())
    }
    fn y_offset(&self) -> Result<i16, String> {
        offset(&self.y_offset, Y_OFFSET_MAX).ok_or_else(|| VERTICAL_OFFSET_MESSAGE.to_owned())
    }
    fn preferences(&self) -> Option<Preferences> {
        Some(Preferences {
            format: self.format.clone(),
            monitors: self.monitors,
            font_size_pt: self.font().ok()?,
            update_check_enabled: self.update_check_enabled,
            cover_notifications: self.cover_notifications,
            font_color: self.font_color,
            background_color: self.background_color,
            text_style: self.text_style,
            font_family: (!self.font_family.trim().is_empty())
                .then(|| self.font_family.trim().to_owned()),
            click_action: match self.click {
                ClickChoice::Calendar => ClickAction::Calendar,
                ClickChoice::AppCalendar => ClickAction::AppCalendar,
                ClickChoice::Launch => ClickAction::Launch(self.click_path.clone()),
            },
            calendar_theme: self.calendar_theme.clone(),
            calendar_options: self.calendar_options,
            extra_width_dip: self.extra_width().ok()?,
            x_offset_dip: self.x_offset().ok()?,
            clock_on_left: self.clock_on_left,
            cover_windows_clock: self.cover_windows_clock,
            second_clock: self.second_clock,
            location: self.location,
            y_offset_dip: self.y_offset().ok()?,
            pin_to_desktop: self.pin_to_desktop,
        })
    }
    /// Same effective values; "09" and "9" are the same font size.
    fn same_as(&self, other: &Draft) -> bool {
        self.update_check_enabled == other.update_check_enabled
            && self.format == other.format
            && self.monitors == other.monitors
            && self.text_style == other.text_style
            && self.font_color == other.font_color
            && self.background_color == other.background_color
            && self.font_family.trim() == other.font_family.trim()
            && self.cover_notifications == other.cover_notifications
            && self.click == other.click
            && self.click_path.trim() == other.click_path.trim()
            && self.calendar_theme == other.calendar_theme
            && self.calendar_options == other.calendar_options
            && match (self.font(), other.font()) {
                (Ok(a), Ok(b)) => a == b,
                _ => self.font_size == other.font_size,
            }
            && match (self.extra_width(), other.extra_width()) {
                (Ok(a), Ok(b)) => a == b,
                _ => self.extra_width == other.extra_width,
            }
            && match (self.x_offset(), other.x_offset()) {
                (Ok(a), Ok(b)) => a == b,
                _ => self.x_offset == other.x_offset,
            }
            && self.clock_on_left == other.clock_on_left
            && self.cover_windows_clock == other.cover_windows_clock
            && self.second_clock == other.second_clock
            && self.location == other.location
            && match (self.y_offset(), other.y_offset()) {
                (Ok(a), Ok(b)) => a == b,
                _ => self.y_offset == other.y_offset,
            }
            && self.pin_to_desktop == other.pin_to_desktop
    }
}

/// What a preview of the draft draws.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewClock {
    pub format: CompiledFormat,
    pub lines: Vec<String>,
    pub font_pt: u8,
    pub style: TextStyle,
    pub family: Option<String>,
    pub font_color: Option<FontColor>,
    pub background_color: Option<FontColor>,
    pub extra_width_dip: u16,
    pub clock_on_left: bool,
}

/// The text does not fit a taskbar's clock slot, measured at that taskbar's DPI.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FitProblem {
    pub primary: bool,
    pub overflow: Overflow,
}
/// Display selection and clock placement used when measuring fit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FitQuery {
    pub monitors: Monitors,
    pub extra_width_dip: u16,
    pub x_offset_dip: i16,
    pub cover_notifications: bool,
    pub clock_on_left: bool,
    pub cover_windows_clock: bool,
    pub second_clock: bool,
    pub location: ClockLocation,
    pub y_offset_dip: i16,
}
/// Measures a candidate against the clock slots of the displays that would show
/// it. An empty answer means it fits (or there is nothing to measure yet).
pub trait LayoutCheck {
    fn check(
        &mut self,
        format: &CompiledFormat,
        font_pt: u8,
        style: TextStyle,
        family: Option<&str>,
        query: FitQuery,
        now: OffsetDateTime,
    ) -> Vec<FitProblem>;
    /// Is `family` installed on this machine? Defaults to yes; the real
    /// implementation asks the platform (DWrite system font collection).
    fn has_font(&mut self, family: &str) -> bool {
        let _ = family;
        true
    }
}

/// A format error in words, and where it is in the edit control's text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatProblem {
    pub message: String,
    /// UTF-16 selection in the CRLF text of the edit control, when known.
    pub selection: Option<Range<usize>>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    Format,
    FontSize,
    FontFamily,
    ClickPath,
    ExtraWidth,
    Offset,
    VerticalOffset,
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Problems {
    pub format: Option<FormatProblem>,
    pub font: Option<String>,
    /// The typed family is not installed on this machine.
    pub font_family: Option<String>,
    /// The click-action launch path is empty or structurally invalid.
    pub click_path: Option<String>,
    pub extra_width: Option<String>,
    pub x_offset: Option<String>,
    pub y_offset: Option<String>,
    /// Set only when format and font are valid but the text would not fit.
    pub fit: Option<String>,
}
impl Problems {
    pub fn is_empty(&self) -> bool {
        self.format.is_none()
            && self.font.is_none()
            && self.font_family.is_none()
            && self.click_path.is_none()
            && self.extra_width.is_none()
            && self.x_offset.is_none()
            && self.y_offset.is_none()
            && self.fit.is_none()
    }
    /// Where Apply should send the keyboard focus.
    pub fn first(&self) -> Option<Field> {
        if self.format.is_some() {
            Some(Field::Format)
        } else if self.font.is_some() {
            Some(Field::FontSize)
        } else if self.font_family.is_some() {
            Some(Field::FontFamily)
        } else if self.click_path.is_some() {
            Some(Field::ClickPath)
        } else if self.extra_width.is_some() {
            Some(Field::ExtraWidth)
        } else if self.x_offset.is_some() {
            Some(Field::Offset)
        } else if self.y_offset.is_some() {
            Some(Field::VerticalOffset)
        } else if self.fit.is_some() {
            Some(Field::Format)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Evaluation {
    pub problems: Problems,
    /// One line per sample, LF separated; a hint instead when the format is invalid.
    pub preview: String,
    pub dirty: bool,
    /// Index into `PRESETS`, or `None` for a custom format.
    pub preset: Option<usize>,
}

#[derive(Debug, Eq, PartialEq)]
pub enum ApplyOutcome {
    /// Saved, then ready for the runtime.
    Applied(ValidatedPreferences),
    /// Nothing was saved; the messages are in `evaluate`.
    Invalid,
    /// Saved data is unreadable: ask before replacing it, then apply with recovery.
    RecoveryRequired,
    /// The save failed (or is disabled). Live settings and the draft are unchanged.
    NotSaved(String),
}

pub struct SettingsController<S> {
    pub(crate) session: PreferenceSession<S>,
    draft: Draft,
}
impl<S: PreferencesStore> SettingsController<S> {
    pub fn new(session: PreferenceSession<S>) -> Self {
        let draft = Draft::from_preferences(&session.active().draft());
        Self { session, draft }
    }
    pub fn draft(&self) -> &Draft {
        &self.draft
    }
    pub fn active(&self) -> &ValidatedPreferences {
        self.session.active()
    }
    /// A new window starts from what is live, whatever an earlier one left behind.
    pub fn open(&mut self) {
        self.discard();
    }
    /// Cancel and close both land here: unsaved edits are dropped.
    pub fn discard(&mut self) {
        self.draft = Draft::from_preferences(&self.session.active().draft());
    }
    pub fn set_format(&mut self, text: &str) {
        self.draft.format = text.replace("\r\n", "\n");
    }
    pub fn set_font_size(&mut self, text: &str) {
        self.draft.font_size = text.to_owned();
    }
    pub fn set_font_family(&mut self, text: &str) {
        self.draft.font_family = text.to_owned();
    }
    pub fn set_click(&mut self, click: ClickChoice) {
        self.draft.click = click;
    }
    pub fn set_calendar_theme(&mut self, theme: CalendarTheme) {
        self.draft.calendar_theme = theme;
    }
    pub fn set_calendar_options(&mut self, options: CalendarOptions) {
        self.draft.calendar_options = options;
    }
    pub fn set_click_path(&mut self, text: &str) {
        self.draft.click_path = text.to_owned();
    }
    pub fn set_extra_width(&mut self, text: &str) {
        self.draft.extra_width = text.to_owned();
    }
    pub fn set_x_offset(&mut self, text: &str) {
        self.draft.x_offset = text.to_owned();
    }
    pub fn set_second_clock(&mut self, enabled: bool) {
        self.draft.second_clock = enabled;
    }
    pub fn set_location(&mut self, location: ClockLocation) {
        self.draft.location = location;
    }
    pub fn set_y_offset(&mut self, text: &str) {
        self.draft.y_offset = text.to_owned();
    }
    pub fn set_pin_to_desktop(&mut self, enabled: bool) {
        self.draft.pin_to_desktop = enabled;
    }
    pub fn set_monitors(&mut self, monitors: Monitors) {
        self.draft.monitors = monitors;
    }
    pub fn set_cover_notifications(&mut self, enabled: bool) {
        self.draft.cover_notifications = enabled;
    }
    pub fn set_clock_on_left(&mut self, enabled: bool) {
        self.draft.clock_on_left = enabled;
    }
    pub fn set_cover_windows_clock(&mut self, enabled: bool) {
        self.draft.cover_windows_clock = enabled;
    }
    pub fn set_update_check_enabled(&mut self, enabled: bool) {
        self.draft.update_check_enabled = enabled;
    }
    /// Put the saved automatic-check choice back in the draft. Used on Reset and Apply while
    /// update checks are unavailable: their checkbox is hidden, so nothing else in the
    /// dialog (such as Reset to defaults) may change the choice.
    pub fn keep_saved_update_choice(&mut self) {
        self.draft.update_check_enabled = self.active().update_check_enabled();
    }
    pub fn set_bold(&mut self, bold: bool) {
        self.draft.text_style.bold = bold;
    }
    pub fn set_italic(&mut self, italic: bool) {
        self.draft.text_style.italic = italic;
    }
    pub fn set_alignment(&mut self, alignment: TextAlignment) {
        self.draft.text_style.alignment = alignment;
    }
    pub fn set_font_color(&mut self, color: Option<FontColor>) {
        self.draft.font_color = color;
    }
    pub fn set_background_color(&mut self, color: Option<FontColor>) {
        self.draft.background_color = color;
    }
    /// A warning about two chosen colors that are hard to read together. It never
    /// blocks Apply. Without a chosen text color the text is picked to read well.
    pub fn color_warning(&self) -> Option<&'static str> {
        let (text, background) = (self.draft.font_color?, self.draft.background_color?);
        (contrast_ratio(text.into(), background.into()) < READABLE)
            .then_some("The text color is hard to read on the background color.")
    }
    pub fn template(
        &self,
    ) -> Result<clock_core::template::ClockTemplate, clock_core::template::TemplateError> {
        clock_core::template::ClockTemplate::new(
            &self.draft.format,
            self.draft
                .font()
                .map_err(|_| clock_core::template::TemplateError::Invalid)?,
        )
    }
    pub fn stage_template(&mut self, template: &clock_core::template::ClockTemplate) {
        self.draft.format = template.format().into();
        self.draft.font_size = template.font_size_pt().to_string();
    }
    /// The draft as a clock at `now`; `None` while its format or size is not valid,
    /// so that a preview can keep showing the last one that was. Half-typed
    /// offsets count as none.
    pub fn preview_clock(&self, now: OffsetDateTime) -> Option<PreviewClock> {
        let format = CompiledFormat::parse(&self.draft.format).ok()?;
        let lines = format.render(now).ok()?.lines;
        let family = self.draft.font_family.trim();
        Some(PreviewClock {
            lines,
            format,
            font_pt: self.draft.font().ok()?,
            style: self.draft.text_style,
            family: (!family.is_empty()).then(|| family.to_owned()),
            font_color: self.draft.font_color,
            background_color: self.draft.background_color,
            extra_width_dip: self.draft.extra_width().unwrap_or(0),
            clock_on_left: self.draft.clock_on_left,
        })
    }
    /// The font size one step up or down, kept in range; unreadable input starts
    /// from the default.
    pub fn step_font_size(&mut self, up: bool) {
        let current = self
            .draft
            .font_size
            .trim()
            .parse::<i64>()
            .unwrap_or_else(|_| i64::from(Preferences::default().font_size_pt));
        let next = current
            .saturating_add(if up { 1 } else { -1 })
            .clamp(i64::from(FONT_MIN), i64::from(FONT_MAX));
        self.draft.font_size = next.to_string();
    }
    /// Whether Apply has anything to do and may do it.
    pub fn can_apply(&self) -> bool {
        self.is_dirty() && !self.saving_blocked()
    }
    /// Stage a preset's format. Returns false for an unknown index.
    pub fn select_preset(&mut self, index: usize) -> bool {
        PRESETS.get(index).is_some_and(|preset| {
            self.draft.format = preset.format.to_owned();
            true
        })
    }
    /// Stage the defaults. Nothing is saved or applied until Apply.
    pub fn reset_to_defaults(&mut self) {
        self.draft = Draft::from_preferences(&self.session.reset_draft());
    }
    pub fn is_dirty(&self) -> bool {
        !self
            .draft
            .same_as(&Draft::from_preferences(&self.session.active().draft()))
    }
    /// Why saved data could not be used, in words for the user.
    pub fn notice(&self) -> Option<String> {
        self.session.load_error().map(ToString::to_string)
    }
    /// A newer app version wrote the data: this version must not overwrite it.
    pub fn template_links_declined(&self) -> bool {
        self.session.template_links_declined()
    }
    /// Saved at once; the draft stays as the user left it.
    pub fn decline_template_links(&mut self) -> Result<(), StoreError> {
        self.session.decline_template_links()
    }
    /// Whether to show the banner and the menu item of an update.
    pub fn announces_update(&self) -> bool {
        self.session.announces_update(&whats_new::RELEASE)
    }
    /// Whether to show the Windows notification of an update.
    pub fn notifies_update(&self) -> bool {
        self.session.notifies_update(&whats_new::RELEASE)
    }
    /// This start shows no window; see [`PreferenceSession::quiet_start`].
    pub fn quiet_start(&mut self) {
        let saved = self.session.quiet_start(&whats_new::RELEASE);
        log_unsaved(saved);
    }
    /// The changes were opened or dismissed. Saved at once; the draft stays as it is.
    pub fn release_notes_seen(&mut self) {
        let saved = self.session.release_notes_seen(&whats_new::RELEASE);
        log_unsaved(saved);
    }
    /// The notification was shown. Saved at once, like the above.
    pub fn update_notified(&mut self) {
        let saved = self.session.update_notified(&whats_new::RELEASE);
        log_unsaved(saved);
    }
    pub fn saving_blocked(&self) -> bool {
        matches!(
            self.session.load_error(),
            Some(StoreError::UnsupportedVersion(_))
        )
    }
    pub fn first_run(&self) -> bool {
        !self.session.first_run_completed()
    }
    /// Best effort: a failure only means the welcome text shows once more.
    pub fn finish_first_run(&mut self) {
        if self.first_run() {
            let _ = self.session.complete_first_run();
        }
    }

    pub fn evaluate(&self, layout: &mut dyn LayoutCheck, now: OffsetDateTime) -> Evaluation {
        let mut problems = Problems::default();
        let font = self.draft.font();
        if let Err(message) = &font {
            problems.font = Some(message.clone());
        }
        let family = self.draft.font_family.trim();
        if !family.is_empty() && !layout.has_font(family) {
            problems.font_family = Some(FONT_FAMILY_MESSAGE.to_owned());
        }
        // The same structural rules the core validates; reported next to the
        // control before Apply ever runs.
        if self.draft.click == ClickChoice::Launch {
            let path = clock_core::preferences::unquoted_path(&self.draft.click_path);
            if path.is_empty() || path.chars().count() > 1024 || path.chars().any(char::is_control)
            {
                problems.click_path = Some(CLICK_PATH_MESSAGE.to_owned());
            }
        }
        let extra_width = self.draft.extra_width();
        if let Err(message) = &extra_width {
            problems.extra_width = Some(message.clone());
        }
        let x_offset = self.draft.x_offset();
        if let Err(message) = &x_offset {
            problems.x_offset = Some(message.clone());
        }
        let y_offset = self.draft.y_offset();
        if let Err(message) = &y_offset {
            problems.y_offset = Some(message.clone());
        }
        let compiled = CompiledFormat::parse(&self.draft.format);
        let preview = match &compiled {
            Ok(format) => preview_text(format, now),
            Err(error) => {
                problems.format = Some(format_problem(&self.draft.format, error));
                "Fix the format to see a preview.".to_owned()
            }
        };
        if let (Ok(format), Ok(font_pt), Ok(extra_width), Ok(x_offset), Ok(y_offset)) =
            (&compiled, &font, &extra_width, &x_offset, &y_offset)
        {
            let found = layout.check(
                format,
                *font_pt,
                self.draft.text_style,
                (!family.is_empty()).then_some(family),
                FitQuery {
                    monitors: self.draft.monitors,
                    extra_width_dip: *extra_width,
                    x_offset_dip: *x_offset,
                    cover_notifications: self.draft.cover_notifications,
                    clock_on_left: self.draft.clock_on_left,
                    cover_windows_clock: self.draft.cover_windows_clock,
                    second_clock: self.draft.second_clock,
                    location: self.draft.location,
                    y_offset_dip: *y_offset,
                },
                now,
            );
            if !found.is_empty() {
                problems.fit = Some(fit_message(&found));
            }
        }
        Evaluation {
            problems,
            preview,
            dirty: self.is_dirty(),
            preset: PRESETS
                .iter()
                .position(|preset| preset.format == self.draft.format),
        }
    }

    /// Validate, check fit, persist, and only then return the value to apply live.
    /// `recover` is the user's confirmation to replace damaged saved data.
    pub fn apply(
        &mut self,
        layout: &mut dyn LayoutCheck,
        now: OffsetDateTime,
        recover: bool,
    ) -> ApplyOutcome {
        if !self.evaluate(layout, now).problems.is_empty() {
            return ApplyOutcome::Invalid;
        }
        let Some(preferences) = self.draft.preferences() else {
            return ApplyOutcome::Invalid;
        };
        let saved = if recover {
            self.session.recover(preferences)
        } else {
            self.session.apply(preferences)
        };
        match saved {
            Ok(()) => {
                self.discard();
                ApplyOutcome::Applied(self.session.active().clone())
            }
            Err(StoreError::RecoveryRequired) => ApplyOutcome::RecoveryRequired,
            // Cannot happen after the checks above, but never panic over it.
            Err(StoreError::InvalidPreferences(PreferencesError::FontSizeOutOfRange(_))) => {
                ApplyOutcome::NotSaved(FONT_MESSAGE.to_owned())
            }
            Err(error) => {
                crate::logging::log(&format!("preferences not saved: {}", error.log_text()));
                ApplyOutcome::NotSaved(error.to_string())
            }
        }
    }
}

fn log_unsaved(saved: Result<(), StoreError>) {
    if let Err(error) = saved {
        crate::logging::log(&format!("preferences not saved: {}", error.log_text()));
    }
}

fn sample(year: i32, month: Month, day: u8, offset_hours: i8) -> Option<OffsetDateTime> {
    Some(
        Date::from_calendar_date(year, month, day)
            .ok()?
            .with_hms(12, 34, 56)
            .ok()?
            .assume_offset(UtcOffset::from_hms(offset_hours, 0, 0).ok()?),
    )
}

/// The documented examples, with the ISO week-year each one belongs to so the
/// difference from the calendar year is visible rather than implied.
fn examples() -> Vec<OffsetDateTime> {
    [
        (2026, Month::October, 13, 2),
        (2025, Month::December, 29, 1),
        (2027, Month::January, 1, 1),
        (2027, Month::January, 4, 1),
    ]
    .into_iter()
    .filter_map(|(year, month, day, hours)| sample(year, month, day, hours))
    .collect()
}

fn describe(when: OffsetDateTime) -> String {
    let (week_year, week, _) = when.to_iso_week_date();
    format!(
        "{} {} {} {} (ISO week-year {week_year}, week {week})",
        weekday_abbreviation(when.weekday()),
        when.day(),
        month_abbreviation(when.month()),
        when.year(),
    )
}

fn lines_text(lines: &[String]) -> String {
    lines.join(" \u{21b5} ")
}

fn preview_text(format: &CompiledFormat, now: OffsetDateTime) -> String {
    std::iter::once(("Now".to_owned(), now))
        .chain(examples().into_iter().map(|when| (describe(when), when)))
        .map(|(label, when)| match format.render(when) {
            Ok(text) => format!("{label}: {}", lines_text(&text.lines)),
            Err(error) => format!("{label}: cannot be shown ({})", render_reason(error.kind)),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_reason(kind: FormatErrorKind) -> &'static str {
    match kind {
        FormatErrorKind::OutputTooLong => "the result is longer than 512 characters",
        _ => "the date is out of range",
    }
}

fn format_problem(text: &str, error: &FormatError) -> FormatProblem {
    let chars: Vec<char> = text.chars().collect();
    let snippet: String = chars
        .get(error.span.clone())
        .map(|part| part.iter().collect())
        .unwrap_or_default();
    let message = match error.kind {
        FormatErrorKind::InputTooLong => "Use at most 256 characters.".to_owned(),
        FormatErrorKind::EmptyLine => {
            if chars.is_empty() {
                "Enter a format, or choose a preset.".to_owned()
            } else {
                "Each line needs some content. Remove the empty line or add a token.".to_owned()
            }
        }
        FormatErrorKind::ControlCharacter => {
            "Tabs and other control characters cannot be used.".to_owned()
        }
        FormatErrorKind::IncompleteDirective => {
            "A % must be followed by a token. Use %% to show a percent sign.".to_owned()
        }
        FormatErrorKind::UnsupportedDirective if snippet.starts_with("%-") => format!(
            "\u{201c}{snippet}\u{201d} is not a supported token. A - works only in %-d, %-m, %-j, %-H, %-I, %-M, %-S and %-V."
        ),
        FormatErrorKind::UnsupportedDirective => {
            format!("\u{201c}{snippet}\u{201d} is not a supported token. {TOKEN_LIST_BELOW}")
        }
        FormatErrorKind::OutputTooLong => {
            "The result would be longer than 512 characters.".to_owned()
        }
    };
    // Whole-input errors have no useful place to select.
    let selection = matches!(
        error.kind,
        FormatErrorKind::EmptyLine
            | FormatErrorKind::ControlCharacter
            | FormatErrorKind::IncompleteDirective
            | FormatErrorKind::UnsupportedDirective
            | FormatErrorKind::InputTooLong
    )
    .then(|| edit_selection(text, error.span.clone()));
    FormatProblem { message, selection }
}

/// Map a half-open span of Unicode scalars in LF text to UTF-16 units in the edit
/// control's CRLF text, where every line break counts as two units.
pub fn edit_selection(text: &str, span: Range<usize>) -> Range<usize> {
    let (mut start, mut end) = (None, None);
    let mut units = 0;
    let mut count = 0;
    for (index, ch) in text.chars().enumerate() {
        if index == span.start {
            start = Some(units);
        }
        if index == span.end {
            end = Some(units);
        }
        units += if ch == '\n' { 2 } else { ch.len_utf16() };
        count = index + 1;
    }
    if span.start >= count {
        start = Some(units);
    }
    if span.end >= count {
        end = Some(units);
    }
    let start = start.unwrap_or(units);
    start..end.unwrap_or(units).max(start)
}

fn fit_message(problems: &[FitProblem]) -> String {
    let places: Vec<String> = problems
        .iter()
        .map(|problem| {
            let o = problem.overflow;
            let which = if problem.primary {
                "the primary taskbar"
            } else {
                "a secondary taskbar"
            };
            format!(
                "{which} (needs {} \u{d7} {} px, {} \u{d7} {} px available)",
                o.required.width, o.required.height, o.available.width, o.available.height
            )
        })
        .collect();
    format!(
        "This does not fit the clock space on {} even at 6 pt. Use a shorter format or fewer lines.",
        places.join(" and ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        preferences_store::{MemoryPreferencesStore, StoredPreferences},
        render::PixelSize,
    };
    use clock_core::{CalendarSpacing, CalendarView};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    fn now() -> OffsetDateTime {
        OffsetDateTime::parse(
            "2026-10-13T09:15:00+02:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap()
    }

    #[derive(Default)]
    struct FakeLayout {
        problems: Vec<FitProblem>,
        calls: Vec<(String, u8, Monitors)>,
        families: Vec<Option<String>>,
        /// The one family this machine claims is not installed.
        deny_family: Option<String>,
    }
    impl LayoutCheck for FakeLayout {
        fn check(
            &mut self,
            format: &CompiledFormat,
            font_pt: u8,
            _style: TextStyle,
            family: Option<&str>,
            query: FitQuery,
            _: OffsetDateTime,
        ) -> Vec<FitProblem> {
            let text = format.render(now()).unwrap().lines.join("\n");
            self.families.push(family.map(str::to_owned));
            self.calls.push((text, font_pt, query.monitors));
            self.problems.clone()
        }
        fn has_font(&mut self, family: &str) -> bool {
            self.deny_family.as_deref() != Some(family)
        }
    }
    fn too_wide() -> FitProblem {
        FitProblem {
            primary: true,
            overflow: Overflow {
                required: PixelSize {
                    width: 140,
                    height: 32,
                },
                available: PixelSize {
                    width: 96,
                    height: 40,
                },
            },
        }
    }

    /// Records every operation so ordering and "nothing was written" are checkable.
    #[derive(Clone, Default)]
    struct Log(Rc<RefCell<Vec<String>>>);
    impl Log {
        fn entries(&self) -> Vec<String> {
            self.0.borrow().clone()
        }
    }
    struct FakeStore {
        inner: MemoryPreferencesStore,
        log: Log,
        fail_save: Rc<Cell<bool>>,
        damaged: bool,
    }
    impl FakeStore {
        fn new(log: &Log) -> Self {
            Self {
                inner: MemoryPreferencesStore::default(),
                log: log.clone(),
                fail_save: Rc::default(),
                damaged: false,
            }
        }
    }
    impl PreferencesStore for FakeStore {
        fn load(&self) -> Result<StoredPreferences, StoreError> {
            if self.damaged {
                Err(StoreError::DamagedData)
            } else {
                self.inner.load()
            }
        }
        fn save(&mut self, value: &StoredPreferences) -> Result<(), StoreError> {
            self.log.0.borrow_mut().push("save".into());
            if self.fail_save.get() {
                return Err(StoreError::Io(std::io::Error::other("disk full")));
            }
            self.damaged = false;
            self.inner.save(value)
        }
        fn preserve_for_recovery(&mut self) -> Result<(), StoreError> {
            self.log.0.borrow_mut().push("preserve".into());
            Ok(())
        }
    }
    fn controller(store: FakeStore) -> SettingsController<FakeStore> {
        SettingsController::new(PreferenceSession::open(store))
    }
    fn fresh() -> (SettingsController<FakeStore>, Log) {
        let log = Log::default();
        (controller(FakeStore::new(&log)), log)
    }

    #[test]
    fn the_token_list_has_every_token_the_format_accepts() {
        use clock_core::format::DIRECTIVES;
        for directive in DIRECTIVES.chars() {
            let token = format!("%{directive}");
            assert!(
                FORMAT_TOKENS.iter().any(|(listed, _)| *listed == token),
                "{token}"
            );
        }
        for (_, token) in FORMAT_PARTS {
            assert!(CompiledFormat::parse(token).is_ok(), "{token}");
        }
        for (token, _) in FORMAT_TOKENS {
            assert!(CompiledFormat::parse(token).is_ok(), "{token}");
        }
    }

    #[test]
    fn a_preview_exists_only_for_a_readable_format_and_size() {
        let (mut c, _) = fresh();
        assert_eq!(c.preview_clock(now()).unwrap().lines, ["09:15", "2642.2"]);
        c.set_extra_width("wide");
        assert_eq!(c.preview_clock(now()).unwrap().extra_width_dip, 0);
        c.set_format("%Q");
        assert!(c.preview_clock(now()).is_none());
        c.set_format("%H");
        c.set_font_size("99");
        assert!(c.preview_clock(now()).is_none());
    }

    #[test]
    fn font_steps_stay_in_range_and_start_from_the_default() {
        let (mut c, _) = fresh();
        for (typed, up, expected) in [
            ("9", true, "10"),
            ("24", true, "24"),
            ("6", false, "6"),
            ("99", false, "24"),
            ("abc", true, "10"),
        ] {
            c.set_font_size(typed);
            c.step_font_size(up);
            assert_eq!(c.draft().font_size, expected, "{typed}");
        }
    }

    #[test]
    fn starts_from_the_live_values_and_is_clean() {
        let (c, _) = fresh();
        assert_eq!(c.draft().format, "%H:%M\n%g%V.%u");
        assert_eq!(c.draft().font_size, "9");
        assert!(!c.is_dirty());
        assert!(c.first_run());
        assert!(c.notice().is_none());
    }

    #[test]
    fn the_cover_toggle_marks_the_view_dirty() {
        let (mut c, _) = fresh();
        assert!(!c.is_dirty());
        c.set_cover_notifications(true);
        assert!(c.is_dirty());
        c.set_cover_notifications(false);
        assert!(!c.is_dirty());
    }

    #[test]
    fn alignment_is_a_draft_change_until_it_is_put_back() {
        let (mut c, _) = fresh();
        c.set_alignment(TextAlignment::Right);
        assert!(c.is_dirty());
        c.set_alignment(TextAlignment::Center);
        assert!(!c.is_dirty());
    }

    #[test]
    fn extra_width_and_offset_are_validated_beside_the_controls() {
        let (mut c, _) = fresh();
        assert_eq!(c.draft().extra_width, "0");
        assert_eq!(c.draft().x_offset, "0");
        c.set_extra_width("40");
        c.set_x_offset("-12");
        assert!(c.is_dirty());
        let mut layout = FakeLayout::default();
        assert!(c.evaluate(&mut layout, now()).problems.is_empty());
        c.set_extra_width("201");
        let problems = c.evaluate(&mut layout, now()).problems;
        assert_eq!(
            problems.extra_width.as_deref(),
            Some("Extra width must be between 0 and 200 px.")
        );
        assert_eq!(problems.first(), Some(Field::ExtraWidth));
        c.set_extra_width("40");
        c.set_x_offset("201");
        let problems = c.evaluate(&mut layout, now()).problems;
        assert_eq!(
            problems.x_offset.as_deref(),
            Some("Horizontal offset must be between -200 and 200 px.")
        );
        assert_eq!(problems.first(), Some(Field::Offset));
        c.set_x_offset("-12");
        assert!(c.evaluate(&mut layout, now()).problems.is_empty());
        c.set_extra_width("0");
        c.set_x_offset("0");
        assert!(!c.is_dirty());
        c.set_clock_on_left(true);
        assert!(c.is_dirty());
        c.set_clock_on_left(false);
        assert!(!c.is_dirty());
        assert!(!c.draft().cover_windows_clock);
        c.set_cover_windows_clock(true);
        assert!(c.is_dirty());
        c.set_cover_windows_clock(false);
        assert!(!c.is_dirty());
    }

    #[test]
    fn placement_options_are_draft_changes_and_the_vertical_offset_is_validated() {
        let (mut c, _) = fresh();
        assert_eq!(c.draft().y_offset, "0");
        for change in [
            |c: &mut SettingsController<_>| c.set_second_clock(true),
            |c: &mut SettingsController<_>| c.set_location(ClockLocation::ScreenTop),
            |c: &mut SettingsController<_>| c.set_y_offset("-12"),
            |c: &mut SettingsController<_>| c.set_pin_to_desktop(true),
        ] {
            change(&mut c);
            assert!(c.is_dirty());
            c.discard();
            assert!(!c.is_dirty());
        }
        let mut layout = FakeLayout::default();
        c.set_y_offset("201");
        let problems = c.evaluate(&mut layout, now()).problems;
        assert_eq!(
            problems.y_offset.as_deref(),
            Some("Vertical offset must be between -200 and 200 px.")
        );
        assert_eq!(problems.first(), Some(Field::VerticalOffset));
        c.set_y_offset("-200");
        c.set_location(ClockLocation::ScreenBottom);
        assert!(c.evaluate(&mut layout, now()).problems.is_empty());
        let ApplyOutcome::Applied(applied) = c.apply(&mut layout, now(), false) else {
            panic!("a valid placement applies");
        };
        assert_eq!(applied.location(), ClockLocation::ScreenBottom);
        assert_eq!(applied.y_offset_dip(), -200);
    }

    #[test]
    fn the_windows_clock_cover_applies_only_when_its_place_can_be_left_empty() {
        let draft = |change: fn(&mut Draft)| {
            let mut draft = Draft::from_preferences(&Preferences::default());
            change(&mut draft);
            draft.leaves_windows_clock_place()
        };
        assert!(!draft(|_| ()));
        assert!(draft(|d| d.clock_on_left = true));
        // A second clock keeps one in the Windows clock's place.
        assert!(!draft(|d| {
            d.clock_on_left = true;
            d.second_clock = true;
        }));
        assert!(draft(|d| d.location = ClockLocation::ScreenTop));
        assert!(draft(|d| d.y_offset = "-12".into()));
        assert!(!draft(|d| d.y_offset = "far".into()));
    }

    #[test]
    fn the_saved_update_choice_survives_an_apply_while_checks_are_unavailable() {
        for saved in [true, false] {
            let (mut c, _) = fresh();
            c.set_update_check_enabled(saved);
            c.set_monitors(Monitors::All);
            assert!(matches!(
                c.apply(&mut FakeLayout::default(), now(), false),
                ApplyOutcome::Applied(_)
            ));
            // The hidden checkbox changes with the draft, but Apply must not save that.
            c.reset_to_defaults();
            c.set_update_check_enabled(!saved);
            c.keep_saved_update_choice();
            assert!(c.is_dirty(), "the other edit is still applied");
            let ApplyOutcome::Applied(applied) = c.apply(&mut FakeLayout::default(), now(), false)
            else {
                panic!("not applied");
            };
            assert_eq!(applied.monitors(), Monitors::Primary);
            assert_eq!(applied.update_check_enabled(), saved);
            // With nothing else changed there is nothing to save.
            c.set_update_check_enabled(!saved);
            c.keep_saved_update_choice();
            assert!(!c.is_dirty());
        }
    }

    #[test]
    fn importing_a_template_stages_only_presentation_until_apply() {
        let (mut c, log) = fresh();
        c.set_monitors(Monitors::All);
        c.set_update_check_enabled(true);
        let active = c.active().clone();
        let template = clock_core::template::ClockTemplate::new("%H:%M", 12).unwrap();
        c.stage_template(&template);
        assert_eq!(c.template(), Ok(template));
        assert_eq!(c.draft().monitors, Monitors::All);
        assert!(c.draft().update_check_enabled);
        assert_eq!(c.active(), &active);
        assert!(log.0.borrow().is_empty());
        c.discard();
        assert_eq!(c.active(), &active);
        assert!(!c.is_dirty());
    }

    #[test]
    fn preset_and_format_edits_preview_the_fixture_and_year_boundaries() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout::default();
        assert!(c.select_preset(0));
        let iso = c.evaluate(&mut layout, now());
        assert_eq!(iso.preset, Some(0));
        assert!(iso.problems.is_empty());
        let rows: Vec<&str> = iso.preview.lines().collect();
        assert_eq!(rows[0], "Now: 2642.2");
        assert_eq!(
            rows[1],
            "Tue 13 Oct 2026 (ISO week-year 2026, week 42): 2642.2"
        );
        assert_eq!(
            rows[2],
            "Mon 29 Dec 2025 (ISO week-year 2026, week 1): 2601.1"
        );
        assert_eq!(
            rows[3],
            "Fri 1 Jan 2027 (ISO week-year 2026, week 53): 2653.5"
        );
        assert_eq!(
            rows[4],
            "Mon 4 Jan 2027 (ISO week-year 2027, week 1): 2701.1"
        );

        // The calendar-year preset differs exactly where the documentation says.
        assert!(c.select_preset(1));
        let calendar = c.evaluate(&mut layout, now());
        assert_eq!(calendar.preset, Some(1));
        let rows: Vec<&str> = calendar.preview.lines().collect();
        assert!(rows[1].ends_with(": 2642.2"));
        assert!(rows[2].ends_with(": 2501.1"), "{}", rows[2]);
        assert!(rows[3].ends_with(": 2753.5"), "{}", rows[3]);
        assert!(rows[4].ends_with(": 2701.1"));

        // Typing the same text is the same preset; anything else is custom.
        c.set_format("%y%V.%u");
        assert_eq!(c.evaluate(&mut layout, now()).preset, Some(1));
        c.set_format("Week %V");
        assert_eq!(c.evaluate(&mut layout, now()).preset, None);
        assert!(!c.select_preset(PRESETS.len()));
    }

    #[test]
    fn two_line_formats_preview_both_lines_and_accept_edit_control_line_breaks() {
        let (mut c, _) = fresh();
        c.set_format("%H:%M\r\n%g%V.%u");
        assert_eq!(c.draft().format, "%H:%M\n%g%V.%u");
        assert!(!c.is_dirty(), "CRLF from the edit control is not a change");
        let eval = c.evaluate(&mut FakeLayout::default(), now());
        assert_eq!(
            eval.preview.lines().next(),
            Some("Now: 09:15 \u{21b5} 2642.2")
        );
        assert_eq!(eval.preset, Some(2));
    }

    #[test]
    fn multiline_format_is_accepted_in_settings() {
        let (mut c, _) = fresh();
        c.set_format("%H:%M\r\n%a\r\n%g%V.%u");
        let eval = c.evaluate(&mut FakeLayout::default(), now());
        assert!(eval.preview.contains("09:15"));
        assert!(eval.preview.contains("2642.2"));
        assert_eq!(c.draft().format.lines().count(), 3);
    }

    #[test]
    fn invalid_formats_are_explained_beside_the_editor_and_located() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout::default();
        let cases = [
            (
                "%Q",
                "\u{201c}%Q\u{201d} is not a supported token",
                Some(0..2),
            ),
            ("%H%", "A % must be followed by a token", Some(2..3)),
            ("", "Enter a format, or choose a preset.", Some(0..0)),
            ("%H\n", "Each line needs some content", Some(4..4)),
            ("a\tb", "Tabs and other control characters", Some(1..2)),
            (&"x".repeat(257), "at most 256 characters", None),
        ];
        for (text, message, selection) in cases {
            c.set_format(text);
            let eval = c.evaluate(&mut layout, now());
            let problem = eval.problems.format.as_ref().expect(text);
            assert!(problem.message.contains(message), "{text:?}: {problem:?}");
            if let Some(selection) = selection {
                assert_eq!(problem.selection, Some(selection), "{text:?}");
            }
            assert_eq!(eval.problems.first(), Some(Field::Format));
            assert_eq!(eval.preview, "Fix the format to see a preview.");
        }
        assert!(
            layout.calls.is_empty(),
            "no fit check for an unusable format"
        );
    }

    #[test]
    fn edit_selection_counts_crlf_and_utf16_units() {
        // "🕒" is two UTF-16 units; the line break is two in the edit control.
        assert_eq!(edit_selection("\u{1f552}\n%Q", 2..4), 4..6);
        assert_eq!(edit_selection("ab", 2..2), 2..2);
        assert_eq!(edit_selection("a\nb", 1..2), 1..3);
        assert_eq!(edit_selection("", 0..0), 0..0);
        assert_eq!(edit_selection("ab", 1..99), 1..2);
    }

    #[test]
    fn font_family_is_validated_and_a_missing_family_blocks_apply() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout {
            deny_family: Some("NoSuch Font".into()),
            ..Default::default()
        };
        // A blank family means the system font and is always valid.
        c.set_font_family("   ");
        assert!(
            c.evaluate(&mut layout, now())
                .problems
                .font_family
                .is_none()
        );
        assert!(!c.is_dirty());
        c.set_font_family("NoSuch Font");
        let eval = c.evaluate(&mut layout, now());
        assert_eq!(
            eval.problems.font_family.as_deref(),
            Some("Font family not found on this PC.")
        );
        assert_eq!(eval.problems.first(), Some(Field::FontFamily));
        assert!(matches!(
            c.apply(&mut layout, now(), false),
            ApplyOutcome::Invalid
        ));
        // A family the machine has is clean, and clearing it returns to clean.
        c.set_font_family(" Courier New ");
        assert!(
            c.evaluate(&mut layout, now())
                .problems
                .font_family
                .is_none()
        );
        assert!(c.is_dirty());
        // The draft family, not the committed one, is what gets measured.
        assert_eq!(
            layout.families.last(),
            Some(&Some("Courier New".to_owned()))
        );
        c.set_font_family("");
        assert!(!c.is_dirty());
    }

    #[test]
    fn click_path_is_validated_and_a_blank_launch_path_blocks_apply() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout::default();
        // The calendar action is the clean default and never dirty.
        assert!(!c.is_dirty());
        c.set_click(ClickChoice::Launch);
        c.set_click_path("");
        let eval = c.evaluate(&mut layout, now());
        assert_eq!(
            eval.problems.click_path.as_deref(),
            Some("Enter the full path of a program or document.")
        );
        assert_eq!(eval.problems.first(), Some(Field::ClickPath));
        assert!(matches!(
            c.apply(&mut layout, now(), false),
            ApplyOutcome::Invalid
        ));
        // Control characters and absurd lengths are rejected like the core is.
        for bad in ["a\u{0}b", &"x".repeat(1025)] {
            c.set_click_path(bad);
            assert!(c.evaluate(&mut layout, now()).problems.click_path.is_some());
        }
        // A real path is clean and dirty; switching back to the calendar is clean.
        c.set_click_path("  C:\\Tools\\clock.bat  ");
        let eval = c.evaluate(&mut layout, now());
        assert!(eval.problems.click_path.is_none());
        assert!(c.is_dirty());
        assert!(matches!(
            c.apply(&mut layout, now(), false),
            ApplyOutcome::Applied(ref validated)
                if *validated.click_action()
                    == ClickAction::Launch("C:\\Tools\\clock.bat".into())
        ));
        c.set_click(ClickChoice::Calendar);
        // Back to the calendar is a change of its own: dirty until applied.
        assert!(c.is_dirty());
        assert!(matches!(
            c.apply(&mut layout, now(), false),
            ApplyOutcome::Applied(ref validated)
                if *validated.click_action() == ClickAction::Calendar
        ));
        assert!(!c.is_dirty());
    }

    #[test]
    fn the_app_calendar_round_trips_through_settings() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout::default();
        // A half-typed path does not matter while another action is chosen.
        c.set_click_path("relative\u{0}");
        c.set_click(ClickChoice::AppCalendar);
        assert!(c.is_dirty());
        assert!(c.evaluate(&mut layout, now()).problems.is_empty());
        let ApplyOutcome::Applied(applied) = c.apply(&mut layout, now(), false) else {
            panic!("not applied");
        };
        assert_eq!(*applied.click_action(), ClickAction::AppCalendar);
        assert!(!c.is_dirty());
        assert_eq!(
            Draft::from_preferences(&applied.draft()).click,
            ClickChoice::AppCalendar
        );
        // Reset stages the Windows calendar, the default.
        c.reset_to_defaults();
        assert_eq!(c.draft().click, ClickChoice::Calendar);
    }

    #[test]
    fn a_custom_background_is_applied_staged_off_by_reset_and_off_by_default() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout::default();
        assert_eq!(c.draft().background_color, None);
        let color = Some(FontColor::new(90, 0, 120));
        c.set_background_color(color);
        assert!(c.is_dirty());
        let ApplyOutcome::Applied(applied) = c.apply(&mut layout, now(), false) else {
            panic!("not applied");
        };
        assert_eq!(applied.background_color(), color);
        assert_eq!(applied.font_color(), None);
        assert!(!c.is_dirty());
        c.reset_to_defaults();
        assert_eq!(c.draft().background_color, None);
        assert!(c.is_dirty());
    }

    #[test]
    fn hard_to_read_chosen_colors_are_warned_about_but_applied_as_chosen() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout::default();
        let gray = Some(FontColor::new(100, 100, 100));
        let darker = Some(FontColor::new(80, 80, 80));
        // One color alone is never warned about: the other is picked to read well,
        // or belongs to the theme.
        c.set_font_color(gray);
        assert_eq!(c.color_warning(), None);
        c.set_font_color(None);
        c.set_background_color(darker);
        assert_eq!(c.color_warning(), None);
        c.set_font_color(gray);
        assert!(c.color_warning().is_some());
        let ApplyOutcome::Applied(applied) = c.apply(&mut layout, now(), false) else {
            panic!("a warning does not block Apply");
        };
        assert_eq!(
            (applied.font_color(), applied.background_color()),
            (gray, darker)
        );
        c.set_font_color(Some(FontColor::new(255, 255, 255)));
        assert_eq!(c.color_warning(), None);
    }

    #[test]
    fn the_calendar_theme_is_applied_with_the_other_settings() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout::default();
        let theme = CalendarTheme::BuiltIn(clock_core::BuiltInTheme::Forest);
        c.set_calendar_theme(theme.clone());
        assert!(c.is_dirty());
        let ApplyOutcome::Applied(applied) = c.apply(&mut layout, now(), false) else {
            panic!("not applied");
        };
        assert_eq!(*applied.calendar_theme(), theme);
        assert!(!c.is_dirty());
        // A file that does not exist does not block Apply: the calendar falls back.
        let missing = CalendarTheme::File(clock_core::ThemeFileName::new("gone.json").unwrap());
        c.set_calendar_theme(missing.clone());
        assert!(c.evaluate(&mut layout, now()).problems.is_empty());
        assert!(matches!(
            c.apply(&mut layout, now(), false),
            ApplyOutcome::Applied(ref applied) if *applied.calendar_theme() == missing
        ));
        c.reset_to_defaults();
        assert_eq!(c.draft().calendar_theme, CalendarTheme::FollowWindows);
    }

    #[test]
    fn the_calendar_layout_is_applied_with_the_other_settings() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout::default();
        // Every spacing and choice of parts, each a change from the one before.
        for spacing in [
            CalendarSpacing::Large,
            CalendarSpacing::Compact,
            CalendarSpacing::Comfortable,
        ] {
            for bits in (0..32u8).rev() {
                let options = CalendarOptions {
                    spacing,
                    hide_today: bits & 1 != 0,
                    hide_selected_day: bits & 2 != 0,
                    hide_week_numbers: bits & 4 != 0,
                    view: CalendarView::ALL[usize::from(bits / 8)],
                };
                c.set_calendar_options(options);
                assert!(c.is_dirty(), "{options:?}");
                let ApplyOutcome::Applied(applied) = c.apply(&mut layout, now(), false) else {
                    panic!("not applied");
                };
                assert_eq!(applied.calendar_options(), options);
                assert_eq!(c.draft().calendar_options, options);
                assert!(!c.is_dirty());
            }
        }
        // The last one was the default; reset from another.
        c.set_calendar_options(CalendarOptions {
            hide_week_numbers: true,
            ..Default::default()
        });
        assert!(matches!(
            c.apply(&mut layout, now(), false),
            ApplyOutcome::Applied(_)
        ));
        c.reset_to_defaults();
        assert_eq!(c.draft().calendar_options, CalendarOptions::default());
        assert!(c.is_dirty());
    }

    #[test]
    fn font_size_bounds_and_text_are_reported_beside_the_control() {
        let (mut c, _) = fresh();
        let mut layout = FakeLayout::default();
        for bad in ["", "abc", "5", "25", "-3", "99999999999999999999", "1.5"] {
            c.set_font_size(bad);
            let eval = c.evaluate(&mut layout, now());
            assert_eq!(
                eval.problems.font.as_deref(),
                Some("Font size must be between 6 and 24 pt."),
                "{bad:?}"
            );
            assert_eq!(eval.problems.first(), Some(Field::FontSize));
        }
        for good in ["6", "24", " 12 ", "09"] {
            c.set_font_size(good);
            assert!(
                c.evaluate(&mut layout, now()).problems.font.is_none(),
                "{good:?}"
            );
        }
        c.set_font_size("09");
        assert!(!c.is_dirty(), "09 is the same size as 9");
    }

    #[test]
    fn fit_is_checked_for_the_selected_displays_and_blocks_apply() {
        let (mut c, log) = fresh();
        let mut layout = FakeLayout {
            problems: vec![too_wide()],
            ..Default::default()
        };
        c.set_monitors(Monitors::All);
        c.set_font_size("20");
        let eval = c.evaluate(&mut layout, now());
        assert_eq!(
            layout.calls.last(),
            Some(&("09:15\n2642.2".to_owned(), 20, Monitors::All))
        );
        let fit = eval.problems.fit.as_ref().expect("fit problem");
        assert!(fit.contains("the primary taskbar"), "{fit}");
        assert!(
            fit.contains("needs 140 \u{d7} 32 px, 96 \u{d7} 40 px available"),
            "{fit}"
        );
        assert!(fit.contains("even at 6 pt"));
        assert!(fit.contains("shorter format or fewer lines"));
        assert_eq!(eval.problems.first(), Some(Field::Format));
        assert_eq!(c.apply(&mut layout, now(), false), ApplyOutcome::Invalid);
        assert!(
            log.entries().is_empty(),
            "nothing is saved while it does not fit"
        );
        assert_eq!(c.active().font_size_pt(), 9);
    }

    #[test]
    fn apply_persists_first_then_returns_the_value_and_cleans_the_draft() {
        let (mut c, log) = fresh();
        let mut layout = FakeLayout::default();
        c.set_format("%y%V.%u");
        c.set_font_size("12");
        c.set_monitors(Monitors::All);
        c.set_bold(true);
        assert!(c.is_dirty());
        let ApplyOutcome::Applied(value) = c.apply(&mut layout, now(), false) else {
            panic!("expected Applied");
        };
        assert_eq!(log.entries(), ["save"]);
        assert_eq!(value.format_source(), "%y%V.%u");
        assert_eq!(value.font_size_pt(), 12);
        assert_eq!(value.monitors(), Monitors::All);
        assert!(value.text_style().bold);
        assert_eq!(c.active(), &value);
        assert!(!c.is_dirty());
    }

    #[test]
    fn failed_save_keeps_live_settings_and_the_editable_draft() {
        let log = Log::default();
        let store = FakeStore::new(&log);
        let fail_save = store.fail_save.clone();
        fail_save.set(true);
        let mut c = controller(store);
        let mut layout = FakeLayout::default();
        c.set_font_size("14");
        c.set_format("%d/%m");
        match c.apply(&mut layout, now(), false) {
            ApplyOutcome::NotSaved(message) => {
                assert!(
                    message.contains("previous settings are preserved"),
                    "{message}"
                );
                assert!(
                    !message.contains("disk full"),
                    "internal detail leaked: {message}"
                );
            }
            other => panic!("expected NotSaved, got {other:?}"),
        }
        assert_eq!(c.active().font_size_pt(), 9);
        assert_eq!(c.active().format_source(), "%H:%M\n%g%V.%u");
        assert_eq!(c.draft().font_size, "14");
        assert_eq!(c.draft().format, "%d/%m");
        assert!(c.is_dirty());
        // The same draft can simply be applied again once saving works.
        fail_save.set(false);
        assert!(matches!(
            c.apply(&mut layout, now(), false),
            ApplyOutcome::Applied(_)
        ));
    }

    #[test]
    fn cancel_and_reset_are_predictable() {
        let (mut c, log) = fresh();
        let mut layout = FakeLayout::default();
        c.set_font_size("14");
        c.set_bold(true);
        c.discard();
        assert_eq!(c.draft().font_size, "9");
        assert!(!c.draft().text_style.bold);
        assert!(!c.is_dirty());

        // Apply something, then stage defaults: live values stay until Apply.
        c.set_font_size("14");
        assert!(matches!(
            c.apply(&mut layout, now(), false),
            ApplyOutcome::Applied(_)
        ));
        c.set_monitors(Monitors::All);
        c.reset_to_defaults();
        assert_eq!(c.draft(), &Draft::from_preferences(&Preferences::default()));
        assert!(c.is_dirty());
        assert_eq!(c.active().font_size_pt(), 14);
        assert_eq!(log.entries(), ["save"], "reset alone must not write");
        // Cancel after reset drops the staged defaults.
        c.discard();
        assert_eq!(c.draft().font_size, "14");
        // Reset then Apply commits the defaults.
        c.reset_to_defaults();
        let ApplyOutcome::Applied(value) = c.apply(&mut layout, now(), false) else {
            panic!("expected Applied");
        };
        assert_eq!(value.font_size_pt(), 9);
        assert_eq!(log.entries(), ["save", "save"]);
        // Reset when already at defaults is not a change.
        c.reset_to_defaults();
        assert!(!c.is_dirty());
    }

    #[test]
    fn damaged_saved_data_needs_confirmation_and_is_preserved() {
        let log = Log::default();
        let mut store = FakeStore::new(&log);
        store.damaged = true;
        let mut c = controller(store);
        let mut layout = FakeLayout::default();
        assert!(c.notice().unwrap().contains("damaged"));
        assert!(!c.saving_blocked());
        c.set_font_size("11");
        assert_eq!(
            c.apply(&mut layout, now(), false),
            ApplyOutcome::RecoveryRequired
        );
        assert!(log.entries().is_empty(), "nothing is replaced unconfirmed");
        let ApplyOutcome::Applied(value) = c.apply(&mut layout, now(), true) else {
            panic!("expected recovery to apply");
        };
        assert_eq!(log.entries(), ["preserve", "save"]);
        assert_eq!(value.font_size_pt(), 11);
        assert!(c.notice().is_none());
    }

    #[test]
    fn a_newer_version_blocks_saving() {
        struct Newer;
        impl PreferencesStore for Newer {
            fn load(&self) -> Result<StoredPreferences, StoreError> {
                Err(StoreError::UnsupportedVersion(9))
            }
            fn save(&mut self, _: &StoredPreferences) -> Result<(), StoreError> {
                panic!("must not save");
            }
            fn preserve_for_recovery(&mut self) -> Result<(), StoreError> {
                panic!("must not preserve");
            }
        }
        let mut c = SettingsController::new(PreferenceSession::open(Newer));
        assert!(c.saving_blocked());
        assert!(c.notice().unwrap().contains("saving is disabled"));
        for recover in [false, true] {
            assert!(
                matches!(
                    c.apply(&mut FakeLayout::default(), now(), recover),
                    ApplyOutcome::NotSaved(_)
                ),
                "recover={recover}"
            );
        }
    }

    #[test]
    fn first_run_completes_once_and_is_best_effort() {
        let (mut c, log) = fresh();
        assert!(c.first_run());
        c.finish_first_run();
        assert!(!c.first_run());
        c.finish_first_run();
        assert_eq!(
            log.entries(),
            ["save"],
            "completion is written exactly once"
        );

        // A failing store leaves first-run pending without raising anything.
        let log = Log::default();
        let store = FakeStore::new(&log);
        store.fail_save.set(true);
        let mut c = controller(store);
        c.finish_first_run();
        assert!(c.first_run());
    }

    #[test]
    fn a_rejected_unpadded_token_is_explained_and_selected_whole() {
        // The emoji is two UTF-16 units and the line break becomes CR LF.
        let text = "🕒\n%-A x";
        let error = CompiledFormat::parse(text).unwrap_err();
        let problem = format_problem(text, &error);
        assert!(problem.message.contains("\u{201c}%-A\u{201d}"));
        assert!(problem.message.contains("%-d"));
        assert_eq!(problem.selection, Some(4..7));
    }

    #[test]
    fn token_help_lists_every_supported_token() {
        for directive in clock_core::format::DIRECTIVES.chars() {
            let token = format!("%{directive}");
            assert!(TOKEN_HELP.contains(&token), "help is missing {token}");
        }
        for directive in clock_core::format::UNPADDED_DIRECTIVES.chars() {
            let token = format!("%-{directive}");
            assert!(TOKEN_HELP.contains(&token), "help is missing {token}");
        }
        assert!(TOKEN_HELP.contains("ISO week-year"));
        assert!(TOKEN_HELP.contains("Calendar year"));
    }

    #[test]
    fn dirty_tracks_each_field() {
        let (mut c, _) = fresh();
        c.set_monitors(Monitors::All);
        assert!(c.is_dirty());
        c.set_monitors(Monitors::Primary);
        assert!(!c.is_dirty());
        c.set_bold(true);
        assert!(c.is_dirty());
        c.set_bold(false);
        c.set_font_size("");
        assert!(c.is_dirty());
    }
}
