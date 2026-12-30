//! What the keyboard and the pointer do: focus, hover, scrolling and the open
//! drop-down list. It changes no setting; it answers with [`Act`]s.
use super::{
    Id, Page,
    scene::{Area, Kind, Scene, Scroll},
};
use crate::{
    render::scale_dip,
    settings_model::FORMAT_PARTS,
    ui::{ClientRect, Wheel},
};
use clock_core::TextAlignment;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Tab,
    Enter,
    Space,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F4,
    /// A letter or digit, upper case; only with Alt or in an open list.
    Char(char),
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// Something the user asked for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Act {
    ShowPage(Page),
    Exit,
    /// Insert one of `FORMAT_PARTS` or, from the list, `FORMAT_TOKENS`.
    InsertPart(usize),
    InsertToken(usize),
    /// A drop-down list is to open; the session supplies its entries.
    Open(Id),
    /// An arrow, Home or End on a closed list, which changes the choice.
    Arrow(Id, Key),
    /// Entry `index` of the list of `owner` was chosen.
    Choose(Id, usize),
    StepSize(bool),
    Toggle(Id),
    Align(TextAlignment),
    PickColor(Id),
    /// A letter typed on a closed drop-down, at the given time in milliseconds.
    Type(Id, char, u64),
    /// A button that does something of its own.
    Press(Id),
    Reset,
    Ok,
    Cancel,
    Apply,
}

/// The open drop-down list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Popup {
    pub owner: Id,
    pub items: Vec<String>,
    pub selected: Option<usize>,
    /// The entry the keyboard or the pointer is on.
    pub active: usize,
    /// The first entry shown.
    pub first: usize,
    /// How many entries fit.
    pub rows: usize,
}
impl Popup {
    fn show_active(&mut self) {
        let rows = self.rows.max(1);
        if self.active < self.first {
            self.first = self.active;
        } else if self.active >= self.first + rows {
            self.first = self.active + 1 - rows;
        }
        self.first = self.first.min(self.items.len().saturating_sub(rows));
    }
    fn go(&mut self, to: usize) {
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
    pub fn find(
        &mut self,
        items: &[String],
        from: Option<usize>,
        letter: char,
        now_ms: u64,
    ) -> Option<usize> {
        if now_ms.saturating_sub(self.at_ms) > TYPE_AHEAD_MS {
            self.letters.clear();
        }
        self.at_ms = now_ms;
        self.letters.extend(letter.to_lowercase());
        // The same letter again walks the entries that start with it.
        let first = self.letters.chars().next()?;
        let repeated = self.letters.chars().all(|c| c == first);
        let (wanted, start) = if repeated {
            (first.to_string(), from.map_or(0, |at| at + 1))
        } else {
            (self.letters.clone(), from.unwrap_or(0))
        };
        (0..items.len())
            .map(|step| (start + step) % items.len())
            .find(|&at| starts(&items[at].to_lowercase(), &wanted))
    }
    pub fn clear(&mut self) {
        self.letters.clear();
    }
}

/// Whether the letters lead to this entry. Every time zone starts with its
/// offset, so there any later word counts too: the cities.
fn starts(item: &str, wanted: &str) -> bool {
    item.starts_with(wanted)
        || item.starts_with("(utc")
            && item.split_once(')').is_some_and(|(_, places)| {
                places
                    .match_indices([' ', '('])
                    .any(|(at, _)| places[at + 1..].starts_with(wanted))
            })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct View {
    pub page: Page,
    pub focus: Id,
    /// Show the focus frame and the access keys: the keyboard is in use.
    pub keyboard: bool,
    pub hover: Option<Id>,
    pub pressed: Option<Id>,
    pub scroll: Scroll,
    /// The pointer is over the list beside the page.
    over_list: bool,
    /// The selected entry of that list, and how many there are.
    listed: (Option<Id>, usize),
    pub popup: Option<Popup>,
    wheel: Wheel,
    /// The part button that Tab comes back to.
    part: u8,
    typed: TypeAhead,
}
impl Default for View {
    fn default() -> Self {
        Self {
            page: Page::Clock,
            focus: Id::Nav(Page::Clock),
            keyboard: false,
            hover: None,
            pressed: None,
            scroll: Scroll::default(),
            over_list: false,
            listed: (None, 0),
            popup: None,
            wheel: Wheel::default(),
            part: 0,
            typed: TypeAhead::default(),
        }
    }
}

/// The group of the entries of a list beside the page.
const ENTRIES: u8 = 3;

/// Widgets that are one tab stop together and are walked with the arrow keys.
fn group(id: Id) -> Option<u8> {
    match id {
        Id::Nav(_) => Some(0),
        Id::Insert(_) | Id::More => Some(1),
        Id::Align(_) => Some(2),
        Id::Entry(_) => Some(ENTRIES),
        _ => None,
    }
}

impl View {
    /// A window that opens on `page`.
    pub fn at(page: Page) -> Self {
        Self {
            page,
            focus: Id::Nav(page),
            ..Self::default()
        }
    }

    /// The tab order: the focusable widgets, one for each group.
    pub fn tab_stops(&self, scene: &Scene) -> Vec<Id> {
        let mut stops = Vec::new();
        for widget in scene.widgets.iter().filter(|w| w.focusable()) {
            let chosen = match group(widget.id) {
                Some(0) => widget.id == Id::Nav(self.page),
                Some(1) => {
                    widget.id == self.focus
                        || group(self.focus) != Some(1)
                            && (widget.id == Id::Insert(self.part)
                                || widget.id == Id::More
                                    && usize::from(self.part) >= FORMAT_PARTS.len())
                }
                Some(ENTRIES) if group(self.focus) == Some(ENTRIES) => widget.id == self.focus,
                Some(ENTRIES) => scene.entry().is_some_and(|entry| entry.id == widget.id),
                Some(_) => widget.on,
                None => true,
            };
            if chosen {
                stops.push(widget.id);
            }
        }
        stops
    }

    fn members(scene: &Scene, of: u8) -> Vec<Id> {
        scene
            .widgets
            .iter()
            .filter(|w| w.focusable() && group(w.id) == Some(of))
            .map(|w| w.id)
            .collect()
    }

    /// Give `id` the keyboard and bring it into view.
    pub fn set_focus(&mut self, scene: &Scene, id: Id) {
        self.focus = id;
        match id {
            Id::Insert(part) => self.part = part,
            Id::More => self.part = FORMAT_PARTS.len() as u8,
            _ => {}
        }
        self.reveal(scene, id);
    }

    /// Scroll so that `id`, with a little room, is inside the viewport.
    pub fn reveal(&mut self, scene: &Scene, id: Id) {
        let Some(widget) = scene.widget(id) else {
            return;
        };
        let Some(pane) = scene.pane(widget.area) else {
            return;
        };
        let view = pane.viewport;
        let room = scale_dip(12, scene.dpi);
        let mut rect = widget.rect;
        // A field comes with its card, where the message about it is.
        if matches!(widget.kind, Kind::Edit { .. })
            && let Some(card) = scene.widgets.iter().find(|w| {
                w.kind == Kind::Card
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
        self.scroll_by(scene, widget.area, by);
    }

    fn scroll_by(&mut self, scene: &Scene, area: Area, by: i32) {
        let Some(pane) = scene.pane(area) else {
            return;
        };
        let to = (pane.scroll + by).clamp(0, pane.max_scroll);
        match area {
            Area::List => self.scroll.list = to,
            _ => self.scroll.page = to,
        }
    }

    /// Keep the focus on something that exists and can have it.
    pub fn settle(&mut self, scene: &Scene) {
        if !scene.widget(self.focus).is_some_and(|w| w.focusable()) {
            // Next to what went: the step before it, else the page list.
            self.focus = match self.focus {
                _ if self.page == Page::Guide => Id::Ok,
                Id::Apply => Id::Ok,
                // The row after it, which is always there.
                Id::WindowsNames | Id::SecondZone => Id::StartFrom,
                // A narrow window shows the list or what is selected in it.
                Id::Entry(_) if scene.list.is_none() => scene
                    .widgets
                    .iter()
                    .find(|w| w.area == Area::Page && w.focusable())
                    .map_or(Id::Nav(self.page), |w| w.id),
                _ => scene.entry().map_or(Id::Nav(self.page), |w| w.id),
            };
        }
        self.scroll = scene.scroll();
        // Something else is selected, or the search found something else.
        let entries = scene
            .widgets
            .iter()
            .filter(|w| matches!(w.kind, Kind::Entry { .. }));
        let on = entries.clone().find(|w| w.on).map(|w| w.id);
        let listed = (on, entries.count());
        if listed != self.listed {
            if listed.0 != self.listed.0 {
                self.scroll.page = 0;
            }
            self.listed = listed;
            self.scroll.list = 0;
            if let Some(entry) = scene.entry() {
                self.reveal(scene, entry.id);
            }
        }
    }

    fn step_focus(&mut self, scene: &Scene, forward: bool) {
        let stops = self.tab_stops(scene);
        let all: Vec<Id> = scene
            .widgets
            .iter()
            .filter(|w| w.focusable())
            .map(|w| w.id)
            .collect();
        let Some(from) = all.iter().position(|id| *id == self.focus) else {
            if let Some(first) = stops.first() {
                self.set_focus(scene, *first);
            }
            return;
        };
        let here = group(self.focus);
        let next = (1..all.len())
            .map(|step| {
                let at = if forward {
                    (from + step) % all.len()
                } else {
                    (from + all.len() - step) % all.len()
                };
                all[at]
            })
            .find(|id| stops.contains(id) && (here.is_none() || group(*id) != here));
        if let Some(next) = next {
            self.set_focus(scene, next);
        }
    }

    /// Another page of the guide starts at its top.
    fn turn_page(&mut self) {
        if self.page == Page::Guide {
            self.scroll = Scroll::default();
        }
    }

    /// What pressing `id` asks for.
    pub fn activate(&mut self, scene: &Scene, id: Id) -> Vec<Act> {
        let Some(widget) = scene.widget(id).filter(|w| w.enabled) else {
            return Vec::new();
        };
        let act = match (id, &widget.kind) {
            (Id::Nav(page), _) => {
                self.page = page;
                self.scroll = Scroll::default();
                Act::ShowPage(page)
            }
            (Id::Exit, _) => Act::Exit,
            (Id::Insert(part), _) => Act::InsertPart(usize::from(part)),
            (_, Kind::DropDown) => Act::Open(id),
            (Id::SizeUp, _) => Act::StepSize(true),
            (Id::SizeDown, _) => Act::StepSize(false),
            (_, Kind::Check | Kind::Switch) => Act::Toggle(id),
            (Id::Align(alignment), _) => Act::Align(alignment),
            (_, Kind::Swatch(_)) => Act::PickColor(id),
            (Id::Reset, _) => Act::Reset,
            (Id::Ok, _) => {
                self.turn_page();
                Act::Ok
            }
            (Id::GuideBack, _) => {
                self.turn_page();
                Act::Press(id)
            }
            (Id::Cancel, _) => Act::Cancel,
            (Id::Apply, _) => Act::Apply,
            (_, Kind::Button | Kind::Entry { .. }) => Act::Press(id),
            _ => return Vec::new(),
        };
        vec![act]
    }

    /// Open the list of `owner`; `rows` is how many entries fit on screen.
    pub fn open(&mut self, owner: Id, items: Vec<String>, selected: Option<usize>, rows: usize) {
        if items.is_empty() {
            return;
        }
        let mut popup = Popup {
            owner,
            active: selected.unwrap_or(0),
            selected,
            items,
            first: 0,
            rows: rows.max(1),
        };
        // The chosen entry in the middle, as far as the ends allow.
        popup.first = popup.active.saturating_sub(popup.rows / 2);
        popup.show_active();
        self.popup = Some(popup);
        self.typed.clear();
    }

    pub fn close_popup(&mut self) -> bool {
        self.popup.take().is_some()
    }

    fn choose(&mut self, index: usize) -> Vec<Act> {
        let Some(popup) = self.popup.take() else {
            return Vec::new();
        };
        if index >= popup.items.len() {
            return Vec::new();
        }
        match popup.owner {
            Id::More => vec![Act::InsertToken(index)],
            owner => vec![Act::Choose(owner, index)],
        }
    }

    fn popup_key(&mut self, key: Key, modifiers: Modifiers, now_ms: u64) -> Vec<Act> {
        let Some(mut popup) = self.popup.take() else {
            return Vec::new();
        };
        let page = popup.rows.saturating_sub(1).max(1);
        match key {
            Key::Escape | Key::F4 => return Vec::new(),
            Key::Up if modifiers.alt => {
                self.popup = Some(popup);
                let active = self.popup.as_ref().map_or(0, |p| p.active);
                return self.choose(active);
            }
            Key::Enter | Key::Space | Key::Tab => {
                let active = popup.active;
                self.popup = Some(popup);
                return self.choose(active);
            }
            Key::Up => popup.go(popup.active.saturating_sub(1)),
            Key::Down => popup.go(popup.active + 1),
            Key::PageUp => popup.go(popup.active.saturating_sub(page)),
            Key::PageDown => popup.go(popup.active + page),
            Key::Home => popup.go(0),
            Key::End => popup.go(usize::MAX),
            Key::Char(letter) => {
                let from = Some(popup.active);
                if let Some(at) = self.typed.find(&popup.items, from, letter, now_ms) {
                    popup.go(at);
                }
            }
            Key::Left | Key::Right => {}
        }
        self.popup = Some(popup);
        Vec::new()
    }

    /// Alt with a letter.
    fn access_key(&mut self, scene: &Scene, letter: char) -> Vec<Act> {
        let target = scene.widgets.iter().find_map(|w| {
            w.access
                .filter(|(key, _)| key.to_ascii_uppercase() == letter)
                .map(|(_, target)| target)
        });
        let Some(target) = target else {
            return Vec::new();
        };
        // A segmented choice is entered at what is chosen.
        let target = match target {
            Id::Align(_) => scene
                .widgets
                .iter()
                .find(|w| matches!(w.id, Id::Align(_)) && w.on)
                .map_or(target, |w| w.id),
            other => other,
        };
        let Some(widget) = scene.widget(target).filter(|w| w.focusable()) else {
            return Vec::new();
        };
        let presses = matches!(
            widget.kind,
            Kind::Button | Kind::Primary | Kind::Check | Kind::Switch | Kind::Link
        );
        self.set_focus(scene, target);
        if presses {
            self.activate(scene, target)
        } else {
            Vec::new()
        }
    }

    /// The arrow keys come to `to` in its group. Pages and choices are selected as they are
    /// walked, unless the list would go away under the keyboard.
    fn walk(&mut self, scene: &Scene, to: Id) -> Vec<Act> {
        self.set_focus(scene, to);
        match group(to) {
            Some(1) => Vec::new(),
            Some(ENTRIES) if !scene.beside => Vec::new(),
            _ => self.activate(scene, to),
        }
    }

    /// A key while the window has it. `editing` is the edit control with the
    /// keyboard, which keeps every key not handled here.
    ///
    /// Returns the acts and whether the key was used.
    pub fn key(
        &mut self,
        scene: &Scene,
        key: Key,
        modifiers: Modifiers,
        now_ms: u64,
    ) -> (Vec<Act>, bool) {
        let editing = matches!(
            scene.widget(self.focus).map(|w| &w.kind),
            Some(Kind::Edit { .. })
        );
        if self.popup.is_some() {
            self.keyboard = true;
            return (self.popup_key(key, modifiers, now_ms), true);
        }
        if modifiers.ctrl && !modifiers.alt {
            let pages: Vec<Page> = scene
                .widgets
                .iter()
                .filter_map(|widget| match widget.id {
                    Id::Nav(page) => Some(page),
                    _ => None,
                })
                .collect();
            // The guide has no page list.
            if pages.is_empty() {
                return (Vec::new(), false);
            }
            let step = match key {
                Key::Tab if modifiers.shift => pages.len() - 1,
                Key::Tab | Key::PageDown => 1,
                Key::PageUp => pages.len() - 1,
                _ => return (Vec::new(), false),
            };
            self.keyboard = true;
            let here = pages.iter().position(|p| *p == self.page).unwrap_or(0);
            let page = pages[(here + step) % pages.len()];
            self.page = page;
            self.scroll = Scroll::default();
            self.focus = Id::Nav(page);
            return (vec![Act::ShowPage(page)], true);
        }
        if modifiers.alt {
            return match key {
                Key::Down | Key::Up
                    if scene
                        .widget(self.focus)
                        .is_some_and(|w| w.kind == Kind::DropDown) =>
                {
                    self.keyboard = true;
                    (vec![Act::Open(self.focus)], true)
                }
                Key::Char(letter) => {
                    self.keyboard = true;
                    let used = scene.widgets.iter().any(|w| {
                        w.access
                            .is_some_and(|(key, _)| key.to_ascii_uppercase() == letter)
                    });
                    (self.access_key(scene, letter), used)
                }
                _ => (Vec::new(), false),
            };
        }
        let kind = scene.widget(self.focus).map(|w| w.kind.clone());
        let used = |acts| (acts, true);
        match key {
            Key::Tab => {
                self.keyboard = true;
                self.step_focus(scene, !modifiers.shift);
                used(Vec::new())
            }
            Key::Escape => used(vec![Act::Cancel]),
            // Enter is a new line in the multi-line editor.
            Key::Enter if kind == Some(Kind::Edit { multiline: true }) => (Vec::new(), false),
            // Enter in these fields does what their button does.
            Key::Enter if self.focus == Id::SaveName => used(self.activate(scene, Id::Save)),
            Key::Enter if self.focus == Id::Link => used(self.activate(scene, Id::Review)),
            // These act on their own; closing the window would be a surprise.
            Key::Enter if matches!(self.focus, Id::ContainerText(_)) => used(Vec::new()),
            Key::Enter => match kind {
                // Enter on a button presses it; elsewhere it is OK.
                Some(
                    Kind::Button
                    | Kind::Entry { .. }
                    | Kind::Primary
                    | Kind::Chip
                    | Kind::Link
                    | Kind::Swatch(_)
                    | Kind::DropDown,
                ) => used(self.activate(scene, self.focus)),
                _ => used(self.activate(scene, Id::Ok)),
            },
            // A number field steps with the arrows.
            Key::Up | Key::Down if self.focus == Id::Size => {
                used(vec![Act::StepSize(key == Key::Up)])
            }
            // From the search into what it found.
            Key::Down
                if matches!(self.focus, Id::ContainerText(_))
                    && scene
                        .widget(self.focus)
                        .is_some_and(|w| w.area == Area::Fixed) =>
            {
                self.keyboard = true;
                used(match scene.entry().map(|entry| entry.id) {
                    Some(entry) => self.walk(scene, entry),
                    None => Vec::new(),
                })
            }
            _ if editing => (Vec::new(), false),
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End
                if kind == Some(Kind::DropDown) && group(self.focus).is_none() =>
            {
                self.keyboard = true;
                used(vec![Act::Arrow(self.focus, key)])
            }
            Key::Space => used(self.activate(scene, self.focus)),
            Key::F4 if kind == Some(Kind::DropDown) => used(vec![Act::Open(self.focus)]),
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End => {
                self.keyboard = true;
                match group(self.focus) {
                    Some(of) => {
                        let members = Self::members(scene, of);
                        let at = members.iter().position(|id| *id == self.focus).unwrap_or(0);
                        let to = match key {
                            Key::Up | Key::Left => at.saturating_sub(1),
                            Key::Down | Key::Right => (at + 1).min(members.len().saturating_sub(1)),
                            Key::Home => 0,
                            _ => members.len().saturating_sub(1),
                        };
                        let Some(&to) = members.get(to) else {
                            return used(Vec::new());
                        };
                        used(self.walk(scene, to))
                    }
                    // Elsewhere they scroll the page.
                    None => {
                        let line = scale_dip(40, scene.dpi);
                        let by = match key {
                            Key::Up => -line,
                            Key::Down => line,
                            Key::Home => -scene.page.max_scroll,
                            Key::End => scene.page.max_scroll,
                            _ => 0,
                        };
                        self.scroll_by(scene, Area::Page, by);
                        used(Vec::new())
                    }
                }
            }
            Key::PageUp | Key::PageDown => {
                let forward = key == Key::PageDown;
                if let (Some(ENTRIES), Some(pane)) = (group(self.focus), scene.list) {
                    self.keyboard = true;
                    let members = Self::members(scene, ENTRIES);
                    let at = members.iter().position(|id| *id == self.focus).unwrap_or(0);
                    let step = (pane.viewport.height() / scale_dip(34, scene.dpi)).max(2) - 1;
                    let to = if forward {
                        (at + step as usize).min(members.len().saturating_sub(1))
                    } else {
                        at.saturating_sub(step as usize)
                    };
                    return used(match members.get(to) {
                        Some(&to) => self.walk(scene, to),
                        None => Vec::new(),
                    });
                }
                let by = scene.page.viewport.height() * 4 / 5;
                self.scroll_by(scene, Area::Page, if forward { by } else { -by });
                used(Vec::new())
            }
            Key::F4 => (Vec::new(), false),
            // A letter picks an entry of a closed list, as in a combo box.
            Key::Char(letter)
                if kind == Some(Kind::DropDown)
                    && group(self.focus).is_none()
                    && !modifiers.ctrl =>
            {
                self.keyboard = true;
                used(vec![Act::Type(self.focus, letter, now_ms)])
            }
            Key::Char(_) => (Vec::new(), false),
        }
    }

    /// Whether this changes the picture. Most moves stay on the same widget, and
    /// drawing again measures every text of the page.
    pub fn pointer_move(&mut self, scene: &Scene, x: i32, y: i32) -> bool {
        let before = self.hover;
        self.hover = scene.hit(x, y).map(|w| w.id);
        // Only the wheel asks for this; it is not drawn.
        self.over_list = scene.list.is_some_and(|pane| pane.viewport.contains(x, y));
        self.hover != before
    }
    pub fn pointer_leave(&mut self) {
        self.hover = None;
    }
    /// A press moves the keyboard to what was pressed.
    pub fn pointer_down(&mut self, scene: &Scene, x: i32, y: i32) {
        self.keyboard = false;
        self.pressed = None;
        if self.close_popup() {
            return;
        }
        if let Some(widget) = scene.hit(x, y) {
            self.pressed = Some(widget.id);
            self.focus = match widget.id {
                Id::SizeUp | Id::SizeDown => Id::Size,
                id => id,
            };
            match widget.id {
                Id::Insert(part) => self.part = part,
                Id::More => self.part = FORMAT_PARTS.len() as u8,
                _ => {}
            }
        }
    }
    /// A click is a press and a release on the same widget.
    pub fn pointer_up(&mut self, scene: &Scene, x: i32, y: i32) -> Vec<Act> {
        let pressed = self.pressed.take();
        match (pressed, scene.hit(x, y).map(|w| w.id)) {
            (Some(down), Some(up)) if down == up => self.activate(scene, up),
            _ => Vec::new(),
        }
    }

    /// A turn of the wheel, positive away from the user: three entries a notch in
    /// a list, and the page by pixels, so that a touchpad scrolls it smoothly.
    /// Several turns can share a frame, so `scene` may be of before the last ones.
    /// Returns whether this changes the picture.
    pub fn wheel(&mut self, scene: &Scene, delta: i32) -> bool {
        if let Some(popup) = &mut self.popup {
            let before = popup.first;
            popup.scroll(self.wheel.turn(delta * 3));
            return popup.first != before;
        }
        let by = self.wheel.turn(delta * scale_dip(60, scene.dpi));
        let (pane, at) = match scene.list {
            Some(list) if self.over_list || !scene.beside => (list, &mut self.scroll.list),
            _ => (scene.page, &mut self.scroll.page),
        };
        let before = *at;
        *at = (before + by).clamp(0, pane.max_scroll);
        *at != before
    }

    /// Whether this changes the picture, as for [`Self::pointer_move`].
    pub fn popup_hover(&mut self, row: usize) -> bool {
        let Some(popup) = &mut self.popup else {
            return false;
        };
        let at = popup.first + row;
        if at >= popup.items.len() || at == popup.active {
            return false;
        }
        popup.active = at;
        true
    }
    pub fn popup_click(&mut self, row: usize) -> Vec<Act> {
        match &self.popup {
            Some(popup) => self.choose(popup.first + row),
            None => Vec::new(),
        }
    }
    /// A screen reader selected an entry.
    pub fn popup_select(&mut self, index: usize) -> Vec<Act> {
        self.choose(index)
    }

    /// Up and Down on a closed drop-down change the choice, as in a Windows
    /// combo box; `count` entries, `selected` of them now.
    pub fn closed_choice(key: Key, selected: Option<usize>, count: usize) -> Option<usize> {
        let last = count.checked_sub(1)?;
        let to = match (key, selected) {
            (Key::Down | Key::Right, Some(at)) => (at + 1).min(last),
            (Key::Up | Key::Left, Some(at)) => at.saturating_sub(1),
            (Key::Down | Key::Right | Key::Up | Key::Left, None) => 0,
            (Key::Home, _) => 0,
            (Key::End, _) => last,
            _ => return None,
        };
        (Some(to) != selected).then_some(to)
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
