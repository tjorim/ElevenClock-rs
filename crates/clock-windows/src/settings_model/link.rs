//! What a received share link does to a draft: the words that say it before
//! **Review template**, and how the theme of a design takes part in Apply.
use super::{ClickChoice, Draft, SPACINGS, VIEWS};
use crate::calendar::themes::{self, Scan};
use clock_core::{
    BuiltInTheme, CalendarTheme,
    design::{SharedDesign, SharedTheme},
    theme::CustomTheme,
};

/// Whether the draft's theme is a file that already says what `theme` says.
fn has_colors(draft: &Draft, theme: &CustomTheme, scan: Option<&Scan>) -> bool {
    match (&draft.new_theme, &draft.calendar_theme) {
        (Some(pending), _) => pending == theme,
        (None, CalendarTheme::File(chosen)) => scan.is_some_and(|scan| {
            scan.themes
                .iter()
                .any(|(file, found)| file == chosen && *found == theme.clone().into())
        }),
        (None, _) => false,
    }
}

/// Put a design in the draft. The clock is always taken; the calendar only
/// from a link that has one.
pub(super) fn stage(draft: &mut Draft, design: &SharedDesign, scan: Option<&Scan>) {
    draft.format = design.clock().format().into();
    draft.font_size = design.clock().font_size_pt().to_string();
    let Some(calendar) = design.calendar() else {
        return;
    };
    draft.calendar_options = calendar.options;
    match &calendar.theme {
        SharedTheme::FollowWindows => {
            draft.calendar_theme = CalendarTheme::FollowWindows;
            draft.new_theme = None;
        }
        SharedTheme::BuiltIn(theme) => {
            draft.calendar_theme = CalendarTheme::BuiltIn(*theme);
            draft.new_theme = None;
        }
        SharedTheme::Custom(theme) => {
            // A file that is already chosen and says the same stays chosen.
            if !has_colors(draft, theme, scan) {
                draft.new_theme = Some(theme.clone());
            }
        }
    }
}

/// The calendar theme of the draft as a link carries it. `None` for a theme file
/// that cannot be read.
pub fn shared_theme(draft: &Draft, scan: Option<&Scan>) -> Option<SharedTheme> {
    if let Some(theme) = &draft.new_theme {
        return Some(SharedTheme::Custom(theme.clone()));
    }
    match &draft.calendar_theme {
        CalendarTheme::FollowWindows => Some(SharedTheme::FollowWindows),
        CalendarTheme::BuiltIn(theme) => Some(SharedTheme::BuiltIn(*theme)),
        CalendarTheme::File(chosen) => scan?
            .themes
            .iter()
            .find(|(file, _)| file == chosen)
            .and_then(|(_, theme)| themes::custom_theme(theme))
            .map(SharedTheme::Custom),
    }
}

fn label<T: PartialEq>(list: &[(T, &'static str)], value: &T) -> &'static str {
    list.iter()
        .find(|(of, _)| of == value)
        .map_or("", |(_, label)| label)
}

/// A format on one line.
fn quoted(format: &str) -> String {
    format!("\u{201c}{}\u{201d}", format.replace('\n', " / "))
}

fn built_in_name(theme: BuiltInTheme) -> String {
    theme.name().to_owned()
}

/// One line for each setting the link would change, compared with `draft`.
/// `theme_now` is what the draft's theme is called.
pub fn link_changes(
    draft: &Draft,
    design: &SharedDesign,
    theme_now: &str,
    scan: Option<&Scan>,
) -> String {
    let mut changes = Vec::new();
    let mut change = |what: &str, from: &str, to: &str| {
        if from != to {
            changes.push(format!("{what}: {from} becomes {to}."));
        }
    };
    let clock = design.clock();
    if draft.format != clock.format() {
        change("Format", &quoted(&draft.format), &quoted(clock.format()));
    }
    let size = clock.font_size_pt();
    if draft.font_size.trim().parse() != Ok(size) {
        change(
            "Font size",
            &format!("{} pt", draft.font_size.trim()),
            &format!("{size} pt"),
        );
    }
    let mut calendar_changes = false;
    if let Some(calendar) = design.calendar() {
        let before = changes.len();
        let mut change = |what: &str, from: &str, to: &str| {
            if from != to {
                changes.push(format!("{what}: {from} becomes {to}."));
            }
        };
        let (old, new) = (draft.calendar_options, calendar.options);
        change(
            "Calendar view",
            label(&VIEWS, &old.view),
            label(&VIEWS, &new.view),
        );
        change(
            "Calendar spacing",
            label(&SPACINGS, &old.spacing),
            label(&SPACINGS, &new.spacing),
        );
        let shown = |hidden: bool| if hidden { "hidden" } else { "shown" };
        for (what, old, new) in [
            ("Week numbers", old.hide_week_numbers, new.hide_week_numbers),
            ("Today button", old.hide_today, new.hide_today),
            (
                "Selected day and Copy",
                old.hide_selected_day,
                new.hide_selected_day,
            ),
        ] {
            change(what, shown(old), shown(new));
        }
        let theme = match &calendar.theme {
            SharedTheme::FollowWindows => (draft.new_theme.is_some()
                || draft.calendar_theme != CalendarTheme::FollowWindows)
                .then(|| themes::FOLLOW_LABEL.to_owned()),
            SharedTheme::BuiltIn(theme) => (draft.new_theme.is_some()
                || draft.calendar_theme != CalendarTheme::BuiltIn(*theme))
            .then(|| built_in_name(*theme)),
            SharedTheme::Custom(theme) => (!has_colors(draft, theme, scan)).then(|| {
                format!(
                    "\u{201c}{}\u{201d}, colors from the link, kept as a theme file",
                    theme.name()
                )
            }),
        };
        if let Some(theme) = theme {
            changes.push(format!("Calendar theme: {theme_now} becomes {theme}."));
        }
        calendar_changes = changes.len() > before;
    }
    if changes.is_empty() {
        return "This link changes nothing.".to_owned();
    }
    let mut text = format!("This link would change:\n{}", changes.join("\n"));
    if calendar_changes && draft.click != ClickChoice::AppCalendar {
        text.push_str(
            "\nYou see the calendar changes once a click opens the ElevenClock calendar \
             (Calendar page).",
        );
    }
    text
}
