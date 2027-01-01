//! The guide of the program that contains the clock: one page of it at a time, with Back
//! and Next below it instead of the page list and the footer of Settings.
use super::{
    Area, Builder, ControlScene, Id, Kind, PREVIEW_HEIGHT, PageData, Pane, Press,
    RAISED_PREVIEW_HEIGHT, Scene, Scroll, Title, button_width, buttons, close_card, container,
    drop_row, edit, message, open_card, place_calendar, preview_name, preview_taskbar, row,
    switch_row, taskbar_height,
};
use crate::{
    container::{Part, Step},
    settings_window::{Font, Question},
    ui::ClientRect,
};

/// The client size of a window that opens for the guide, in 96-DPI units.
pub const PREFERRED_GUIDE_SIZE: (i32, i32) = (680, 680);
/// The widest its text and controls get.
const COLUMN: i32 = 640;
const BAR_PREVIEW_HEIGHT: i32 = 84;
/// The calendar has to be readable here, so it gets more room than in Settings.
const CALENDAR_HEIGHT: i32 = 360;
const LEAST_CALENDAR_HEIGHT: i32 = 220;

/// What a page of the guide shows besides what the program said.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GuideData {
    pub step: Step,
    /// How many steps are counted.
    pub of: u8,
    pub first: bool,
    pub last: bool,
    /// The clock is on, so that it can be set up.
    pub clock_on: bool,
    /// The answer to each question; `None` while the format itself shows.
    pub answers: Option<[(Question, String); 4]>,
    pub time_shows: bool,
    pub seconds: bool,
    pub format: String,
    pub format_message: String,
    /// A click opens the ElevenClock calendar.
    pub calendar: bool,
    /// What a click does without it.
    pub calendar_hint: String,
    pub view: String,
    pub startup: bool,
    pub startup_can_change: bool,
    /// Why it cannot be changed, or was not.
    pub startup_message: String,
}

impl GuideData {
    /// The page is about what the clock shows.
    pub fn asks(&self) -> bool {
        self.step.parts.contains(&Part::Questions)
    }
}

fn title(question: Question) -> Title<'static> {
    match question {
        Question::Time => ("Time", "", 't'),
        Question::Week => ("Week", "", 'w'),
        Question::Weekday => ("Day of the week", "", 'd'),
        Question::Date => ("Date", "", 'e'),
    }
}

/// Text without a border, which cannot be pressed.
fn plain(b: &mut Builder<'_>, (x, y, width): (i32, i32, i32), name: &str, what: &str) -> i32 {
    let mut tall = 0;
    for (text, font, dim) in [(name, Font::Heading, false), (what, Font::Small, true)] {
        if text.is_empty() {
            continue;
        }
        let height = b.measure.block(text, font, width);
        let id = Id::Label(b.widgets.len() as u16);
        let rect = ClientRect::new(x, y + tall, width, height);
        b.add(id, Kind::Text { font, dim }, rect, text);
        tall += height + b.px(2);
    }
    tall
}

fn tips(b: &mut Builder<'_>, (x, y, width): (i32, &mut i32, i32), all: &[(String, String)]) {
    let gap = b.px(24);
    let columns = if width >= b.px(440) { 2 } else { 1 };
    let wide = (width - gap * (columns - 1)) / columns;
    for line in all.chunks(columns as usize) {
        let mut tall = 0;
        for (at, (name, what)) in (0..).zip(line) {
            tall = tall.max(plain(b, (x + (wide + gap) * at, *y, wide), name, what));
        }
        *y += tall + b.px(12);
    }
}

/// The page with its pictures placed, and the calendar scaled to fit its own.
struct Placed {
    preview: Option<usize>,
    calendar: Option<(usize, u32)>,
}

fn picture(b: &mut Builder<'_>, data: &PageData, place: ClientRect) -> usize {
    let widget = b.add(Id::Preview, Kind::Preview, place, "");
    widget.name = preview_name(&data.preview);
    b.widgets.len() - 1
}

fn parts(
    b: &mut Builder<'_>,
    data: &PageData,
    guide: &GuideData,
    (x, y, width): (i32, &mut i32, i32),
    room: i32,
) -> Placed {
    let mut placed = Placed {
        preview: None,
        calendar: None,
    };
    let editable = b.editable && guide.clock_on;
    let mut links = 0;
    for part in &guide.step.parts {
        match part {
            Part::Row(row) => *y = container::page(b, [row], x, *y, width),
            Part::Clock => {
                let placement = data.preview.placement;
                let raised = placement.top_of_screen || placement.y_offset != 0;
                let height = b.px(if raised {
                    RAISED_PREVIEW_HEIGHT
                } else {
                    PREVIEW_HEIGHT
                });
                placed.preview = Some(picture(b, data, ClientRect::new(x, *y, width, height)));
                *y += height + b.px(10);
            }
            Part::Questions => questions(b, guide, (x, y, width), editable),
            Part::Calendar => {
                // Whatever the rows below it leave, as long as it can be read.
                let height = (room - b.px(190))
                    .min(b.px(CALENDAR_HEIGHT))
                    .max(b.px(LEAST_CALENDAR_HEIGHT));
                let rect = ClientRect::new(x, *y, width, height);
                placed.preview = Some(picture(b, data, rect));
                if let Some(calendar) = data.preview.calendar.as_deref() {
                    let left = data.preview.placement.on_left;
                    let (rect, scaled) = place_calendar(calendar, rect, left, b.dpi);
                    b.add(Id::CalendarPreview, Kind::Preview, rect, "").name =
                        calendar.name.clone();
                    placed.calendar = Some((b.widgets.len() - 1, scaled));
                }
                *y += height + b.px(10);
                switch_row(
                    b,
                    (x, y, width),
                    Id::GuideCalendar,
                    ("Pop up this calendar", &guide.calendar_hint, 'p'),
                    (guide.calendar, editable),
                );
                drop_row(
                    b,
                    (x, y, width),
                    Id::View,
                    ("Layout", "", 'l'),
                    (&guide.view, editable),
                );
            }
            Part::Startup => {
                switch_row(
                    b,
                    (x, y, width),
                    Id::GuideStartup,
                    ("Start with Windows", "", 's'),
                    (guide.startup, guide.startup_can_change),
                );
                let said = &guide.startup_message;
                message(b, Id::StartupMessage, (x, y, width), said, false);
                if !said.is_empty() {
                    *y += b.px(8);
                }
            }
            Part::Bar {
                text,
                background,
                color,
                stripe,
            } => {
                let height = b.px(BAR_PREVIEW_HEIGHT);
                let kind = Kind::BarPicture {
                    background: *background,
                    color: *color,
                    stripe: *stripe,
                };
                let id = Id::Label(b.widgets.len() as u16);
                let widget = b.add(id, kind, ClientRect::new(x, *y, width, height), text);
                widget.name = format!("Picture of the bar: {text}");
                *y += height + b.px(10);
            }
            Part::Text(name, what) => {
                *y += b.px(4);
                *y += plain(b, (x, *y, width), name, what) + b.px(14);
            }
            Part::Tips(all) => tips(b, (x, y, width), all),
            Part::Note(text) => {
                *y += b.px(4);
                *y += plain(b, (x, *y, width), "", text) + b.px(4);
            }
            Part::Link { title, hint, .. } => {
                let id = Id::GuideLink(links);
                links += 1;
                let size = (button_width(b, "Open"), b.px(32));
                let place = (title.as_str(), hint.as_str(), None);
                row(b, x, y, width, place, size, None, |b, x, y| {
                    let rect = ClientRect::new(x, y, size.0, size.1);
                    b.add(id, Kind::Button, rect, "Open").name = format!("Open {title}");
                });
            }
        }
    }
    placed
}

fn questions(
    b: &mut Builder<'_>,
    guide: &GuideData,
    (x, y, width): (i32, &mut i32, i32),
    enabled: bool,
) {
    let pad = b.px(14);
    let inner = width - pad * 2;
    let other = if let Some(answers) = &guide.answers {
        for (question, answer) in answers {
            let id = Id::Question(*question);
            drop_row(b, (x, y, width), id, title(*question), (answer, enabled));
            if *question == Question::Time {
                switch_row(
                    b,
                    (x, y, width),
                    Id::GuideSeconds,
                    ("Show seconds", "", 'o'),
                    (guide.seconds, enabled && guide.time_shows),
                );
            }
        }
        "Write it myself\u{2026}"
    } else {
        let card = open_card(b, x, y, width);
        let hint = "%H is the hour and %M the minute. Press Enter for a new line.";
        let access = Some(('f', Id::Format));
        *y += b.label((x + pad, *y, inner), "Format", hint, access) + b.px(8);
        let lines = guide.format.split('\n').count().clamp(3, 8) as i32;
        let place = (x + pad, *y, inner);
        *y += edit(b, Id::Format, place, lines, &guide.format, enabled);
        let place = (x + pad, &mut *y, inner);
        message(b, Id::FormatMessage, place, &guide.format_message, true);
        close_card(b, card, y);
        "Use the questions instead"
    };
    *y += b.px(4);
    let press = Press::new(Id::GuideWrite, other, 'i', enabled);
    buttons(b, (x, y, width), &[press]);
    *y += b.px(8);
}

pub(super) fn layout(
    mut b: Builder<'_>,
    data: &PageData,
    guide: &GuideData,
    size: (i32, i32),
    scroll: Scroll,
) -> Scene {
    let (width, height) = size;
    let margin = b.px(20);
    let column = (width - margin * 2).min(b.px(COLUMN));
    let x = (width - column) / 2;

    // How far along it is, always in view.
    let mut y = b.px(14);
    let bar = ClientRect::new(x, y, column, b.px(4));
    let step = format!("Step {} of {}", guide.step.number, guide.of);
    let kind = Kind::Progress {
        at: guide.step.number,
        of: guide.of,
    };
    b.add(Id::GuideProgress, kind, bar, "")
        .name
        .clone_from(&step);
    y += b.px(10);
    let tall = b.measure.line(Font::Small);
    let kind = Kind::Text {
        font: Font::Small,
        dim: true,
    };
    let place = ClientRect::new(x, y, column, tall);
    // Said when it changes, together with what the page is about.
    b.add(Id::GuideStep, kind, place, &step).name = format!("{step}: {}", guide.step.title);
    let top = y + tall + b.px(8);

    let (button, pad) = (b.px(32), b.px(14));
    let status = if data.status.is_empty() {
        0
    } else {
        b.measure.block(&data.status, Font::Small, column) + b.px(8)
    };
    let footer_top = height - button - pad * 2 - status;
    let viewport = ClientRect {
        left: 0,
        top,
        right: width,
        bottom: footer_top,
    };

    let start = b.widgets.len();
    b.area = Area::Page;
    let mut y = top + b.px(4);
    let tall = b.measure.block(&guide.step.title, Font::Title, column);
    let place = ClientRect::new(x, y, column, tall);
    b.add(Id::GuideTitle, Kind::Heading, place, &guide.step.title);
    y += tall + b.px(4);
    let tall = b.measure.block(&guide.step.text, Font::Body, column);
    let kind = Kind::Text {
        font: Font::Body,
        dim: true,
    };
    let id = Id::Label(b.widgets.len() as u16);
    let place = ClientRect::new(x, y, column, tall);
    b.add(id, kind, place, &guide.step.text);
    y += tall + b.px(12);
    let room = viewport.bottom - y;
    let placed = parts(&mut b, data, guide, (x, &mut y, column), room);

    let max_scroll = (y + b.px(4) - viewport.bottom).max(0);
    let scroll = scroll.page.clamp(0, max_scroll);
    for widget in &mut b.widgets[start..] {
        widget.rect.top -= scroll;
        widget.rect.bottom -= scroll;
    }

    b.area = Area::Fixed;
    if status > 0 {
        let place = ClientRect::new(x, footer_top + b.px(8), column, status - b.px(8));
        b.add(Id::Status, Kind::Status, place, &data.status);
    }
    let top = height - pad - button;
    let (back, back_label, key) = if guide.first {
        (Id::Cancel, "Maybe later", 'm')
    } else {
        (Id::GuideBack, "Back", 'b')
    };
    let (next, next_key) = match (guide.first, guide.last) {
        (true, _) => ("Get started", 'g'),
        (_, true) => ("Finish", 'f'),
        _ => ("Next", 'n'),
    };
    // Next comes first: it is what Enter presses and where the keyboard starts.
    let wide = button_width(&b, next);
    let place = ClientRect::new(x + column - wide, top, wide, button);
    b.add(Id::Ok, Kind::Primary, place, next).access = Some((next_key, Id::Ok));
    let wide = button_width(&b, back_label);
    let place = ClientRect::new(x, top, wide, button);
    b.add(back, Kind::Button, place, back_label).access = Some((key, back));

    let nowhere = ClientRect::new(x, -taskbar_height(b.dpi), column, 0);
    let preview = placed.preview.map_or(nowhere, |at| b.widgets[at].rect);
    let taskbar = preview_taskbar(&data.preview, preview, b.dpi);
    let calendar = placed
        .calendar
        .map(|(at, scaled)| (b.widgets[at].rect, scaled));
    Scene {
        controls: ControlScene {
            size,
            dpi: b.dpi,
            widgets: b.widgets,
            page: Pane {
                viewport,
                scroll,
                max_scroll,
            },
            list: None,
            beside: false,
        },
        clock: taskbar.clock,
        second_clock: taskbar.second_clock,
        windows_clock: taskbar.windows_clock,
        tray: taskbar.tray,
        tooltip: None,
        calendar,
    }
}
