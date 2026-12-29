//! A page of the program that contains the clock.
use super::{
    Builder, Kind, Press, button_width, buttons, close_card, drop_row, edit, heading, message,
    open_card, row, switch_row,
};
use crate::{
    container::{Row, Setting},
    settings_window::Id,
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
            Row::Heading(text) => heading(b, at, x, &mut y, width, text),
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
            Row::Item(of) => {
                let detail = of.hint.clone();
                let rect = ClientRect::new(x, y, width, b.px(36));
                let widget = b.add(Id::Container(of.id), Kind::Item { detail }, rect, &of.title);
                if !of.hint.is_empty() {
                    widget.name = format!("{}, {}", of.title, of.hint);
                }
                widget.enabled = of.enabled;
                y += b.px(38);
            }
            Row::Buttons(all) => {
                let all: Vec<_> = all
                    .iter()
                    .map(|of| Press {
                        id: Id::Container(of.id),
                        label: &of.title,
                        key: of.key,
                        enabled: of.enabled,
                    })
                    .collect();
                y += b.px(4);
                buttons(b, (x, &mut y, width), &all);
                y += b.px(8);
            }
        }
        for widget in &mut b.widgets[added..] {
            widget.access = widget.access.filter(|(key, _)| *key != char::default());
        }
    }
    y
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
