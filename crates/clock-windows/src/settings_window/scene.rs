//! Where everything in the window is. [`layout`] turns a page's values and the
//! window's size into one list of widgets; painting, hit testing, the focus
//! order and the screen reader all read that list, so they cannot disagree.
//!
//! All geometry is in physical pixels of the client area.
use super::{Font, Id, Page};
use crate::{render::scale_dip, settings_model::FORMAT_PARTS, theme::Rgb, ui::ClientRect};
use clock_core::TextAlignment;

/// Text sizes as DirectWrite (or a test) measures them, in physical pixels.
pub trait Measure {
    /// Width of one line.
    fn width(&self, text: &str, font: Font) -> i32;
    /// Height of one line.
    fn line(&self, font: Font) -> i32;
    /// Height of `text` wrapped at `width`.
    fn block(&self, text: &str, font: Font, width: i32) -> i32;
}

/// The values the Clock page shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageData {
    pub page: Page,
    /// The format editor's text, LF separated.
    pub format: String,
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
    pub status: String,
    /// False while saving is blocked: nothing can be changed.
    pub editable: bool,
    pub can_apply: bool,
    pub preview: PreviewData,
}

/// What the preview strip shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewData {
    pub taskbar: Rgb,
    pub text: Rgb,
    pub lines: Vec<String>,
    /// The clock's width and height at the window's DPI.
    pub clock: (i32, i32),
    pub on_left: bool,
    /// The draft is not valid; this is the last clock that was.
    pub stale: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Icon {
    Clock,
    Position,
    Calendar,
    General,
    Support,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Kind {
    /// A card's background.
    Card,
    /// A section heading.
    Heading,
    /// Text in the given font; `dim` for explanations.
    Text {
        font: Font,
        dim: bool,
    },
    /// A validation message or warning, announced when it changes.
    Message {
        error: bool,
    },
    /// The line below the pages about the last action.
    Status,
    NavItem(Icon),
    /// The quiet button at the bottom of the page list.
    Link,
    Button,
    /// The default button.
    Primary,
    Chip,
    Check,
    Switch,
    /// One choice of a segmented control.
    Segment,
    DropDown,
    /// A button showing a color.
    Swatch(Option<Rgb>),
    /// The frame of a standard Windows edit control.
    Edit {
        multiline: bool,
    },
    /// The two steps of a number field.
    Step {
        up: bool,
    },
    Preview,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Widget {
    pub id: Id,
    pub kind: Kind,
    pub rect: ClientRect,
    /// Part of the scrolling area: clipped to the viewport.
    pub scrolls: bool,
    /// The visible text.
    pub text: String,
    /// The name for a screen reader, where it differs from the text.
    pub name: String,
    pub on: bool,
    pub enabled: bool,
    /// The access key shown in `text`, and what Alt with it goes to.
    pub access: Option<(char, Id)>,
}
impl Widget {
    pub fn name(&self) -> &str {
        if self.name.is_empty() {
            &self.text
        } else {
            &self.name
        }
    }
    /// Whether a press does anything: the steps of a number field as well, which
    /// the keyboard reaches with the arrows in the field.
    pub fn clickable(&self) -> bool {
        self.focusable() || self.enabled && matches!(self.kind, Kind::Step { .. })
    }
    /// Whether it takes part in keyboard handling at all.
    pub fn focusable(&self) -> bool {
        self.enabled
            && matches!(
                self.kind,
                Kind::NavItem(_)
                    | Kind::Link
                    | Kind::Button
                    | Kind::Primary
                    | Kind::Chip
                    | Kind::Check
                    | Kind::Switch
                    | Kind::Segment
                    | Kind::DropDown
                    | Kind::Swatch(_)
                    | Kind::Edit { .. }
            )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Scene {
    pub size: (i32, i32),
    pub dpi: u32,
    pub widgets: Vec<Widget>,
    /// The scrolling area.
    pub viewport: ClientRect,
    pub scroll: i32,
    pub max_scroll: i32,
    /// Where the clock is drawn inside the preview.
    pub clock: ClientRect,
}
impl Scene {
    pub fn widget(&self, id: Id) -> Option<&Widget> {
        self.widgets.iter().find(|widget| widget.id == id)
    }
    /// The part of `widget` on screen.
    pub fn visible(&self, widget: &Widget) -> Option<ClientRect> {
        if !widget.scrolls {
            return Some(widget.rect);
        }
        let (r, v) = (widget.rect, self.viewport);
        let cut = ClientRect {
            left: r.left.max(v.left),
            top: r.top.max(v.top),
            right: r.right.min(v.right),
            bottom: r.bottom.min(v.bottom),
        };
        (cut.width() > 0 && cut.height() > 0).then_some(cut)
    }
    /// The widget under a point that a press does something with.
    pub fn hit(&self, x: i32, y: i32) -> Option<&Widget> {
        self.widgets.iter().rev().find(|widget| {
            widget.clickable() && self.visible(widget).is_some_and(|r| r.contains(x, y))
        })
    }
    /// The scroll bar's track and thumb, while the page is longer than its area.
    pub fn scrollbar(&self) -> Option<(ClientRect, ClientRect)> {
        if self.max_scroll == 0 {
            return None;
        }
        let px = |dip| scale_dip(dip, self.dpi);
        let v = self.viewport;
        let track = ClientRect::new(v.right - px(12), v.top, px(12), v.height());
        let content = v.height() + self.max_scroll;
        let height = (v.height() * v.height() / content)
            .max(px(32))
            .min(v.height());
        let top = v.top + (v.height() - height) * self.scroll / self.max_scroll;
        Some((
            track,
            ClientRect::new(track.left + px(3), top, px(6), height),
        ))
    }
}

/// The client size the window opens with, in 96-DPI units.
pub const PREFERRED_SIZE: (i32, i32) = (760, 640);
/// The smallest client size it can be given; a 1024 by 768 screen at 150% still
/// holds it.
pub const MINIMUM_SIZE: (i32, i32) = (520, 340);
/// Below this height the preview scrolls with the settings.
const PINNED_PREVIEW_HEIGHT: i32 = 460;

const NAV_WIDTH: i32 = 172;
const FOOTER_HEIGHT: i32 = 56;
const BUTTON_HEIGHT: i32 = 30;
const PREVIEW_HEIGHT: i32 = 86;
const CLOCK_HEIGHT: i32 = 48;
/// The preview's taskbar: the usual height, between a line above and below that
/// the clock's window must not cover.
pub(super) fn taskbar_height(dpi: u32) -> i32 {
    scale_dip(CLOCK_HEIGHT, dpi) + scale_dip(1, dpi) * 2
}
/// The narrowest a label column beside a control may be.
const LABEL_WIDTH: i32 = 160;

struct Builder<'a> {
    measure: &'a dyn Measure,
    dpi: u32,
    widgets: Vec<Widget>,
    scrolls: bool,
    editable: bool,
}
impl Builder<'_> {
    fn px(&self, dip: i32) -> i32 {
        scale_dip(dip, self.dpi)
    }
    fn add(&mut self, id: Id, kind: Kind, rect: ClientRect, text: &str) -> &mut Widget {
        self.widgets.push(Widget {
            id,
            kind,
            rect,
            scrolls: self.scrolls,
            text: text.to_owned(),
            name: String::new(),
            on: false,
            enabled: true,
            access: None,
        });
        self.widgets.last_mut().expect("just pushed")
    }
    /// A label with an explanation below it, at `y`; returns their height.
    fn label(
        &mut self,
        (x, y, width): (i32, i32, i32),
        text: &str,
        hint: &str,
        access: Option<(char, Id)>,
    ) -> i32 {
        let title = self.measure.block(text, Font::Body, width);
        self.add(
            Id::Label(self.widgets.len() as u16),
            Kind::Text {
                font: Font::Body,
                dim: false,
            },
            ClientRect::new(x, y, width, title),
            text,
        )
        .access = access;
        if hint.is_empty() {
            return title;
        }
        let below = self.measure.block(hint, Font::Small, width);
        self.add(
            Id::Label(self.widgets.len() as u16),
            Kind::Text {
                font: Font::Small,
                dim: true,
            },
            ClientRect::new(x, y + title, width, below),
            hint,
        );
        title + below
    }
}

/// The height of a control of `size` beside its label, or below it where the card
/// is too narrow; `place` adds the control at the position given.
#[allow(clippy::too_many_arguments)]
fn row(
    b: &mut Builder<'_>,
    x: i32,
    y: &mut i32,
    width: i32,
    (text, hint, access): (&str, &str, Option<(char, Id)>),
    (control_width, control_height): (i32, i32),
    message: Option<(Id, &str, bool)>,
    place: impl FnOnce(&mut Builder<'_>, i32, i32),
) {
    let (pad_x, pad_y, gap) = (b.px(14), b.px(10), b.px(16));
    let inner = width - pad_x * 2;
    let beside = inner >= b.px(LABEL_WIDTH) + gap + control_width;
    let card = b.widgets.len();
    b.add(
        Id::Card(card as u16),
        Kind::Card,
        ClientRect::new(x, *y, width, 0),
        "",
    );
    let min = b.px(52);
    let mut height;
    if beside {
        let label_width = inner - gap - control_width;
        let text_height = b.measure.block(text, Font::Body, label_width)
            + if hint.is_empty() {
                0
            } else {
                b.measure.block(hint, Font::Small, label_width)
            };
        height = (text_height.max(control_height) + pad_y * 2).max(min);
        b.label(
            (x + pad_x, *y + (height - text_height) / 2, label_width),
            text,
            hint,
            access,
        );
        place(
            b,
            x + width - pad_x - control_width,
            *y + (height - control_height) / 2,
        );
    } else {
        let text_height = b.label((x + pad_x, *y + pad_y, inner), text, hint, access);
        place(b, x + pad_x, *y + pad_y + text_height + b.px(8));
        height = pad_y * 2 + text_height + b.px(8) + control_height;
    }
    if let Some((id, message, error)) = message.filter(|(_, message, _)| !message.is_empty()) {
        let tall = b.measure.block(message, Font::Small, inner);
        b.add(
            id,
            Kind::Message { error },
            ClientRect::new(x + pad_x, *y + height - b.px(4), inner, tall),
            message,
        );
        height += tall + b.px(4);
    }
    b.widgets[card].rect.bottom = *y + height;
    *y += height + b.px(4);
}

fn heading(b: &mut Builder<'_>, index: u16, x: i32, y: &mut i32, width: i32, text: &str) {
    *y += b.px(12);
    let tall = b.measure.line(Font::Heading);
    b.add(
        Id::Heading(index),
        Kind::Heading,
        ClientRect::new(x, *y, width, tall),
        text,
    );
    *y += tall + b.px(6);
}

/// The Clock page's cards from `y` down; returns where they end.
fn clock_page(b: &mut Builder<'_>, data: &PageData, x: i32, mut y: i32, width: i32) -> i32 {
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
        "Press Enter for a second line.",
        Some(('F', Id::Format)),
    );
    y += b.px(8);
    let tall = b.measure.line(Font::Mono) * 2 + b.px(16);
    let edit = b.add(
        Id::Format,
        Kind::Edit { multiline: true },
        ClientRect::new(x + pad_x, y, inner, tall),
        &data.format,
    );
    edit.name = "Format".into();
    edit.enabled = editable;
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
                let widget = b.add(
                    swatch_id,
                    Kind::Swatch(color),
                    ClientRect::new(x, y, swatch, button),
                    "",
                );
                widget.name = pick.into();
                widget.enabled = editable;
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
    let card = b.widgets.len();
    b.add(
        Id::Card(card as u16),
        Kind::Card,
        ClientRect::new(x, y, width, 0),
        "",
    );
    y += pad_y;
    y += b.label(
        (x + pad_x, y, inner),
        "Templates",
        "Saving and sharing clocks will be here. Until then, use the current Settings window.",
        None,
    );
    y += pad_y;
    b.widgets[card].rect.bottom = y;
    y
}

/// Lay out the window at `size` for `dpi`, scrolled to `scroll` (kept in range).
pub fn layout(
    data: &PageData,
    size: (i32, i32),
    dpi: u32,
    scroll: i32,
    measure: &dyn Measure,
) -> Scene {
    let mut b = Builder {
        measure,
        dpi,
        widgets: Vec::new(),
        scrolls: false,
        editable: data.editable,
    };
    let (width, height) = size;
    let nav = b.px(NAV_WIDTH);

    // The page list.
    let (item, gap, side) = (b.px(36), b.px(2), b.px(8));
    let mut y = b.px(6);
    for page in Page::ALL {
        let widget = b.add(
            Id::Nav(page),
            Kind::NavItem(page.icon()),
            ClientRect::new(side, y, nav - side * 2, item),
            page.title(),
        );
        widget.on = page == data.page;
        y += item + gap;
    }

    // The footer: the status line where there is room for it, else a line above.
    let button = b.px(BUTTON_HEIGHT);
    let pad = b.px(16);
    let gap_button = b.px(8);
    let wide_of = |b: &Builder<'_>, label: &str| {
        (b.measure.width(label, Font::Body) + b.px(28)).max(b.px(80))
    };
    let reset = wide_of(&b, "Reset to defaults");
    let (ok, cancel, apply) = (
        wide_of(&b, "OK"),
        wide_of(&b, "Cancel"),
        wide_of(&b, "Apply"),
    );
    let right = ok + cancel + apply + gap_button * 2;
    let between = width - pad * 2 - reset - right - pad;
    let status_above = !data.status.is_empty() && between < b.px(220);
    let status_height = if data.status.is_empty() {
        0
    } else if status_above {
        b.measure.block(&data.status, Font::Small, width - pad * 2) + b.px(8)
    } else {
        b.measure.block(&data.status, Font::Small, between)
    };
    let footer = b.px(FOOTER_HEIGHT).max(if status_above {
        0
    } else {
        status_height + b.px(16)
    }) + if status_above { status_height } else { 0 };
    let footer_top = height - footer;
    let button_top = height - (b.px(FOOTER_HEIGHT) + button) / 2;

    let exit_top = footer_top - item - b.px(6);
    let exit = b.add(
        Id::Exit,
        Kind::Link,
        ClientRect::new(side, exit_top.max(y), nav - side * 2, item),
        "Exit ElevenClock-rs",
    );
    exit.access = Some(('x', Id::Exit));

    // The preview, above the settings or, in a low window, scrolling with them.
    let content_x = nav;
    let content_width = width - nav - b.px(18);
    let preview_height = b.px(PREVIEW_HEIGHT);
    let pinned = height >= b.px(PINNED_PREVIEW_HEIGHT);
    let viewport_top = if pinned {
        b.px(6) + preview_height + b.px(10)
    } else {
        0
    };
    let viewport = ClientRect {
        left: nav,
        top: viewport_top,
        right: width,
        bottom: footer_top,
    };

    // The page is laid out unscrolled first, to know how far it can scroll.
    let start = b.widgets.len();
    b.scrolls = true;
    let mut y = viewport_top;
    let preview_index = b.widgets.len();
    let preview_top = if pinned { b.px(6) } else { y + b.px(6) };
    b.scrolls = !pinned;
    b.add(
        Id::Preview,
        Kind::Preview,
        ClientRect::new(content_x, preview_top, content_width, preview_height),
        "",
    )
    .name = format!("Preview: {}", data.preview.lines.join(", "));
    b.scrolls = true;
    if !pinned {
        y = preview_top + preview_height + b.px(10);
    }
    let end = match data.page {
        Page::Clock => clock_page(&mut b, data, content_x, y, content_width),
        page => {
            let text = format!("The {} page is not built yet.", page.title());
            let tall = b.measure.block(&text, Font::Body, content_width);
            b.add(
                Id::Label(0),
                Kind::Text {
                    font: Font::Body,
                    dim: true,
                },
                ClientRect::new(content_x, y + b.px(8), content_width, tall),
                &text,
            );
            y + b.px(8) + tall
        }
    };
    let max_scroll = (end + b.px(12) - viewport.bottom).max(0);
    let scroll = scroll.clamp(0, max_scroll);
    for widget in &mut b.widgets[start..] {
        if widget.scrolls {
            widget.rect.top -= scroll;
            widget.rect.bottom -= scroll;
        }
    }

    // The clock sits on the preview's taskbar, clear of where Show Desktop is.
    let preview = b.widgets[preview_index].rect;
    let (clock_width, clock_height) = data.preview.clock;
    let taskbar = taskbar_height(dpi);
    let clock_width = clock_width.min(preview.width() - b.px(16));
    let clock_height = clock_height.min(b.px(CLOCK_HEIGHT));
    let clock = ClientRect::new(
        if data.preview.on_left {
            preview.left + b.px(8)
        } else {
            preview.right - b.px(8) - clock_width
        },
        preview.bottom - taskbar + (taskbar - clock_height) / 2,
        clock_width,
        clock_height,
    );

    // The footer, after the page in the focus order.
    b.scrolls = false;
    if !data.status.is_empty() {
        let rect = if status_above {
            ClientRect::new(pad, footer_top + b.px(8), width - pad * 2, status_height)
        } else {
            ClientRect::new(
                pad + reset + pad,
                height - footer + (footer - status_height) / 2,
                between,
                status_height,
            )
        };
        b.add(Id::Status, Kind::Status, rect, &data.status);
    }
    let widget = b.add(
        Id::Reset,
        Kind::Button,
        ClientRect::new(pad, button_top, reset, button),
        "Reset to defaults",
    );
    widget.access = Some(('R', Id::Reset));
    widget.enabled = data.editable;
    let mut x = width - pad - right;
    for (id, kind, label, wide, key, enabled) in [
        (Id::Ok, Kind::Primary, "OK", ok, None, true),
        (Id::Cancel, Kind::Button, "Cancel", cancel, Some('C'), true),
        (
            Id::Apply,
            Kind::Button,
            "Apply",
            apply,
            Some('A'),
            data.can_apply,
        ),
    ] {
        let widget = b.add(
            id,
            kind,
            ClientRect::new(x, button_top, wide, button),
            label,
        );
        widget.access = key.map(|key| (key, id));
        widget.enabled = enabled;
        x += wide + gap_button;
    }

    Scene {
        size,
        dpi,
        widgets: b.widgets,
        viewport,
        scroll,
        max_scroll,
        clock,
    }
}
