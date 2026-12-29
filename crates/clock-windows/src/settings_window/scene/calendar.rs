//! The Calendar page: what a click does, and the ElevenClock calendar.
use super::{
    Builder, Kind, Press, buttons, close_card, drop_row, edit, heading, message, open_card,
    reopen_card, switch_row,
};
use crate::settings_window::{Font, Id};

/// The values the Calendar page shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarData {
    pub click: String,
    /// A click opens a program or document.
    pub launch: bool,
    /// Something opens the ElevenClock calendar, so its settings apply.
    pub calendar: bool,
    /// A click on the clock opens it, and so not the Windows notifications.
    pub replaces_notifications: bool,
    pub path: String,
    pub path_message: String,
    pub view: String,
    pub spacing: String,
    pub theme: String,
    /// What is wrong with the chosen theme or a theme file, or how to add one.
    pub theme_notice: String,
    pub theme_problem: bool,
    pub week_numbers: bool,
    pub today_button: bool,
    pub selected_day: bool,
}

pub(super) fn page(
    b: &mut Builder<'_>,
    data: &CalendarData,
    x: i32,
    mut y: i32,
    width: i32,
) -> i32 {
    let editable = b.editable;
    // Without the clock's own tray icon nothing tells of a failure.
    let hint = if b.contained {
        "The same for every clock."
    } else {
        "The same for every clock. If a program cannot be opened, the tray icon tells you."
    };
    let pad = b.px(14);
    let inner = width - pad * 2;

    drop_row(
        b,
        (x, &mut y, width),
        Id::Click,
        ("When you click the clock", hint, 'l'),
        (&data.click, editable),
    );
    if data.replaces_notifications {
        let card = open_card(b, x, &mut y, width);
        let text = "A click then no longer opens Windows notifications. Press Win+N to open them.";
        let tall = b.measure.block(text, Font::Small, inner);
        b.add(
            Id::Label(b.widgets.len() as u16),
            Kind::Text {
                font: Font::Small,
                dim: true,
            },
            crate::ui::ClientRect::new(x + pad, y, inner, tall),
            text,
        );
        y += tall;
        close_card(b, card, &mut y);
    }
    if data.launch {
        let card = open_card(b, x, &mut y, width);
        y += b.label(
            (x + pad, y, inner),
            "Program or document path",
            "",
            Some(('h', Id::Path)),
        );
        y += b.px(8);
        y += edit(b, Id::Path, (x + pad, y, inner), 1, &data.path, editable);
        message(
            b,
            Id::PathMessage,
            (x + pad, &mut y, inner),
            &data.path_message,
            true,
        );
        y += b.px(8);
        buttons(
            b,
            (x + pad, &mut y, inner),
            &[Press::new(Id::Browse, "Browse\u{2026}", 'B', editable)],
        );
        close_card(b, card, &mut y);
    }

    heading(b, 0, x, &mut y, width, "ElevenClock calendar");
    let on = editable && data.calendar;
    for (id, title, hint, key, value) in [
        (Id::View, "View", "", 'V', &data.view),
        (Id::Spacing, "Spacing", "", 'p', &data.spacing),
    ] {
        drop_row(b, (x, &mut y, width), id, (title, hint, key), (value, on));
    }
    // One card: the theme, where theme files go, and what is wrong with them.
    let card = b.widgets.len();
    drop_row(
        b,
        (x, &mut y, width),
        Id::Theme,
        ("Theme", "", 't'),
        (&data.theme, on),
    );
    reopen_card(b, &mut y);
    buttons(
        b,
        (x + pad, &mut y, inner),
        &[Press::new(
            Id::ThemesFolder,
            "Open themes folder",
            'f',
            true,
        )],
    );
    message(
        b,
        Id::ThemeMessage,
        (x + pad, &mut y, inner),
        &data.theme_notice,
        data.theme_problem,
    );
    close_card(b, card, &mut y);
    for (id, title, key, set) in [
        (Id::WeekNumbers, "Show week numbers", 'w', data.week_numbers),
        (Id::TodayButton, "Show Today button", 'y', data.today_button),
        (
            Id::SelectedDay,
            "Show selected day and Copy",
            'd',
            data.selected_day,
        ),
    ] {
        switch_row(b, (x, &mut y, width), id, (title, "", key), (set, on));
    }
    y
}
