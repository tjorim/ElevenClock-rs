//! The Clock page: the format, how it looks, and saving and sharing it.
use super::{
    Builder, Kind, Press, button_width, buttons, close_card, edit, heading, message, open_card,
    row, switch_row,
};
use crate::{
    settings_model::FORMAT_PARTS,
    settings_window::{Font, Id},
    theme::Rgb,
    ui::ClientRect,
};
use clock_core::TextAlignment;

/// The values the Clock page shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClockData {
    /// The format editor's text, LF separated.
    pub format: String,
    /// Something in the draft has a part for a second zone.
    pub zone_applies: bool,
    /// What the list of zones shows.
    pub zone: String,
    pub zone_message: String,
    /// The message keeps the settings from being applied.
    pub zone_error: bool,
    /// Day and month names follow the Windows regional format.
    pub windows_names: bool,
    /// Something in the draft writes day or month names.
    pub names_apply: bool,
    pub tooltip: bool,
    /// The tooltip format editor's text, LF separated.
    pub tooltip_format: String,
    pub tooltip_message: String,
    pub size: String,
    /// What "Start from" shows.
    pub start: String,
    /// What the font list shows.
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub alignment: TextAlignment,
    pub text_color: Option<Rgb>,
    pub background: Option<Rgb>,
    pub format_message: String,
    pub font_message: String,
    pub color_warning: String,
    /// The name typed to save the clock under.
    pub save_name: String,
    /// What the list of saved clocks shows.
    pub saved: String,
    pub has_saved: bool,
    /// False while the saved clocks cannot be read.
    pub library: bool,
    pub link: String,
    /// What the link in the field would change; empty without one to review.
    pub link_changes: String,
    /// Whether a copied link carries the calendar too.
    pub include_calendar: bool,
}

/// The Clock page's cards from `y` down; returns where they end.
pub(super) fn page(b: &mut Builder<'_>, data: &ClockData, x: i32, mut y: i32, width: i32) -> i32 {
    let (pad_x, pad_y) = (b.px(14), b.px(10));
    let inner = width - pad_x * 2;
    let editable = b.editable;

    // The format editor, across the card.
    let card = b.widgets.len();
    b.add(
        Id::Card(card as u16),
        Kind::Card,
        ClientRect::new(x, y, width, 0),
        "",
    );
    let top = y;
    y += pad_y;
    y += b.label(
        (x + pad_x, y, inner),
        "Format",
        "Press Enter for a new line.",
        Some(('F', Id::Format)),
    );
    y += b.px(8);
    // Every line in view, between two and eight; a longer format scrolls.
    let lines = data.format.split('\n').count().clamp(2, 8) as i32;
    let tall = b.measure.line(Font::Mono) * lines + b.px(16);
    let editor = b.add(
        Id::Format,
        Kind::Edit { multiline: true },
        ClientRect::new(x + pad_x, y, inner, tall),
        &data.format,
    );
    editor.name = "Format".into();
    editor.enabled = editable;
    y += tall;
    if !data.format_message.is_empty() {
        y += b.px(6);
        let height = b.measure.block(&data.format_message, Font::Small, inner);
        b.add(
            Id::FormatMessage,
            Kind::Message { error: true },
            ClientRect::new(x + pad_x, y, inner, height),
            &data.format_message,
        );
        y += height;
    }
    y += pad_y;
    b.widgets[card].rect.bottom = y;
    debug_assert!(y > top);
    y += b.px(4);

    // A zone's name is long, so its list has the card's width.
    if data.zone_applies {
        let card = open_card(b, x, &mut y, width);
        y += b.label(
            (x + pad_x, y, inner),
            "Second time zone",
            "For the part between %{ and %}.",
            Some(('z', Id::SecondZone)),
        );
        y += b.px(8);
        let widget = b.add(
            Id::SecondZone,
            Kind::DropDown,
            ClientRect::new(x + pad_x, y, inner, b.px(32)),
            &data.zone,
        );
        widget.name = "Second time zone".into();
        widget.enabled = editable;
        y += b.px(32);
        message(
            b,
            Id::ZoneMessage,
            (x + pad_x, &mut y, inner),
            &data.zone_message,
            data.zone_error,
        );
        close_card(b, card, &mut y);
    }

    // Without anything that writes them, the choice is kept but not offered.
    if data.names_apply {
        switch_row(
            b,
            (x, &mut y, width),
            Id::WindowsNames,
            (
                "Use day and month names from Windows",
                "In the clock, its tooltip and the calendar. Off: English.",
                'm',
            ),
            (data.windows_names, editable),
        );
    }

    let drop_width = b.px(230).min(inner);
    let button = b.px(32);
    row(
        b,
        x,
        &mut y,
        width,
        (
            "Start from a preset",
            "Or load one of your saved clocks.",
            Some(('p', Id::StartFrom)),
        ),
        (drop_width, button),
        None,
        |b, x, y| {
            let widget = b.add(
                Id::StartFrom,
                Kind::DropDown,
                ClientRect::new(x, y, drop_width, button),
                &data.start,
            );
            widget.name = "Start from a preset".into();
            widget.enabled = editable;
        },
    );

    // Buttons that insert a part of a format, wrapping over as many lines as needed.
    let card = b.widgets.len();
    b.add(
        Id::Card(card as u16),
        Kind::Card,
        ClientRect::new(x, y, width, 0),
        "",
    );
    y += pad_y;
    y += b.label((x + pad_x, y, inner), "Insert", "", None);
    y += b.px(8);
    let (mut at, chip, gap) = (x + pad_x, b.px(28), b.px(6));
    let chips = FORMAT_PARTS
        .iter()
        .map(|(label, _)| *label)
        .chain(["More\u{2026}"]);
    for (index, label) in chips.enumerate() {
        let more = index == FORMAT_PARTS.len();
        let wide = b.measure.width(label, Font::Small) + b.px(if more { 40 } else { 22 });
        if at + wide > x + pad_x + inner && at > x + pad_x {
            at = x + pad_x;
            y += chip + gap;
        }
        let widget = b.add(
            if more {
                Id::More
            } else {
                Id::Insert(index as u8)
            },
            if more { Kind::DropDown } else { Kind::Chip },
            ClientRect::new(at, y, wide, chip),
            label,
        );
        widget.name = if more {
            "More parts".into()
        } else {
            format!("Insert {}", label.to_lowercase())
        };
        widget.enabled = editable;
        at += wide + gap;
    }
    y += chip + pad_y;
    b.widgets[card].rect.bottom = y;
    y += b.px(4);

    switch_row(
        b,
        (x, &mut y, width),
        Id::Tooltip,
        ("Show a tooltip", "When you point at the clock.", 'o'),
        (data.tooltip, editable),
    );
    if data.tooltip {
        let card = open_card(b, x, &mut y, width);
        y += b.label(
            (x + pad_x, y, inner),
            "Tooltip format",
            "Written like the format above.",
            None,
        );
        y += b.px(8);
        y += edit(
            b,
            Id::TooltipFormat,
            (x + pad_x, y, inner),
            2,
            &data.tooltip_format,
            editable,
        );
        message(
            b,
            Id::TooltipMessage,
            (x + pad_x, &mut y, inner),
            &data.tooltip_message,
            true,
        );
        close_card(b, card, &mut y);
    }

    heading(b, 0, x, &mut y, width, "Look");

    let (size_width, step, unit) = (b.px(52), b.px(24), b.measure.width("pt", Font::Body));
    let number = size_width + step + b.px(6) + unit;
    let gap = b.px(8);
    let font_width = b.px(190).min(inner - number - gap);
    row(
        b,
        x,
        &mut y,
        width,
        (
            "Font family",
            "The size is a maximum: 6 to 24.",
            Some(('y', Id::Font)),
        ),
        (font_width + gap + number, button),
        Some((Id::FontMessage, &data.font_message, true)),
        |b, x, y| {
            let font = b.add(
                Id::Font,
                Kind::DropDown,
                ClientRect::new(x, y, font_width, button),
                &data.font,
            );
            font.name = "Font family".into();
            font.enabled = editable;
            let size_x = x + font_width + gap;
            let size = b.add(
                Id::Size,
                Kind::Edit { multiline: false },
                ClientRect::new(size_x, y, size_width, button),
                &data.size,
            );
            size.name = "Maximum font size in points".into();
            size.enabled = editable;
            size.access = Some(('s', Id::Size));
            for (id, up, name, top, high) in [
                (Id::SizeUp, true, "Increase the font size", y, button / 2),
                (
                    Id::SizeDown,
                    false,
                    "Decrease the font size",
                    y + button / 2,
                    button - button / 2,
                ),
            ] {
                let widget = b.add(
                    id,
                    Kind::Step { up },
                    ClientRect::new(size_x + size_width + b.px(2), top, step, high),
                    "",
                );
                widget.name = name.into();
                widget.enabled = editable;
            }
            let line = b.measure.line(Font::Body);
            b.add(
                Id::Label(u16::MAX),
                Kind::Text {
                    font: Font::Body,
                    dim: true,
                },
                ClientRect::new(
                    x + font_width + gap + number - unit,
                    y + (button - line) / 2,
                    unit,
                    line,
                ),
                "pt",
            );
        },
    );

    let box_size = b.px(18);
    let check_width =
        |b: &Builder<'_>, label: &str| box_size + b.px(8) + b.measure.width(label, Font::Body);
    let (bold, italic) = (check_width(b, "Bold"), check_width(b, "Italic"));
    let between = b.px(20);
    row(
        b,
        x,
        &mut y,
        width,
        ("Style", "", None),
        (bold + between + italic, button),
        None,
        |b, x, y| {
            for (id, label, key, on, left, wide) in [
                (Id::Bold, "Bold", 'B', data.bold, x, bold),
                (
                    Id::Italic,
                    "Italic",
                    'I',
                    data.italic,
                    x + bold + between,
                    italic,
                ),
            ] {
                let widget = b.add(
                    id,
                    Kind::Check,
                    ClientRect::new(left, y, wide, button),
                    label,
                );
                widget.on = on;
                widget.enabled = editable;
                widget.access = Some((key, id));
            }
        },
    );

    let segment = b.px(68);
    row(
        b,
        x,
        &mut y,
        width,
        (
            "Alignment",
            "",
            Some(('g', Id::Align(TextAlignment::Center))),
        ),
        (segment * 3, button),
        None,
        |b, x, y| {
            for (index, (alignment, label)) in [
                (TextAlignment::Left, "Left"),
                (TextAlignment::Center, "Center"),
                (TextAlignment::Right, "Right"),
            ]
            .into_iter()
            .enumerate()
            {
                let widget = b.add(
                    Id::Align(alignment),
                    Kind::Segment,
                    ClientRect::new(x + segment * index as i32, y, segment, button),
                    label,
                );
                widget.on = data.alignment == alignment;
                widget.enabled = editable;
            }
        },
    );

    let (swatch, switch, between) = (b.px(30), b.px(40), b.px(12));
    for (title, hint, key, color, swatch_id, switch_id, pick, message) in [
        (
            "Custom text color",
            "Off: black or white, to suit the background.",
            'u',
            data.text_color,
            Id::TextColor,
            Id::TextColorSwitch,
            "Choose the text color",
            "",
        ),
        (
            "Custom background",
            "Off: the color of the taskbar.",
            'k',
            data.background,
            Id::Background,
            Id::BackgroundSwitch,
            "Choose the background color",
            data.color_warning.as_str(),
        ),
    ] {
        row(
            b,
            x,
            &mut y,
            width,
            (title, hint, Some((key, switch_id))),
            (swatch + between + switch, button),
            Some((Id::ColorMessage, message, false)),
            |b, x, y| {
                // No color of its own: nothing to show or to choose.
                if let Some(color) = color {
                    let widget = b.add(
                        swatch_id,
                        Kind::Swatch(color),
                        ClientRect::new(x, y, swatch, button),
                        "",
                    );
                    widget.name = pick.into();
                    widget.enabled = editable;
                }
                let widget = b.add(
                    switch_id,
                    Kind::Switch,
                    ClientRect::new(x + swatch + between, y, switch, button),
                    "",
                );
                widget.name = title.into();
                widget.on = color.is_some();
                widget.enabled = editable;
            },
        );
    }

    heading(b, 1, x, &mut y, width, "Save and share");
    save_and_share(b, data, x, y, width)
}

/// Saved clocks and template links. The next option of a template goes with
/// these.
fn save_and_share(b: &mut Builder<'_>, data: &ClockData, x: i32, mut y: i32, width: i32) -> i32 {
    let pad_x = b.px(14);
    let inner = width - pad_x * 2;
    let editable = b.editable;

    let card = open_card(b, x, &mut y, width);
    y += b.label(
        (x + pad_x, y, inner),
        "Save this clock as",
        "Keeps the format and font size, and replaces a clock of the same name.",
        Some(('e', Id::SaveName)),
    );
    y += b.px(8);
    let save = button_width(b, "Save");
    let field = inner - save - b.px(8);
    edit(
        b,
        Id::SaveName,
        (x + pad_x, y, field),
        1,
        &data.save_name,
        true,
    );
    let widget = b.add(
        Id::Save,
        Kind::Button,
        ClientRect::new(x + pad_x + field + b.px(8), y, save, b.px(32)),
        "Save",
    );
    widget.enabled = data.library;
    y += b.px(32);
    close_card(b, card, &mut y);

    let (drop, delete, gap) = (
        b.px(200).min(inner - button_width(b, "Delete") - b.px(8)),
        button_width(b, "Delete"),
        b.px(8),
    );
    let button = b.px(32);
    row(
        b,
        x,
        &mut y,
        width,
        (
            "Saved clocks",
            "To load one, use Start from a preset.",
            Some(('l', Id::SavedList)),
        ),
        (drop + gap + delete, button),
        None,
        |b, x, y| {
            let widget = b.add(
                Id::SavedList,
                Kind::DropDown,
                ClientRect::new(x, y, drop, button),
                &data.saved,
            );
            widget.name = "Saved clocks".into();
            widget.enabled = data.has_saved;
            let widget = b.add(
                Id::Delete,
                Kind::Button,
                ClientRect::new(x + drop + gap, y, delete, button),
                "Delete",
            );
            widget.access = Some(('D', Id::Delete));
            widget.enabled = data.has_saved;
        },
    );

    let card = open_card(b, x, &mut y, width);
    y += b.label(
        (x + pad_x, y, inner),
        "Share",
        "A link holds your format, with any text in it, and the font size.",
        None,
    );
    y += b.px(8);
    let (box_size, button) = (b.px(18), b.px(32));
    let label = "Include the calendar";
    let wide = (box_size + b.px(8) + b.measure.width(label, Font::Body)).min(inner);
    let widget = b.add(
        Id::IncludeCalendar,
        Kind::Check,
        ClientRect::new(x + pad_x, y, wide, button),
        label,
    );
    widget.on = data.include_calendar;
    widget.access = Some(('n', Id::IncludeCalendar));
    y += button;
    let text =
        "Adds its view, spacing, parts and colors. ElevenClock-rs 0.5.0 cannot open such a link.";
    let tall = b.measure.block(text, Font::Small, inner);
    b.add(
        Id::Label(b.widgets.len() as u16),
        Kind::Text {
            font: Font::Small,
            dim: true,
        },
        ClientRect::new(x + pad_x, y, inner, tall),
        text,
    );
    y += tall + b.px(8);
    buttons(
        b,
        (x + pad_x, &mut y, inner),
        &[
            Press::new(Id::Share, "Copy share link", 'h', true),
            Press::new(Id::Website, "Website editor", 'W', true),
        ],
    );
    close_card(b, card, &mut y);

    let card = open_card(b, x, &mut y, width);
    y += b.label(
        (x + pad_x, y, inner),
        "Template link",
        "Paste a shared link. Nothing changes until you choose Apply.",
        Some(('T', Id::Link)),
    );
    y += b.px(8);
    y += edit(b, Id::Link, (x + pad_x, y, inner), 1, &data.link, true);
    message(
        b,
        Id::LinkChanges,
        (x + pad_x, &mut y, inner),
        &data.link_changes,
        false,
    );
    y += b.px(8);
    buttons(
        b,
        (x + pad_x, &mut y, inner),
        &[Press::new(Id::Review, "Review template", 'v', editable)],
    );
    close_card(b, card, &mut y);
    y
}
