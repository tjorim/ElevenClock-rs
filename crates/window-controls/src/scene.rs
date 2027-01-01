//! A laid-out set of controls shared by painting, pointer input and accessibility.

use crate::{
    geometry::{ClientRect, scale_dip},
    paint::Font,
    theme::Rgb,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Kind<Icon> {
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
    /// A preview drawn by the host.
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
pub struct Widget<Id, Icon> {
    pub id: Id,
    pub kind: Kind<Icon>,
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
impl<Id, Icon> Widget<Id, Icon> {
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
pub struct Scene<Id, Icon> {
    pub size: (i32, i32),
    pub dpi: u32,
    pub widgets: Vec<Widget<Id, Icon>>,
    pub page: Pane,
    /// The entries of the page's list, while they show.
    pub list: Option<Pane>,
    /// The page shows as well as its list.
    pub beside: bool,
}
impl<Id: PartialEq, Icon> Scene<Id, Icon> {
    pub fn widget(&self, id: Id) -> Option<&Widget<Id, Icon>> {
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
    pub fn entry(&self) -> Option<&Widget<Id, Icon>> {
        let mut entries = self
            .widgets
            .iter()
            .filter(|w| matches!(w.kind, Kind::Entry { .. }));
        let first = entries.clone().next();
        entries.find(|w| w.on).or(first)
    }
    /// The part of `widget` on screen.
    pub fn visible(&self, widget: &Widget<Id, Icon>) -> Option<ClientRect> {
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
    pub fn hit(&self, x: i32, y: i32) -> Option<&Widget<Id, Icon>> {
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

    /// Scroll so that `id`, with a little room, is inside the viewport.
    pub fn reveal(&self, id: Id, scroll: &mut Scroll) {
        let Some(widget) = self.widget(id) else {
            return;
        };
        let Some(pane) = self.pane(widget.area) else {
            return;
        };
        let view = pane.viewport;
        let room = scale_dip(12, self.dpi);
        let mut rect = widget.rect;
        // A field comes with its card, where the message about it is.
        if matches!(widget.kind, Kind::Edit { .. })
            && let Some(card) = self.widgets.iter().find(|w| {
                matches!(w.kind, Kind::Card)
                    && w.rect.top <= rect.top
                    && w.rect.bottom >= rect.bottom
                    && w.rect.left <= rect.left
                    && w.rect.right >= rect.right
            })
            && card.rect.height() + room * 2 <= view.height()
        {
            rect = card.rect;
        }
        let by = if rect.top - room < view.top {
            rect.top - room - view.top
        } else if rect.bottom + room > view.bottom {
            (rect.bottom + room - view.bottom).min(rect.top - room - view.top)
        } else {
            0
        };
        self.scroll_by(widget.area, by, scroll);
    }

    pub fn scroll_by(&self, area: Area, by: i32, scroll: &mut Scroll) {
        let Some(pane) = self.pane(area) else {
            return;
        };
        let to = (pane.scroll + by).clamp(0, pane.max_scroll);
        match area {
            Area::List => scroll.list = to,
            _ => scroll.page = to,
        }
    }
}
