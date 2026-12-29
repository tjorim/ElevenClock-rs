//! A page of the program that contains the clock.
use super::{
    Area, Builder, Kind, LABEL_WIDTH, Pane, Press, button_width, buttons, close_card, drop_row,
    edit, heading, message, open_card, row, switch_row,
};
use crate::{
    container::{List, Row, Setting},
    settings_window::{Font, Id},
    ui::ClientRect,
};

pub(super) fn page<'a>(
    b: &mut Builder<'_>,
    rows: impl IntoIterator<Item = &'a Row>,
    x: i32,
    mut y: i32,
    width: i32,
) -> i32 {
    for (at, item) in (0..).zip(rows) {
        let added = b.widgets.len();
        match item {
            // The Clock page has two headings of its own above a program's rows.
            Row::Heading(text) => heading(b, at + 2, x, &mut y, width, text),
            Row::Switch { of, on } => switch_row(
                b,
                (x, &mut y, width),
                Id::Container(of.id),
                (&of.title, &of.hint, of.key.unwrap_or_default()),
                (*on, of.enabled),
            ),
            Row::Choice {
                of,
                choices,
                selected,
            } => {
                let value = selected.and_then(|at| choices.get(at));
                drop_row(
                    b,
                    (x, &mut y, width),
                    Id::Container(of.id),
                    (&of.title, &of.hint, of.key.unwrap_or_default()),
                    (value.map_or("", String::as_str), of.enabled),
                );
            }
            Row::Color { of, color } => {
                let size = (b.px(30), b.px(32));
                plain(b, of, (x, &mut y, width), size, None, |b, rect| {
                    let widget = b.add(Id::Container(of.id), Kind::Swatch(*color), rect, "");
                    widget.name.clone_from(&of.title);
                    widget.enabled = of.enabled;
                });
            }
            Row::Text {
                of,
                text,
                wide: true,
                message: problem,
            } => {
                let pad = b.px(14);
                let inner = width - pad * 2;
                let id = Id::ContainerText(of.id);
                let card = open_card(b, x, &mut y, width);
                y += b.label(
                    (x + pad, y, inner),
                    &of.title,
                    &of.hint,
                    of.key.map(|key| (key, id)),
                );
                y += b.px(8);
                y += edit(b, id, (x + pad, y, inner), 1, text, of.enabled);
                name_edit(b, of);
                let problem_id = Id::ContainerMessage(of.id);
                message(b, problem_id, (x + pad, &mut y, inner), problem, true);
                close_card(b, card, &mut y);
            }
            Row::Text {
                of, text, message, ..
            } => {
                let size = (b.px(230).min(width - b.px(28)), b.px(32));
                let problem = Some((Id::ContainerMessage(of.id), message.as_str(), true));
                plain(b, of, (x, &mut y, width), size, problem, |b, rect| {
                    let place = (rect.left, rect.top, rect.width());
                    edit(b, Id::ContainerText(of.id), place, 1, text, of.enabled);
                    name_edit(b, of);
                });
            }
            Row::Button { of, label } => {
                let id = Id::Container(of.id);
                let size = (button_width(b, label), b.px(32));
                // The key is a letter of the button, not of the title.
                let unkeyed = Setting {
                    key: None,
                    ..of.clone()
                };
                plain(b, &unkeyed, (x, &mut y, width), size, None, |b, rect| {
                    let widget = b.add(id, Kind::Button, rect, label);
                    widget.access = of.key.map(|key| (key, id));
                    widget.enabled = of.enabled;
                });
            }
            Row::Buttons(all) => {
                y += b.px(4);
                presses(b, (x, &mut y, width), all);
                y += b.px(8);
            }
            Row::Facts(all) => {
                let card = open_card(b, x, &mut y, width);
                facts(b, (x + b.px(14), &mut y, width - b.px(28)), all);
                close_card(b, card, &mut y);
            }
        }
        for widget in &mut b.widgets[added..] {
            widget.access = widget.access.filter(|(key, _)| *key != char::default());
        }
    }
    y
}

/// Names in a column on the left with their explanations beside them, or above them where
/// that would be too narrow.
fn facts(b: &mut Builder<'_>, (x, y, width): (i32, &mut i32, i32), all: &[(String, String)]) {
    let gap = b.px(16);
    let names = (width * 2 / 5).min(b.px(190));
    let beside = width >= b.px(LABEL_WIDTH) * 2;
    let text = |b: &mut Builder<'_>, (x, y, width): (i32, i32, i32), dim: bool, text: &str| {
        let font = if dim { Font::Small } else { Font::Body };
        let tall = b.measure.block(text, font, width);
        b.add(
            Id::Label(b.widgets.len() as u16),
            Kind::Text { font, dim },
            ClientRect::new(x, y, width, tall),
            text,
        );
        tall
    };
    // The two sizes of text stand on one line.
    let lower = (b.measure.line(Font::Body) - b.measure.line(Font::Small)) / 2;
    for (at, (name, what)) in all.iter().enumerate() {
        if at > 0 {
            *y += b.px(8);
        }
        *y += if name.is_empty() {
            text(b, (x, *y, width), true, what)
        } else if beside {
            let tall = text(b, (x, *y, names), false, name);
            let from = names + gap;
            tall.max(lower + text(b, (x + from, *y + lower, width - from), true, what))
        } else {
            b.label((x, *y, width), name, what, None)
        };
    }
}

fn presses(b: &mut Builder<'_>, place: (i32, &mut i32, i32), all: &[Setting]) {
    let all: Vec<_> = all
        .iter()
        .map(|of| Press {
            id: Id::Container(of.id),
            label: &of.title,
            key: of.key,
            enabled: of.enabled,
        })
        .collect();
    buttons(b, place, &all);
}

/// The button that goes from the rows back to the list, in a narrow window.
pub(super) fn back(b: &mut Builder<'_>, of: &Setting, (x, y, width): (i32, &mut i32, i32)) {
    presses(b, (x, y, width), std::slice::from_ref(of));
    *y += b.px(10);
}

/// The list in `place`: its search and buttons, and below them the entries, scrolled.
pub(super) fn list(b: &mut Builder<'_>, of: &List, place: ClientRect, scroll: i32) -> Pane {
    b.area = Area::Fixed;
    let (x, width) = (place.left, place.width());
    let mut y = place.top + b.px(2);
    let search = Id::ContainerText(of.search.id);
    let access = of.search.key.map(|key| (key, search));
    y += b.label((x, y, width), &of.search.title, "", access) + b.px(4);
    y += edit(b, search, (x, y, width), 1, &of.text, of.search.enabled) + b.px(8);
    name_edit(b, &of.search);
    presses(b, (x, &mut y, width), &of.buttons);
    y += b.px(8);
    let tall = b.measure.line(Font::Small);
    b.add(
        Id::Label(b.widgets.len() as u16),
        Kind::Text {
            font: Font::Small,
            dim: true,
        },
        ClientRect::new(x, y, width, tall),
        &of.note,
    );
    y += tall + b.px(4);

    b.area = Area::List;
    let viewport = ClientRect { top: y, ..place };
    let (height, step) = (b.px(32), b.px(34));
    let max_scroll = (step * of.entries.len() as i32 - viewport.height()).max(0);
    let scroll = scroll.clamp(0, max_scroll);
    // Clear of the scroll bar, also while there is none: nothing moves when typing in the
    // search makes the list shorter.
    let wide = width - b.px(12);
    y -= scroll;
    for entry in &of.entries {
        let detail = entry.hint.clone();
        let rect = ClientRect::new(x, y, wide, height);
        let widget = b.add(
            Id::Entry(entry.id),
            Kind::Entry { detail },
            rect,
            &entry.title,
        );
        if !entry.hint.is_empty() {
            widget.name = format!("{}, {}", entry.title, entry.hint);
        }
        widget.on = of.selected == Some(entry.id);
        widget.enabled = entry.enabled;
        y += step;
    }
    b.area = Area::Page;
    Pane {
        viewport,
        scroll,
        max_scroll,
    }
}

/// A row with one control beside its title, at most `size` large.
fn plain(
    b: &mut Builder<'_>,
    of: &Setting,
    (x, y, width): (i32, &mut i32, i32),
    size: (i32, i32),
    message: Option<(Id, &str, bool)>,
    place: impl FnOnce(&mut Builder<'_>, ClientRect),
) {
    let target = match message {
        Some(_) => Id::ContainerText(of.id),
        None => Id::Container(of.id),
    };
    let access = of.key.map(|key| (key, target));
    let title = (of.title.as_str(), of.hint.as_str(), access);
    row(b, x, y, width, title, size, message, |b, x, y| {
        place(b, ClientRect::new(x, y, size.0, size.1));
    });
}

/// The edit control just added is named by its row: the table of fields cannot know it.
fn name_edit(b: &mut Builder<'_>, of: &Setting) {
    if let Some(widget) = b.widgets.last_mut() {
        widget.name.clone_from(&of.title);
    }
}
