//! What Settings says and allows beyond the draft's fields: the choice
//! lists, which settings apply, the startup registration, template links, saved
//! clocks and the fixed messages of the actions.
use super::{ClickChoice, Draft, Problems};
use crate::{
    startup::{self, Stale, StartupError, StartupState},
    template_protocol::Links,
};
use clock_core::{CalendarSpacing, CalendarView, ClockLocation, Monitors};

/// The entries of the location list, in the order shown.
pub const LOCATIONS: [(ClockLocation, &str); 3] = [
    (ClockLocation::Taskbar, "On the taskbar"),
    (ClockLocation::ScreenTop, "Top of the screen"),
    (ClockLocation::ScreenBottom, "Bottom of the screen"),
];
pub const DISPLAYS: [(Monitors, &str); 2] = [
    (Monitors::Primary, "Primary display only"),
    (Monitors::All, "All displays"),
];
pub const VIEWS: [(CalendarView, &str); 4] = [
    (CalendarView::Month, "One month"),
    (CalendarView::Continuous, "Continuous weeks"),
    (CalendarView::Stacked, "Months, stacked"),
    (CalendarView::SideBySide, "Months, side by side"),
];
pub const SPACINGS: [(CalendarSpacing, &str); 3] = [
    (CalendarSpacing::Compact, "Compact"),
    (CalendarSpacing::Comfortable, "Comfortable"),
    (CalendarSpacing::Large, "Large"),
];

pub const CLICKS: [(ClickChoice, &str); 3] = [
    (ClickChoice::Calendar, "Windows calendar"),
    (ClickChoice::AppCalendar, "ElevenClock calendar"),
    (ClickChoice::Launch, "A program or document"),
];

/// Where the clock goes, as a preview of the draft shows it. Offsets that are not
/// valid count as none, and a choice that does not apply counts as off.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Placement {
    pub on_left: bool,
    pub second_clock: bool,
    pub top_of_screen: bool,
    /// Extra width, offset and vertical offset in 96-DPI pixels.
    pub extra_width: i32,
    pub x_offset: i32,
    pub y_offset: i32,
    pub cover_windows_clock: bool,
    pub cover_notifications: bool,
}
impl Placement {
    /// Whether the Windows clock's place has no clock of this app.
    pub fn leaves_windows_clock_place(&self) -> bool {
        (self.on_left && !self.second_clock) || self.top_of_screen || self.y_offset != 0
    }
}

impl Draft {
    /// A second clock already uses both ends of the taskbar.
    pub fn left_applies(&self) -> bool {
        !self.second_clock
    }
    /// The path only matters while a click opens a program or document.
    pub fn path_applies(&self) -> bool {
        self.click == ClickChoice::Launch
    }
    /// The calendar's theme and layout only matter while it is chosen.
    pub fn calendar_applies(&self) -> bool {
        self.click == ClickChoice::AppCalendar
    }
    pub fn placement(&self) -> Placement {
        Placement {
            on_left: self.clock_on_left && self.left_applies(),
            second_clock: self.second_clock,
            // The taskbar is at the bottom in the picture: that edge is the same.
            top_of_screen: self.location == ClockLocation::ScreenTop,
            extra_width: self.extra_width().map_or(0, i32::from),
            x_offset: self.x_offset().map_or(0, i32::from),
            y_offset: self.y_offset().map_or(0, i32::from),
            cover_windows_clock: self.cover_windows_clock && self.leaves_windows_clock_place(),
            cover_notifications: self.cover_notifications,
        }
    }
}

impl Problems {
    /// The message under the format.
    pub fn format_message(&self) -> &str {
        self.format
            .as_ref()
            .map(|problem| problem.message.as_str())
            .or(self.fit.as_deref())
            .unwrap_or("")
    }
    /// The message under the font and its size. A clock that does not fit is told
    /// under the format only.
    pub fn font_message(&self) -> &str {
        self.font
            .as_deref()
            .or(self.font_family.as_deref())
            .unwrap_or("")
    }
}

pub const CLOCK_HIDDEN_STATUS: &str = "The clock is hidden on a taskbar because the text does \
    not fit even at 6 pt. Use a shorter format or fewer lines.";

/// The status line: the last action's result, else a notice about the saved data,
/// else a clock that is hidden.
pub fn status_line(action: &str, notice: Option<String>, hidden: bool) -> String {
    if !action.is_empty() {
        action.to_owned()
    } else if let Some(notice) = notice {
        notice
    } else if hidden {
        CLOCK_HIDDEN_STATUS.to_owned()
    } else {
        String::new()
    }
}

// ---- startup -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartupAction {
    Enable,
    Disable,
    Repair,
}

/// What Settings shows of the startup registration.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StartupView {
    pub text: String,
    pub on: bool,
    pub can_toggle: bool,
    pub can_repair: bool,
}

/// `None` is an app that cannot tell where it is running from.
pub fn startup_view(state: Option<Result<StartupState, StartupError>>) -> StartupView {
    match state {
        None => StartupView {
            text: "ElevenClock-rs could not determine where it is running from, so it cannot \
                   manage starting at sign-in."
                .to_owned(),
            ..StartupView::default()
        },
        Some(Ok(state)) => StartupView {
            text: startup::describe(&state),
            // An entry that exists but is stale is still registered: switching it
            // off removes it. One Windows switched off does not start, so it shows
            // as off and switching it on turns it back on.
            on: matches!(state, StartupState::On | StartupState::Stale(_)),
            can_toggle: true,
            can_repair: matches!(
                state,
                StartupState::Stale(
                    Stale::Missing { .. } | Stale::OtherCopy { .. } | Stale::Unrecognised
                )
            ),
        },
        Some(Err(error)) => StartupView {
            text: error.message(),
            ..StartupView::default()
        },
    }
}

/// How a change of the registration went. The log line is the caller's.
pub fn startup_feedback(action: StartupAction, result: &Result<(), StartupError>) -> String {
    let (done, failed) = match action {
        StartupAction::Enable => (
            "Start with Windows is turned on.",
            "Startup was not turned on.",
        ),
        StartupAction::Disable => (
            "Start with Windows is turned off.",
            "Startup was not turned off.",
        ),
        StartupAction::Repair => (
            "The startup entry now starts this copy of ElevenClock-rs.",
            "The startup entry was not repaired.",
        ),
    };
    match result {
        Ok(()) => done.to_owned(),
        Err(error) => format!("{} {failed}", error.message()),
    }
}

// ---- template links and saved clocks -------------------------------------------

/// The words for the registration; `None` is a registry that cannot be read.
pub fn link_sentence(links: Option<Links>) -> &'static str {
    links.map_or(
        "Could not read the template link registration.",
        Links::describe,
    )
}

/// After a change of template links: `done` is `None` when the executable's
/// location is unknown, else whether Windows took the change.
pub fn link_change_status(done: Option<bool>, now: Option<Links>) -> &'static str {
    match done {
        None => "Could not determine this executable's location.",
        Some(done) if done || now == Some(Links::Taken) => link_sentence(now),
        Some(_) => {
            "Could not change template links. Any other program's registration was preserved."
        }
    }
}

pub const TEMPLATE_RECEIVED: &str = "Template received. Select Review template to stage it; \
    your current edits are unchanged.";
pub const TEMPLATE_STAGED: &str =
    "Template staged. Review the format and appearance, then Apply to change the clock.";
pub const DESIGN_STAGED: &str =
    "Template staged, with its calendar. Check the Clock and Calendar pages, then Apply.";
pub const TEMPLATE_BLOCKED: &str =
    "Templates cannot be applied while saved settings are from a newer version.";
pub const LIBRARY_BACK: &str = "Saved clocks are available again.";
pub const LIBRARY_UNREADABLE: &str = "Saved clocks could not be read. Existing data was \
    preserved; sharing and reviewing links are still available.";
pub const SAVED_CLOCK: &str = "Clock saved. The running clock is unchanged until Apply.";
pub const REPLACED_CLOCK: &str =
    "Saved clock replaced. The running clock is unchanged until Apply.";
pub const SAVE_NEEDS_VALID: &str = "Fix the format and font size before saving the clock. Saved \
    clocks must also be readable.";
pub const DELETED_CLOCK: &str = "Saved clock deleted. Your current clock and draft are unchanged.";
pub const CHOOSE_SAVED: &str = "Choose a saved clock first.";
pub const LINK_COPIED: &str = "Template link copied. It includes your format text and font size.";
pub const DESIGN_COPIED: &str = "Template link copied. It includes your format text, font size \
    and calendar. ElevenClock-rs 0.5.0 cannot open it.";
pub const THEME_NOT_SHARED: &str = "The chosen theme file cannot be used, so the link cannot \
    include the calendar. Choose another theme on the Calendar page.";
pub const LINK_NOT_COPIED: &str =
    "Could not copy the link. Select and copy it from the Template link box.";
pub const SHARE_NEEDS_VALID: &str = "Fix the format and font size before sharing a template.";
pub const WEBSITE_URL: &str = "https://tjorim.github.io/ElevenClock-rs/#try";
pub const LINKS_QUESTION: &str = "Turn on template links? Open in ElevenClock-rs on the website \
    then opens this copy. This changes only your Windows account, and you can turn it off in \
    Settings.";

pub fn website_status(opened: bool, links_failed: bool) -> String {
    let mut status = if opened {
        "Opened the website template editor."
    } else {
        "Could not open the website editor."
    }
    .to_owned();
    if links_failed {
        status.push_str(" Template links could not be turned on.");
    }
    status
}

pub fn delete_question(name: &str) -> String {
    format!("Delete the saved clock \"{name}\"? This cannot be undone.")
}

// ---- support and updates -------------------------------------------------------

pub const CHECKING_STATUS: &str = "Checking\u{2026}";
pub const CHECK_FAILED_STATUS: &str = "Couldn't check for updates.";
pub const UPDATE_POLICY_TEXT: &str = "Update checks are turned off by your organization.";
pub const REFRESH_DONE: &str = "Status refreshed.";
pub const REFRESH_TIMED_OUT: &str = "Checking the taskbars took too long. Showing the last \
    known status. Choose Refresh status to try again.";
pub const REFRESH_RUNNING: &str = "Still checking the taskbars.";
pub const REFRESH_STARTED: &str = "Checking the taskbars...";
pub const SHARE_WITH_IT: &str = "Share diagnostics with your IT administrator.";
pub const PROBLEM_URL: &str =
    "https://github.com/tjorim/ElevenClock-rs/issues/new?template=taskbar-clock.yml";
pub const USER_GUIDE_URL: &str = "https://tjorim.github.io/ElevenClock-rs/docs/user-guide/";
pub const THEMES_NOT_OPENED: &str = "Could not open the themes folder.";

pub fn problem_form_status(opened: bool) -> &'static str {
    if opened {
        "Use Copy diagnostics and paste the report into the GitHub form."
    } else {
        "Could not open GitHub. Open ElevenClock-rs Issues in your browser."
    }
}
pub fn user_guide_status(opened: bool) -> &'static str {
    if opened {
        "Opened the user guide in your default browser."
    } else {
        "Could not open the user guide. Visit tjorim.github.io/ElevenClock-rs in your browser."
    }
}
pub fn log_folder_status(opened: bool) -> &'static str {
    if opened {
        "Opened the log folder."
    } else {
        "Could not open the log folder. The newest log lines are in the report text."
    }
}
pub fn releases_status(opened: bool) -> &'static str {
    if opened {
        "Opened GitHub Releases in your default browser."
    } else {
        "Could not open the release page. Try again or visit GitHub Releases in your browser."
    }
}
pub fn release_notes_status(opened: bool) -> &'static str {
    if opened {
        "Opened What's new in your default browser."
    } else {
        "Could not open the What's new page. Try again or visit \
         tjorim.github.io/ElevenClock-rs in your browser."
    }
}

pub const WELCOME_TEXT: &str = "Welcome to ElevenClock-rs. Choose how the clock looks, then \
    select OK. ElevenClock-rs keeps running when you close this window; use its clock or tray \
    menu to exit.";
pub const RUNNING_TEXT: &str = "ElevenClock-rs keeps running after you close this window. \
    Choose Exit to stop it; the Windows clock is never changed.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_that_do_not_apply_are_off_in_the_placement() {
        let mut draft = Draft::from_preferences(&clock_core::Preferences::default());
        draft.cover_windows_clock = true;
        assert!(!draft.placement().cover_windows_clock);
        draft.clock_on_left = true;
        assert!(draft.placement().cover_windows_clock && draft.placement().on_left);
        draft.second_clock = true;
        let placement = draft.placement();
        assert!(!placement.on_left && !placement.cover_windows_clock);
        draft.y_offset = "-7".into();
        assert!(draft.placement().leaves_windows_clock_place());
        draft.y_offset = "x".into();
        assert_eq!(draft.placement().y_offset, 0);
    }

    #[test]
    fn startup_shows_what_windows_holds() {
        let view = |state| startup_view(Some(Ok(state)));
        assert!(view(StartupState::On).on && !view(StartupState::On).can_repair);
        assert!(!view(StartupState::Off).on && view(StartupState::Off).can_toggle);
        assert!(!view(StartupState::DisabledInWindows).on);
        let stale = view(StartupState::Stale(Stale::Unrecognised));
        assert!(stale.on && stale.can_repair);
        assert!(!startup_view(None).can_toggle);
    }
}
