//! Dropdown placement, selection, type-ahead search and drawing.

use crate::{
    geometry::{ClientRect, scale_dip},
    paint::{Align, Cmd, Font},
    theme::Chrome,
};

/// The open drop-down list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Popup<Owner> {
    pub owner: Owner,
    pub items: Vec<String>,
    pub selected: Option<usize>,
    /// The entry the keyboard or the pointer is on.
    pub active: usize,
    /// The first entry shown.
    pub first: usize,
    /// How many entries fit.
    pub rows: usize,
}
impl<Owner> Popup<Owner> {
    /// Open with the chosen entry in the middle, as far as the ends allow.
    pub fn new(
        owner: Owner,
        items: Vec<String>,
        selected: Option<usize>,
        rows: usize,
    ) -> Option<Self> {
        if items.is_empty() {
            return None;
        }
        let selected = selected.filter(|&index| index < items.len());
        let mut popup = Self {
            owner,
            active: selected.unwrap_or(0),
            selected,
            items,
            first: 0,
            rows: rows.max(1),
        };
        popup.first = popup.active.saturating_sub(popup.rows / 2);
        popup.show_active();
        Some(popup)
    }

    fn show_active(&mut self) {
        let rows = self.rows.max(1);
        if self.active < self.first {
            self.first = self.active;
        } else if self.active >= self.first + rows {
            self.first = self.active + 1 - rows;
        }
        self.first = self.first.min(self.items.len().saturating_sub(rows));
    }
    pub fn go(&mut self, to: usize) {
        self.active = to.min(self.items.len().saturating_sub(1));
        self.show_active();
    }
    pub fn scroll(&mut self, rows: i32) {
        let last = self.items.len().saturating_sub(self.rows.max(1));
        self.first = self.first.saturating_add_signed(rows as isize).min(last);
    }
}

/// How long letters typed into a list count as one word.
const TYPE_AHEAD_MS: u64 = 1000;

/// The letters typed so far, as a Windows combo box collects them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TypeAhead {
    letters: String,
    at_ms: u64,
}
impl TypeAhead {
    /// The entry the letters now lead to, searching from the chosen one.
    /// Both strings passed to `matches` are lowercased.
    pub fn find(
        &mut self,
        items: &[String],
        from: Option<usize>,
        letter: char,
        now_ms: u64,
        matches: impl Fn(&str, &str) -> bool,
    ) -> Option<usize> {
        if now_ms.saturating_sub(self.at_ms) > TYPE_AHEAD_MS {
            self.letters.clear();
        }
        self.at_ms = now_ms;
        self.letters.extend(letter.to_lowercase());
        // The same letter again walks the entries that start with it.
        let first = self.letters.chars().next()?;
        let repeated = self.letters.chars().all(|c| c == first);
        let from = from.filter(|&index| index < items.len());
        let (wanted, start) = if repeated {
            (first.to_string(), from.map_or(0, |at| at + 1))
        } else {
            (self.letters.clone(), from.unwrap_or(0))
        };
        (0..items.len())
            .map(|step| (start + step) % items.len())
            .find(|&at| matches(&items[at].to_lowercase(), &wanted))
    }
    pub fn clear(&mut self) {
        self.letters.clear();
    }
}

/// Where the list goes: below its owner, or above where there is more room, inside
/// `area` (the monitor's work area), all in screen pixels. Returns the rectangle
/// and how many entries it shows.
pub fn place_list(
    owner: ClientRect,
    area: ClientRect,
    (width, row, border): (i32, i32, i32),
    entries: usize,
) -> (ClientRect, usize) {
    let wanted = entries.min(12) as i32;
    let fits = |space: i32| ((space - border * 2) / row.max(1)).max(0);
    let below = fits(area.bottom - owner.bottom);
    let above = fits(owner.top - area.top);
    let down = below >= wanted || below >= above;
    let rows = wanted.min(if down { below } else { above }).max(1);
    let height = rows * row + border * 2;
    let width = width.max(owner.width()).min(area.width());
    let left = owner
        .left
        .clamp(area.left, (area.right - width).max(area.left));
    let top = if down {
        owner.bottom
    } else {
        owner.top - height
    };
    (ClientRect::new(left, top, width, height), rows as usize)
}

/// The height of one entry of a list, and the border around them.
pub fn list_metrics(dpi: u32) -> (i32, i32) {
    (scale_dip(30, dpi), scale_dip(4, dpi))
}

/// The open list, in the coordinates of its own window.
pub fn paint_popup<Owner>(
    popup: &Popup<Owner>,
    size: (i32, i32),
    chrome: Chrome,
    dpi: u32,
) -> Vec<Cmd> {
    let px = |dip| scale_dip(dip, dpi);
    let (row, border) = list_metrics(dpi);
    let c = chrome;
    let mut out = vec![Cmd::Rect {
        rect: ClientRect::new(0, 0, size.0, size.1),
        radius: 0,
        fill: Some(c.card),
        stroke: Some((c.control_edge, px(1).max(1))),
    }];
    let shown = popup
        .items
        .iter()
        .enumerate()
        .skip(popup.first)
        .take(popup.rows);
    for (line, (index, item)) in shown.enumerate() {
        let rect = ClientRect::new(border, border + line as i32 * row, size.0 - border * 2, row);
        let active = index == popup.active;
        let color = if active { c.selected_text } else { c.text };
        if active {
            out.push(Cmd::Rect {
                rect,
                radius: px(4),
                fill: Some(c.selected),
                stroke: None,
            });
        }
        if popup.selected == Some(index) {
            out.push(Cmd::Rect {
                rect: ClientRect::new(rect.left, rect.top + px(8), px(3), rect.height() - px(16)),
                radius: px(1),
                fill: Some(if c.high_contrast { color } else { c.accent }),
                stroke: None,
            });
        }
        out.push(Cmd::Text {
            rect: ClientRect {
                left: rect.left + px(10),
                right: rect.right - px(8),
                ..rect
            },
            text: item.clone(),
            font: Font::Body,
            color,
            align: Align::Left,
            wrap: false,
        });
    }
    // Where there is more above or below, a short bar shows how far down this is.
    if popup.items.len() > popup.rows {
        let track = size.1 - border * 2;
        let count = popup.items.len() as i32;
        let height = (track * popup.rows as i32 / count).max(px(20));
        let top = border + (track - height) * popup.first as i32 / (count - popup.rows as i32);
        out.push(Cmd::Rect {
            rect: ClientRect::new(size.0 - px(5), top, px(3), height),
            radius: px(1),
            fill: Some(c.control_under),
            stroke: None,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replaced_list_can_open_with_an_old_selection() {
        let items = vec!["First".into(), "Second".into()];
        let popup = Popup::new((), items, Some(usize::MAX), 1).unwrap();
        assert_eq!((popup.selected, popup.active, popup.first), (None, 0, 0));
    }

    #[test]
    fn repeating_a_letter_cycles_matching_entries() {
        let items = ["Alpha", "Apple", "Banana"].map(str::to_owned);
        let mut typed = TypeAhead::default();
        let prefix = |label: &str, query: &str| label.starts_with(query);
        let at = typed.find(&items, None, 'A', 0, prefix);
        assert_eq!(at, Some(0));
        let at = typed.find(&items, at, 'a', 100, prefix);
        assert_eq!(at, Some(1));
        assert_eq!(typed.find(&items, at, 'a', 200, prefix), Some(0));
        assert_eq!(typed.find(&items, at, 'b', 1300, prefix), Some(2));
    }
}
