//! A page of the program that contains the clock.
use super::{Builder, Kind, button_width, drop_row, heading, row, switch_row};
use crate::{container::Row, settings_window::Id, ui::ClientRect};

pub(super) fn page<'a>(
    b: &mut Builder<'_>,
    rows: impl IntoIterator<Item = &'a Row>,
    x: i32,
    mut y: i32,
    width: i32,
) -> i32 {
    for (at, item) in (0..).zip(rows) {
        match item {
            Row::Heading(text) => heading(b, at, x, &mut y, width, text),
            Row::Switch {
                id,
                title,
                hint,
                key,
                on,
                enabled,
            } => {
                let added = b.widgets.len();
                switch_row(
                    b,
                    (x, &mut y, width),
                    Id::Container(*id),
                    (title, hint, key.unwrap_or_default()),
                    (*on, *enabled),
                );
                if key.is_none() {
                    for widget in &mut b.widgets[added..] {
                        widget.access = None;
                    }
                }
            }
            Row::Choice {
                id,
                title,
                hint,
                key,
                choices,
                selected,
                enabled,
            } => {
                let value = selected.and_then(|at| choices.get(at));
                drop_row(
                    b,
                    (x, &mut y, width),
                    Id::Container(*id),
                    (title, hint, *key),
                    (value.map_or("", String::as_str), *enabled),
                );
            }
            Row::Button {
                id,
                title,
                hint,
                label,
                key,
                enabled,
            } => {
                let id = Id::Container(*id);
                let size = (button_width(b, label), b.px(32));
                row(
                    b,
                    x,
                    &mut y,
                    width,
                    (title, hint, None),
                    size,
                    None,
                    |b, x, y| {
                        let rect = ClientRect::new(x, y, size.0, size.1);
                        let widget = b.add(id, Kind::Button, rect, label);
                        widget.access = Some((*key, id));
                        widget.enabled = *enabled;
                    },
                );
            }
        }
    }
    y
}
