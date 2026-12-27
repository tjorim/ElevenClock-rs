//! The Position page.
use super::{Builder, close_card, drop_row, edit, message, open_card, switch_row};
use crate::settings_window::Id;

/// The values the Position page shows. Each number field comes with its message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PositionData {
    pub displays: String,
    pub on_left: bool,
    /// A second clock already uses both ends of the taskbar.
    pub left_applies: bool,
    pub second_clock: bool,
    pub cover_windows_clock: bool,
    /// Whether a choice can leave the Windows clock's place empty.
    pub cover_applies: bool,
    pub cover_notifications: bool,
    pub location: String,
    pub pin_to_desktop: bool,
    pub extra_width: (String, String),
    pub x_offset: (String, String),
    pub y_offset: (String, String),
}

pub(super) fn page(
    b: &mut Builder<'_>,
    data: &PositionData,
    x: i32,
    mut y: i32,
    width: i32,
) -> i32 {
    let editable = b.editable;
    drop_row(
        b,
        (x, &mut y, width),
        Id::Displays,
        ("Displays", "Where the clock shows.", 's'),
        (&data.displays, editable),
    );
    switch_row(
        b,
        (x, &mut y, width),
        Id::OnLeft,
        (
            "Clock on the left",
            "On a taskbar at the side of the screen: at its top end.",
            'l',
        ),
        (data.on_left, editable && data.left_applies),
    );
    switch_row(
        b,
        (x, &mut y, width),
        Id::SecondClock,
        ("Second clock", "One at each end of the taskbar.", 'o'),
        (data.second_clock, editable),
    );
    switch_row(
        b,
        (x, &mut y, width),
        Id::CoverClock,
        (
            "Cover the Windows clock",
            "When your clock is not in its place.",
            'W',
        ),
        (data.cover_windows_clock, editable && data.cover_applies),
    );
    switch_row(
        b,
        (x, &mut y, width),
        Id::CoverNotifications,
        (
            "Cover the notification area",
            "A click there opens your notifications.",
            'v',
        ),
        (data.cover_notifications, editable),
    );
    drop_row(
        b,
        (x, &mut y, width),
        Id::Location,
        (
            "Clock location",
            "Off the taskbar, the Windows clock stays visible.",
            'i',
        ),
        (&data.location, editable),
    );
    switch_row(
        b,
        (x, &mut y, width),
        Id::Pin,
        (
            "Pin to desktop",
            "A clock off the taskbar stays behind your windows.",
            'P',
        ),
        (data.pin_to_desktop, editable),
    );
    for (id, message_id, title, hint, key, (value, problem)) in [
        (
            Id::ExtraWidth,
            Id::ExtraWidthMessage,
            "Extra width",
            "0 to 200 pixels.",
            'E',
            &data.extra_width,
        ),
        (
            Id::Offset,
            Id::OffsetMessage,
            "Offset",
            "Left or right, \u{2212}200 to 200 pixels. On a side taskbar, along it.",
            'f',
            &data.x_offset,
        ),
        (
            Id::VerticalOffset,
            Id::VerticalOffsetMessage,
            "Vertical offset",
            "Up or down, \u{2212}200 to 200 pixels. On a side taskbar, along it.",
            't',
            &data.y_offset,
        ),
    ] {
        let pad = b.px(14);
        let inner = width - pad * 2;
        let number = b.px(72);
        let card = open_card(b, x, &mut y, width);
        let label = inner - number - b.px(16);
        let tall = b.label((x + pad, y, label), title, hint, Some((key, id)));
        edit(
            b,
            id,
            (x + width - pad - number, y, number),
            1,
            value,
            editable,
        );
        y += tall.max(b.px(32));
        message(b, message_id, (x + pad, &mut y, inner), problem, true);
        close_card(b, card, &mut y);
    }
    y
}
