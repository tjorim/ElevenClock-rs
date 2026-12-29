//! Where everything in the window is. [`layout`] turns a page's values and the
//! window's size into one list of widgets; painting, hit testing, the focus
//! order and the screen reader all read that list, so they cannot disagree.
//!
//! All geometry is in physical pixels of the client area.
mod calendar;
mod clock;
mod container;
mod general;
mod guide;
mod position;
mod support;

pub use calendar::CalendarData;
pub use clock::ClockData;
pub use general::GeneralData;
pub use guide::{GuideData, PREFERRED_GUIDE_SIZE};
pub use position::PositionData;
pub use support::SupportData;

use super::{Font, Id, Page};
use crate::{
    calendar::{CalendarLayout, themes::CalendarStyle},
    container::{ContainerPage, Part, Row, TEXT_ROWS},
    render::scale_dip,
    settings_model::{Placement, WELCOME_TEXT},
    theme::Rgb,
    ui::ClientRect,
};
use clock_core::{CalendarOptions, format::CompiledFormat, template::MAX_LINK_BYTES};
use time::Date;

/// Text sizes as DirectWrite (or a test) measures them, in physical pixels.
pub trait Measure {
    /// Width of one line.
    fn width(&self, text: &str, font: Font) -> i32;
    /// Height of one line.
    fn line(&self, font: Font) -> i32;
    /// Height of `text` wrapped at `width`.
    fn block(&self, text: &str, font: Font, width: i32) -> i32;
}

/// What the window shows: the parts every page has, and the page itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageData {
    pub status: String,
    /// False while saving is blocked: nothing can be changed.
    pub editable: bool,
    pub can_apply: bool,
    pub preview: PreviewData,
    pub banner: Option<Banner>,
    pub content: Content,
    /// The program that contains the clock.
    pub container: Option<ContainerData>,
}

/// What every page shows of the program that contains the clock.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContainerData {
    pub name: String,
    /// Its pages in the page list.
    pub pages: Vec<(String, Icon)>,
    pub clock_switch: Option<Row>,
    pub clock_rows: Vec<Row>,
}
impl PageData {
    pub const fn page(&self) -> Page {
        match self.content {
            Content::Container(index, _) => Page::Container(index),
            Content::Clock(_) => Page::Clock,
            Content::Position(_) => Page::Position,
            Content::Calendar(_) => Page::Calendar,
            Content::General(_) => Page::General,
            Content::Support(_) => Page::Support,
            Content::Guide(_) => Page::Guide,
        }
    }
    /// The text of the edit control `id`, if the page has it.
    pub fn field_text(&self, id: Id) -> Option<&str> {
        Some(match (&self.content, id) {
            (Content::Clock(c), Id::Format) => &c.format,
            (Content::Guide(g), Id::Format) if g.answers.is_none() && g.asks() => &g.format,
            (Content::Guide(g), Id::ContainerText(id)) => {
                return g.step.parts.iter().find_map(|part| match part {
                    Part::Row(Row::Text { of, text, .. }) if of.id == id => Some(text.as_str()),
                    _ => None,
                });
            }
            (Content::Clock(_), Id::ContainerText(id)) => {
                return row_text(&self.container.as_ref()?.clock_rows, id);
            }
            (Content::Clock(c), Id::TooltipFormat) => &c.tooltip_format,
            (Content::Clock(c), Id::Size) => &c.size,
            (Content::Clock(c), Id::SaveName) => &c.save_name,
            (Content::Clock(c), Id::Link) => &c.link,
            (Content::Position(p), Id::ExtraWidth) => &p.extra_width.0,
            (Content::Position(p), Id::Offset) => &p.x_offset.0,
            (Content::Position(p), Id::VerticalOffset) => &p.y_offset.0,
            (Content::Calendar(c), Id::Path) => &c.path,
            (Content::Support(s), Id::StatusInfo) => &s.status,
            (Content::Support(s), Id::Report) => &s.report,
            (Content::Container(_, page), Id::ContainerText(id)) => {
                if let Some(list) = page.list.as_ref().filter(|list| list.search.id == id) {
                    return Some(&list.text);
                }
                return row_text(&page.rows, id);
            }
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Content {
    /// The container's page with this number.
    Container(u8, ContainerPage),
    Clock(Box<ClockData>),
    Position(PositionData),
    Calendar(CalendarData),
    General(GeneralData),
    Support(SupportData),
    Guide(Box<GuideData>),
}

/// What is said above every page.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Banner {
    /// The first run.
    Welcome,
    /// The app was updated to this version.
    Updated(String),
}
impl Banner {
    pub fn text(&self) -> String {
        match self {
            Self::Welcome => WELCOME_TEXT.to_owned(),
            Self::Updated(version) => format!("ElevenClock-rs was updated to {version}."),
        }
    }
}

/// What the preview shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewData {
    /// The taskbar and the text of what Windows draws on it.
    pub taskbar: Rgb,
    pub taskbar_text: Rgb,
    /// The clock's own colors.
    pub background: Rgb,
    pub text: Rgb,
    pub lines: Vec<String>,
    /// The width and height of the Windows clock's place at the window's DPI.
    pub clock: (i32, i32),
    pub placement: Placement,
    /// The clock is off, so the Windows clock shows instead.
    pub off: bool,
    /// The time and date of the Windows clock, shown where the app leaves it.
    pub windows_clock: [String; 2],
    /// The draft is not valid; this is the last clock that was.
    pub stale: bool,
    /// What the tooltip says, on the Clock page while there is one.
    pub tooltip: Option<TooltipPicture>,
    /// The ElevenClock calendar, on the Calendar page while it is chosen.
    pub calendar: Option<Box<CalendarPicture>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TooltipPicture {
    pub text: String,
    /// Its format is not valid; this is the last text that was.
    pub stale: bool,
}

/// What the picture of the calendar is drawn from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarPicture {
    pub options: CalendarOptions,
    pub style: CalendarStyle,
    pub today: Date,
    pub format: CompiledFormat,
    /// What a screen reader calls it.
    pub name: String,
}

/// An edit control: what the window creates and how it is drawn around.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Field {
    pub id: Id,
    /// What a screen reader calls it.
    pub label: &'static str,
    pub multiline: bool,
    pub mono: bool,
    pub readonly: bool,
    pub digits: bool,
    /// The most characters that can be typed; 0 for no limit of its own.
    pub limit: usize,
}

const fn field(id: Id, label: &'static str, limit: usize) -> Field {
    Field {
        id,
        label,
        multiline: false,
        mono: false,
        readonly: false,
        digits: false,
        limit,
    }
}
const fn text_box(id: Id, label: &'static str, mono: bool) -> Field {
    Field {
        multiline: true,
        mono,
        readonly: true,
        ..field(id, label, 0)
    }
}
const fn digits(of: Field) -> Field {
    Field { digits: true, ..of }
}

/// What the text row `id` among `rows` holds.
fn row_text(rows: &[Row], id: u16) -> Option<&str> {
    rows.iter().find_map(|row| match row {
        Row::Text { of, text, .. } if of.id == id => Some(text.as_str()),
        _ => None,
    })
}

/// The edit controls of the clock's own pages. The first two exist from the start.
const OWN_FIELDS: [Field; 11] = [
    Field {
        multiline: true,
        mono: true,
        ..field(Id::Format, "Format", 0)
    },
    digits(field(Id::Size, "Maximum font size in points", 3)),
    field(Id::SaveName, "Name to save this clock under", 96),
    field(Id::Link, "Template link", MAX_LINK_BYTES),
    field(Id::Path, "Program or document path", 1100),
    digits(field(Id::ExtraWidth, "Extra width in pixels", 3)),
    field(Id::Offset, "Offset in pixels", 4),
    field(Id::VerticalOffset, "Vertical offset in pixels", 4),
    text_box(Id::StatusInfo, "Status", false),
    text_box(Id::Report, "Report text", true),
    Field {
        multiline: true,
        mono: true,
        ..field(Id::TooltipFormat, "Tooltip format", 0)
    },
];

/// Every edit control of the window, those of a containing program last.
pub const FIELDS: [Field; OWN_FIELDS.len() + TEXT_ROWS as usize] = {
    let mut all = [field(Id::ContainerText(0), "", 8000); OWN_FIELDS.len() + TEXT_ROWS as usize];
    let mut at = 0;
    while at < all.len() {
        if at < OWN_FIELDS.len() {
            all[at] = OWN_FIELDS[at];
        } else {
            all[at].id = Id::ContainerText((at - OWN_FIELDS.len()) as u16);
        }
        at += 1;
    }
    all
};

pub fn field_of(id: Id) -> Option<&'static Field> {
    FIELDS.iter().find(|field| field.id == id)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Icon {
    /// The program that contains the clock.
    #[default]
    Program,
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
    /// How far along the guide is.
    Progress {
        at: u8,
        of: u8,
    },
    /// A line of text on a bar over a wallpaper.
    BarPicture {
        background: Rgb,
        color: Rgb,
        stripe: Rgb,
    },
    /// The line below the pages about the last action.
    Status,
    NavItem(Icon),
    /// The quiet button at the bottom of the page list.
    Link,
    Button,
    /// An entry of the list beside a page, with what is said after its text.
    Entry {
        detail: String,
    },
    /// The default button.
    Primary,
    Chip,
    Check,
    Switch,
    /// One choice of a segmented control.
    Segment,
    DropDown,
    /// A button showing a color.
    Swatch(Rgb),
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

/// The part of the window a widget is in. All but the first scroll, and are clipped.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Area {
    #[default]
    Fixed,
    Page,
    /// The entries of a list beside the page.
    List,
}

/// How far each area is scrolled, in pixels.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Scroll {
    pub page: i32,
    pub list: i32,
}

/// An area that scrolls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pane {
    pub viewport: ClientRect,
    pub scroll: i32,
    pub max_scroll: i32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Widget {
    pub id: Id,
    pub kind: Kind,
    pub rect: ClientRect,
    pub area: Area,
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
                    | Kind::Entry { .. }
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
    pub page: Pane,
    /// The entries of the page's list, while they show.
    pub list: Option<Pane>,
    /// The page shows as well as its list.
    pub beside: bool,
    /// Where the clock is drawn inside the preview, and a second one.
    pub clock: ClientRect,
    pub second_clock: Option<ClientRect>,
    /// Where the Windows clock shows in the preview.
    pub windows_clock: Option<ClientRect>,
    /// The notification icons next to it.
    pub tray: ClientRect,
    /// Where the tooltip is drawn while its format is edited.
    pub tooltip: Option<ClientRect>,
    /// Where the calendar is drawn, and the DPI that makes it fit there.
    pub calendar: Option<(ClientRect, u32)>,
}
impl Scene {
    pub fn widget(&self, id: Id) -> Option<&Widget> {
        self.widgets.iter().find(|widget| widget.id == id)
    }
    /// The area that scrolls, if it does.
    pub fn pane(&self, area: Area) -> Option<Pane> {
        match area {
            Area::Fixed => None,
            Area::Page => Some(self.page),
            Area::List => self.list,
        }
    }
    pub fn scroll(&self) -> Scroll {
        Scroll {
            page: self.page.scroll,
            list: self.list.map_or(0, |pane| pane.scroll),
        }
    }
    /// The entry of the list that is selected, or else the first.
    pub fn entry(&self) -> Option<&Widget> {
        let mut entries = self
            .widgets
            .iter()
            .filter(|w| matches!(w.kind, Kind::Entry { .. }));
        let first = entries.clone().next();
        entries.find(|w| w.on).or(first)
    }
    /// The part of `widget` on screen.
    pub fn visible(&self, widget: &Widget) -> Option<ClientRect> {
        let Some(pane) = self.pane(widget.area) else {
            return Some(widget.rect);
        };
        let (r, v) = (widget.rect, pane.viewport);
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
    /// The scroll bar's track and thumb, while the content is longer than its area.
    pub fn scrollbar(&self, area: Area) -> Option<(ClientRect, ClientRect)> {
        let pane = self.pane(area).filter(|pane| pane.max_scroll > 0)?;
        let px = |dip| scale_dip(dip, self.dpi);
        let v = pane.viewport;
        let track = ClientRect::new(v.right - px(12), v.top, px(12), v.height());
        let content = v.height() + pane.max_scroll;
        let height = (v.height() * v.height() / content)
            .max(px(32))
            .min(v.height());
        let top = v.top + (v.height() - height) * pane.scroll / pane.max_scroll;
        Some((
            track,
            ClientRect::new(track.left + px(3), top, px(6), height),
        ))
    }
}

/// The client size the window opens with, in 96-DPI units.
pub const PREFERRED_SIZE: (i32, i32) = (760, 640);
/// The same for a containing program, whose pages can have a list beside them.
pub const PREFERRED_CONTAINED_SIZE: (i32, i32) = (920, 640);
/// The smallest client size it can be given; a 1024 by 768 screen at 150% still
/// holds it.
pub const MINIMUM_SIZE: (i32, i32) = (520, 340);
/// Below this height the preview scrolls with the settings.
const PINNED_PREVIEW_HEIGHT: i32 = 460;
/// The least a pinned preview leaves for the settings and the footer.
const BELOW_PINNED: i32 = 296;

const NAV_WIDTH: i32 = 172;
const FOOTER_HEIGHT: i32 = 56;
const BUTTON_HEIGHT: i32 = 30;
const PREVIEW_HEIGHT: i32 = 86;
/// With room above the taskbar, for a clock that is off it.
const RAISED_PREVIEW_HEIGHT: i32 = 136;
/// With the calendar above the taskbar.
const CALENDAR_PREVIEW_HEIGHT: i32 = 240;
const CLOCK_HEIGHT: i32 = 48;
/// Around the tooltip's text, and between it and what is above and below it.
pub(super) const TOOLTIP_PAD: (i32, i32) = (8, 4);
const TOOLTIP_GAP: i32 = 4;
/// Where a long line of the tooltip wraps, as in the real one.
const TOOLTIP_WIDTH: i32 = 480;
/// The preview's taskbar: the usual height, between a line above and below that
/// the clock's window must not cover.
pub(super) fn taskbar_height(dpi: u32) -> i32 {
    scale_dip(CLOCK_HEIGHT, dpi) + scale_dip(1, dpi) * 2
}
/// A list beside the page, and the least it leaves for the page.
const LIST_WIDTH: i32 = 284;
const BESIDE_LIST: i32 = 270;
/// The narrowest a label column beside a control may be.
const LABEL_WIDTH: i32 = 160;

struct Builder<'a> {
    measure: &'a dyn Measure,
    dpi: u32,
    widgets: Vec<Widget>,
    area: Area,
    editable: bool,
    /// The clock is part of another program.
    contained: bool,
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
            area: self.area,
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

// ---- what the pages share --------------------------------------------------

/// A card from `y` on; [`close_card`] sets where it ends.
fn open_card(b: &mut Builder<'_>, x: i32, y: &mut i32, width: i32) -> usize {
    let card = b.widgets.len();
    b.add(
        Id::Card(card as u16),
        Kind::Card,
        ClientRect::new(x, *y, width, 0),
        "",
    );
    *y += b.px(10);
    card
}

/// Go on in the card that a row has just closed; `close_card` closes it again.
fn reopen_card(b: &Builder<'_>, y: &mut i32) {
    // Past the gap after the card, onto its lower padding.
    *y -= b.px(4) + b.px(2);
}

fn close_card(b: &mut Builder<'_>, card: usize, y: &mut i32) {
    *y += b.px(10);
    b.widgets[card].rect.bottom = *y;
    *y += b.px(4);
}

/// A warning or a mistake below what it is about; nothing while there is none.
fn message(
    b: &mut Builder<'_>,
    id: Id,
    (x, y, width): (i32, &mut i32, i32),
    text: &str,
    error: bool,
) {
    if text.is_empty() {
        return;
    }
    *y += b.px(6);
    let tall = b.measure.block(text, Font::Small, width);
    b.add(
        id,
        Kind::Message { error },
        ClientRect::new(x, *y, width, tall),
        text,
    );
    *y += tall;
}

/// The frame of the edit control `id`, `lines` high.
fn edit(
    b: &mut Builder<'_>,
    id: Id,
    (x, y, width): (i32, i32, i32),
    lines: i32,
    text: &str,
    enabled: bool,
) -> i32 {
    let field = field_of(id).expect("a field of the table");
    let height = if field.multiline {
        let font = if field.mono { Font::Mono } else { Font::Body };
        b.measure.line(font) * lines + b.px(16)
    } else {
        b.px(32)
    };
    let widget = b.add(
        id,
        Kind::Edit {
            multiline: field.multiline,
        },
        ClientRect::new(x, y, width, height),
        text,
    );
    widget.name = field.label.into();
    widget.enabled = enabled;
    height
}

/// A button of a wrapping line of buttons.
struct Press<'a> {
    id: Id,
    label: &'a str,
    key: Option<char>,
    enabled: bool,
}
impl<'a> Press<'a> {
    const fn new(id: Id, label: &'a str, key: char, enabled: bool) -> Self {
        Self {
            id,
            label,
            key: Some(key),
            enabled,
        }
    }
}

fn button_width(b: &Builder<'_>, label: &str) -> i32 {
    (b.measure.width(label, Font::Body) + b.px(28)).max(b.px(80))
}

/// Buttons from `x`, wrapping over as many lines as needed.
fn buttons(b: &mut Builder<'_>, (x, y, width): (i32, &mut i32, i32), all: &[Press<'_>]) {
    let (height, gap) = (b.px(32), b.px(8));
    let mut at = x;
    for press in all {
        let wide = button_width(b, press.label).min(width);
        if at + wide > x + width && at > x {
            at = x;
            *y += height + gap;
        }
        let widget = b.add(
            press.id,
            Kind::Button,
            ClientRect::new(at, *y, wide, height),
            press.label,
        );
        widget.access = press.key.map(|key| (key, press.id));
        widget.enabled = press.enabled;
        at += wide + gap;
    }
    if !all.is_empty() {
        *y += height;
    }
}

/// The name and explanation of a setting, and its access key.
type Title<'a> = (&'a str, &'a str, char);

fn switch_row(
    b: &mut Builder<'_>,
    (x, y, width): (i32, &mut i32, i32),
    id: Id,
    (title, hint, key): Title<'_>,
    (on, enabled): (bool, bool),
) {
    let (switch, button) = (b.px(40), b.px(32));
    row(
        b,
        x,
        y,
        width,
        (title, hint, Some((key, id))),
        (switch, button),
        None,
        |b, x, y| {
            let widget = b.add(id, Kind::Switch, ClientRect::new(x, y, switch, button), "");
            widget.name = title.into();
            widget.on = on;
            widget.enabled = enabled;
        },
    );
}

fn drop_row(
    b: &mut Builder<'_>,
    (x, y, width): (i32, &mut i32, i32),
    id: Id,
    (title, hint, key): Title<'_>,
    (value, enabled): (&str, bool),
) {
    let (wide, button) = (b.px(230).min(width - b.px(28)), b.px(32));
    row(
        b,
        x,
        y,
        width,
        (title, hint, Some((key, id))),
        (wide, button),
        None,
        |b, x, y| {
            let widget = b.add(
                id,
                Kind::DropDown,
                ClientRect::new(x, y, wide, button),
                value,
            );
            widget.name = title.into();
            widget.enabled = enabled;
        },
    );
}

/// Lay out the window at `size` for `dpi`, scrolled to `scroll` (kept in range).
pub fn layout(
    data: &PageData,
    size: (i32, i32),
    dpi: u32,
    scroll: Scroll,
    measure: &dyn Measure,
) -> Scene {
    let mut b = Builder {
        measure,
        dpi,
        widgets: Vec::new(),
        area: Area::Fixed,
        editable: data.editable,
        contained: data.container.is_some(),
    };
    if let Content::Guide(of) = &data.content {
        return guide::layout(b, data, of, size, scroll);
    }
    let (width, height) = size;
    let nav = b.px(NAV_WIDTH);

    let (item, gap, side) = (b.px(36), b.px(2), b.px(8));
    // The banner comes first in the focus order; it is placed with the page.
    let banner_at = b.widgets.len();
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

    // The page list.
    let mut y = b.px(6);
    let program = data.container.iter().flat_map(|container| {
        let pages = container.pages.iter().zip(0..);
        pages.map(|((title, icon), at)| (Page::Container(at), *icon, title.as_str()))
    });
    let own = Page::ALL.map(|page| (page, page.icon(), page.title()));
    // After what the clock looks like, before what is about the program as a whole.
    let (clock, whole): (Vec<_>, Vec<_>) = own
        .into_iter()
        .partition(|(page, ..)| !matches!(page, Page::General | Page::Support));
    let entries: Vec<_> = clock.into_iter().chain(program).chain(whole).collect();
    // Closer together where a containing program's pages make the list too long for
    // a low window; the one more is Exit.
    let room = (footer_top - y - b.px(6)) / (entries.len() as i32 + 1) - gap;
    let item = item.min(room.max(b.px(22)));
    for (page, icon, title) in entries {
        let widget = b.add(
            Id::Nav(page),
            Kind::NavItem(icon),
            ClientRect::new(side, y, nav - side * 2, item),
            title,
        );
        widget.on = page == data.page();
        y += item + gap;
    }
    let exit_top = (footer_top - item - b.px(6)).max(y);

    // The preview, above the settings or, in a low window, scrolling with them.
    let content_x = nav;
    let content_width = width - nav - b.px(18);
    let placement = data.preview.placement;
    // Only above the settings that change what it shows.
    let previewed = matches!(
        data.content,
        Content::Clock(_) | Content::Position(_) | Content::Calendar(_)
    );
    let preview_height = b.px(if !previewed {
        0
    } else if data.preview.calendar.is_some() {
        CALENDAR_PREVIEW_HEIGHT
    } else if data.page() == Page::Position || placement.top_of_screen || placement.y_offset != 0 {
        RAISED_PREVIEW_HEIGHT
    } else {
        PREVIEW_HEIGHT
    });
    // Room for a tooltip of more lines, also while it is not shown: the page must
    // not move when its format gets the keyboard.
    let tooltip = data
        .preview
        .tooltip
        .as_ref()
        .filter(|_| previewed)
        .map(|tooltip| tooltip_size(&b, &tooltip.text, content_width));
    let mut preview_height = preview_height;
    if let Some(size) = tooltip {
        let fits = |height| {
            let preview = ClientRect::new(0, 0, content_width, height);
            let clock = preview_taskbar(&data.preview, preview, dpi).clock;
            place_tooltip(size, clock, preview, dpi).is_some()
        };
        let enough = preview_height * 2 + size.1;
        while preview_height < enough && !fits(preview_height) {
            preview_height += b.px(4);
        }
    }
    let pinned = height
        >= b.px(PINNED_PREVIEW_HEIGHT)
            .max(preview_height + b.px(BELOW_PINNED));

    // The banner is above the preview and pinned or scrolling with it. Without a preview
    // it scrolls with the settings.
    let start = b.widgets.len();
    b.area = if pinned && previewed {
        Area::Fixed
    } else {
        Area::Page
    };
    let top = b.px(6);
    let banner_height = banner(&mut b, data, content_x, top, content_width);
    let preview_top = top + banner_height;
    let viewport_top = if pinned && previewed {
        preview_top + preview_height + b.px(10)
    } else {
        0
    };
    let mut viewport = ClientRect {
        left: nav,
        top: viewport_top,
        right: width,
        bottom: footer_top,
    };

    // The page is laid out unscrolled first, to know how far it can scroll.
    let preview_index = b.widgets.len();
    b.add(
        Id::Preview,
        Kind::Preview,
        ClientRect::new(content_x, preview_top, content_width, preview_height),
        "",
    )
    .name = preview_name(&data.preview);
    let calendar = data.preview.calendar.as_deref().map(|picture| {
        let preview = b.widgets[preview_index].rect;
        let (rect, scaled) = place_calendar(picture, preview, placement.on_left, dpi);
        b.add(Id::CalendarPreview, Kind::Preview, rect, "").name = picture.name.clone();
        (b.widgets.len() - 1, scaled)
    });
    b.area = Area::Page;
    let y = if !previewed {
        preview_top
    } else if pinned {
        viewport_top
    } else {
        preview_top + preview_height + b.px(10)
    };
    let mut list = None;
    let mut beside = false;
    let end = match &data.content {
        Content::Container(_, page) => {
            let (mut x, mut y, mut width) = (content_x, y, content_width);
            if let Some(of) = &page.list {
                let (taken, gap) = (b.px(LIST_WIDTH), b.px(14));
                beside = width >= taken + gap + b.px(BESIDE_LIST);
                if beside || !of.open {
                    let place = ClientRect {
                        left: x,
                        top: y,
                        right: x + if beside { taken } else { width },
                        bottom: footer_top - b.px(4),
                    };
                    list = Some(container::list(&mut b, of, place, scroll.list));
                } else {
                    y += b.px(4);
                    container::back(&mut b, &of.back, (x, &mut y, width));
                }
                if beside {
                    (x, width) = (x + taken + gap, width - taken - gap);
                    viewport.left = x;
                }
            }
            if list.is_none() || beside {
                y = container::page(&mut b, &page.rows, x, y, width);
            }
            y
        }
        Content::Clock(c) => {
            let switch = data
                .container
                .as_ref()
                .and_then(|c| c.clock_switch.as_ref());
            let y = container::page(&mut b, switch, content_x, y, content_width);
            let y = clock::page(&mut b, c, content_x, y, content_width);
            let rows = data.container.iter().flat_map(|c| &c.clock_rows);
            container::page(&mut b, rows, content_x, y, content_width)
        }
        Content::Position(p) => position::page(&mut b, p, content_x, y, content_width),
        Content::Calendar(c) => calendar::page(&mut b, c, content_x, y, content_width),
        Content::General(g) => general::page(&mut b, g, content_x, y, content_width),
        Content::Support(s) => support::page(&mut b, s, content_x, y, content_width),
        Content::Guide(_) => unreachable!("laid out above"),
    };
    let max_scroll = (end + b.px(12) - viewport.bottom).max(0);
    let scroll = scroll.page.clamp(0, max_scroll);
    for widget in &mut b.widgets[start..] {
        if widget.area == Area::Page {
            widget.rect.top -= scroll;
            widget.rect.bottom -= scroll;
        }
    }
    let calendar = calendar.map(|(at, scaled)| (b.widgets[at].rect, scaled));
    let preview = b.widgets[preview_index].rect;
    let taskbar = preview_taskbar(&data.preview, preview, dpi);
    let tooltip = tooltip.and_then(|size| place_tooltip(size, taskbar.clock, preview, dpi));

    // The banner's widgets go before the page list, for the focus order.
    let banner_end = preview_index;
    b.widgets[banner_at..banner_end].rotate_right(banner_end - start);
    if !previewed {
        b.widgets.remove(preview_index);
    }

    // The footer, after the page in the focus order.
    b.area = Area::Fixed;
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
    // It resets the clock, and not the settings of a program that contains it.
    widget.enabled = data.editable && !matches!(data.content, Content::Container(..));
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
    // Last in the focus order, though it sits below the page list.
    let name = data
        .container
        .as_ref()
        .map_or("ElevenClock-rs", |container| &container.name);
    b.add(
        Id::Exit,
        Kind::Link,
        ClientRect::new(side, exit_top, nav - side * 2, item),
        &format!("Exit {name}"),
    )
    .access = Some(('x', Id::Exit));

    Scene {
        size,
        dpi,
        widgets: b.widgets,
        page: Pane {
            viewport,
            scroll,
            max_scroll,
        },
        list,
        beside,
        clock: taskbar.clock,
        second_clock: taskbar.second_clock,
        windows_clock: taskbar.windows_clock,
        tray: taskbar.tray,
        tooltip,
        calendar,
    }
}

/// The welcome text of a first run, or the news of an update with its buttons.
/// Returns the height it takes.
fn banner(b: &mut Builder<'_>, data: &PageData, x: i32, y: i32, width: i32) -> i32 {
    let Some(banner) = &data.banner else {
        return 0;
    };
    let (pad_x, pad_y) = (b.px(14), b.px(10));
    let inner = width - pad_x * 2;
    let text = banner.text();
    let card = b.widgets.len();
    b.add(
        Id::Card(u16::MAX),
        Kind::Card,
        ClientRect::new(x, y, width, 0),
        "",
    );
    let mut at = y + pad_y;
    let tall = b.measure.block(&text, Font::Body, inner);
    b.add(
        Id::Banner,
        Kind::Text {
            font: Font::Body,
            dim: false,
        },
        ClientRect::new(x + pad_x, at, inner, tall),
        &text,
    );
    at += tall;
    if matches!(banner, Banner::Updated(_)) {
        at += b.px(8);
        let press = |id, label| Press {
            id,
            label,
            key: None,
            enabled: true,
        };
        buttons(
            b,
            (x + pad_x, &mut at, inner),
            &[
                press(Id::BannerWhatsNew, "What\u{2019}s new"),
                press(Id::BannerDismiss, "Dismiss"),
            ],
        );
    }
    at += pad_y;
    b.widgets[card].rect.bottom = at;
    at - y + b.px(6)
}

fn preview_name(data: &PreviewData) -> String {
    let clock = format!("Preview: {}", data.lines.join(", "));
    match &data.tooltip {
        Some(tooltip) => format!("{clock}. Tooltip: {}", tooltip.text.replace('\n', ", ")),
        None => clock,
    }
}

/// The tooltip's width and height in a preview that is `room` wide.
fn tooltip_size(b: &Builder<'_>, text: &str, room: i32) -> (i32, i32) {
    let (pad_x, pad_y) = (b.px(TOOLTIP_PAD.0) * 2, b.px(TOOLTIP_PAD.1) * 2);
    let limit = b.px(TOOLTIP_WIDTH).min(room - b.px(16)) - pad_x;
    let widest = text
        .split('\n')
        .map(|line| b.measure.width(line, Font::Small) + 1)
        .max()
        .unwrap_or(0)
        .min(limit);
    (
        widest + pad_x,
        b.measure.block(text, Font::Small, widest) + pad_y,
    )
}

/// The tooltip above the clock or else below it; `None` without room for either.
fn place_tooltip(
    (width, height): (i32, i32),
    clock: ClientRect,
    preview: ClientRect,
    dpi: u32,
) -> Option<ClientRect> {
    let (margin, gap) = (scale_dip(8, dpi), scale_dip(TOOLTIP_GAP, dpi));
    let left = ((clock.left + clock.right - width) / 2)
        .min(preview.right - margin - width)
        .max(preview.left + margin);
    [clock.top - gap - height, clock.bottom + gap]
        .into_iter()
        .find(|top| *top >= preview.top + gap && top + height < preview.bottom)
        .map(|top| ClientRect::new(left, top, width, height))
}

struct Taskbar {
    clock: ClientRect,
    second_clock: Option<ClientRect>,
    windows_clock: Option<ClientRect>,
    tray: ClientRect,
}

/// Where the preview's clocks go: as the placement says, as far as a picture of
/// one taskbar can show it.
fn preview_taskbar(data: &PreviewData, preview: ClientRect, dpi: u32) -> Taskbar {
    let px = |dip| scale_dip(dip, dpi);
    let placement = data.placement;
    let taskbar = taskbar_height(dpi);
    let row = preview.bottom - taskbar;
    let margin = px(8);
    let height = data.clock.1.min(px(CLOCK_HEIGHT));
    let slot = data.clock.0.min(preview.width() - margin * 2);
    let width = (slot + px(placement.extra_width)).min(preview.width() - margin * 2);
    let tray_width = px(52);
    // The place the Windows clock has, and the icons left of it.
    let windows = ClientRect::new(
        preview.right - margin - slot,
        row + (taskbar - height) / 2,
        slot,
        height,
    );
    let tray = ClientRect::new(windows.left - tray_width, row, tray_width, taskbar);
    if data.off {
        return Taskbar {
            clock: ClientRect::new(windows.left, windows.top, 0, 0),
            second_clock: None,
            windows_clock: Some(windows),
            tray,
        };
    }

    let inside = |left: i32, wide: i32| {
        left.clamp(
            preview.left + margin,
            (preview.right - margin - wide).max(preview.left + margin),
        )
    };
    let base_top = if placement.top_of_screen {
        preview.top + px(4)
    } else {
        windows.top
    };
    let top = (base_top + px(placement.y_offset)).clamp(
        preview.top + 1,
        (preview.bottom - height - 1).max(preview.top + 1),
    );
    let shift = px(placement.x_offset);
    let covering_tray = placement.cover_notifications && !placement.on_left;
    let grown = if covering_tray {
        width + tray_width
    } else {
        width
    };
    let at_left = |wide| {
        ClientRect::new(
            inside(preview.left + margin + shift, wide),
            top,
            wide,
            height,
        )
    };
    let at_right = |wide: i32| {
        ClientRect::new(
            inside(preview.right - margin - wide + shift, wide),
            top,
            wide,
            height,
        )
    };
    let clock = if placement.on_left {
        at_left(width)
    } else {
        at_right(grown)
    };
    let second_clock = placement.second_clock.then(|| at_left(width));
    let shows = placement.leaves_windows_clock_place() && !placement.cover_windows_clock;
    Taskbar {
        clock,
        second_clock,
        windows_clock: shows.then_some(windows),
        tray,
    }
}

/// The calendar above the taskbar, at the side the clock is on, made smaller
/// until it fits the preview.
fn place_calendar(
    picture: &CalendarPicture,
    preview: ClientRect,
    on_left: bool,
    dpi: u32,
) -> (ClientRect, u32) {
    let margin = scale_dip(8, dpi);
    let room = (
        preview.width() - margin * 2,
        preview.height() - taskbar_height(dpi) - margin * 2,
    );
    let full = CalendarLayout::new(dpi, picture.options).size;
    let mut scaled = dpi;
    for (size, room) in [(full.width, room.0), (full.height, room.1)] {
        if size > room {
            scaled = scaled.min((i64::from(dpi) * i64::from(room) / i64::from(size)) as u32);
        }
    }
    scaled = scaled.max(24);
    let mut size = CalendarLayout::new(scaled, picture.options).size;
    // Each part is rounded on its own, so the whole can be a little over.
    while scaled > 24 && (size.width > room.0 || size.height > room.1) {
        scaled -= 1;
        size = CalendarLayout::new(scaled, picture.options).size;
    }
    let left = if on_left {
        preview.left + margin
    } else {
        preview.right - margin - size.width
    };
    let top = preview.bottom - taskbar_height(dpi) - margin - size.height;
    (ClientRect::new(left, top, size.width, size.height), scaled)
}
