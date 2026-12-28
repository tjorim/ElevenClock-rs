//! The calendar pop-up as a screen reader sees it: its elements, their names and
//! places, what a UI Automation client can ask it to do, and what is announced
//! when it changes. Portable; `provider.rs` serves it through UI Automation.
//!
//! ```text
//! Calendar
//! ├─ "December 2026"          the month title
//! ├─ Previous month, Next month
//! ├─ "December 2026"          the grid: 6 rows, 7 columns
//! │  ├─ Monday .. Sunday      column headers
//! │  └─ per row: "Week 49" (unless hidden), then 7 days
//! ├─ Today                    unless hidden
//! ├─ "2652.7"                 the selected day in the clock format, unless hidden
//! ├─ Copy                     hidden with it
//! └─ ""                       how the last copy went; a live region, always there
//! ```
//!
//! With three months side by side there are three titles and three grids, one
//! per month and named after it, in the same order: the titles before the
//! buttons and the grids after them. A grid holds only its month's days, so each
//! date is there once; a row without any of them has no week header. The stacked
//! view has the same three grids, from the top, under one title.
//!
//! The continuous view is one grid of 10 rows. The months of its strip are texts
//! in it, each before the first week that goes with it.
//!
//! Days and week headers are identified by their date, not their place, so
//! another month is made of other elements. So are the titles and grids of one
//! month among three, which are identified by their month. A single title or grid
//! stays the same element whatever month it shows.
use super::{
    CalendarLayout, ClientRect, DayLine, Focus, HitTarget, PopupOutcome, handle_click, header_title,
};
use clock_core::{
    CalendarOptions, CalendarView, DateNames,
    calendar::{
        CalendarDay, CalendarState, DAYS_PER_WEEK, MAX_YEAR, MIN_YEAR, MonthSpan, YearMonth,
    },
};
use time::{Date, Month};

/// Name of the pop-up as a whole.
pub const ROOT_NAME: &str = "Calendar";

/// Everything a UI Automation thread may read: a copy, never a reference into the
/// window.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub state: CalendarState,
    pub day: DayLine,
    pub focus: Focus,
    /// Whether the window has the keyboard.
    pub active: bool,
    /// Screen position of the client area, in physical pixels.
    pub origin: (i32, i32),
    pub layout: CalendarLayout,
}

/// Which title or grid: the only one there is, or that of a month among three.
pub type MonthKey = Option<YearMonth>;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Element {
    Root,
    Title(MonthKey),
    PreviousMonth,
    NextMonth,
    Grid(MonthKey),
    /// A month named in the continuous view's strip.
    MonthSpan(YearMonth),
    /// A grid's weekday column, `0..7`.
    ColumnHeader(MonthKey, u8),
    /// A row's ISO week, identified by the date of the first day of that row
    /// that its grid holds.
    WeekHeader(Date),
    Day(Date),
    Today,
    SelectedDay,
    Copy,
    CopyStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Pane,
    Text,
    Button,
    Calendar,
    HeaderItem,
    DataItem,
}

/// The day's full date and, where week numbers are shown, its ISO week, for
/// example `"Tuesday 13 October 2026, week 42"`.
pub fn day_name(
    state: &CalendarState,
    date: Date,
    options: CalendarOptions,
    names: &DateNames,
) -> String {
    let mut name = format!(
        "{} {} {} {}",
        names.weekday(date.weekday()),
        date.day(),
        names.month(date.month(), true),
        date.year(),
    );
    if !options.hide_week_numbers {
        name = format!("{name}, week {}", state.rule().week_number(date).week);
    }
    name
}

/// The keys of the grids, from the left or the top.
fn grid_keys(state: &CalendarState) -> impl Iterator<Item = MonthKey> + '_ {
    (0..state.grids()).map(|slot| key_at(state, slot))
}

fn key_at(state: &CalendarState, slot: usize) -> MonthKey {
    state.month_at(slot).filter(|_| state.grids() > 1)
}

/// The keys of the titles, from the left. Only side by side has one per month.
fn title_keys(state: &CalendarState) -> impl Iterator<Item = MonthKey> + '_ {
    let side_by_side = state.view() == CalendarView::SideBySide;
    let count = if side_by_side { state.grids() } else { 1 };
    (0..count).map(move |slot| state.month_at(slot).filter(|_| side_by_side))
}

/// The place on screen of the grid with `key`, if it is there.
pub fn slot(state: &CalendarState, key: MonthKey) -> Option<usize> {
    match key {
        None => (state.grids() == 1).then_some(0),
        Some(month) => state.slot_of(month).filter(|_| state.grids() > 1),
    }
}

/// The place of the title with `key`, counted from the left.
fn title_slot(state: &CalendarState, key: MonthKey) -> Option<usize> {
    title_keys(state).position(|title| title == key)
}

/// The grid cell that shows `date`: the grid's place, row, column and the day.
pub fn cell(state: &CalendarState, date: Date) -> Option<(usize, usize, usize, CalendarDay)> {
    let place = if state.grids() == 1 {
        0
    } else {
        state.slot_of(YearMonth::of(date))?
    };
    state
        .grid_at(place)?
        .weeks()
        .iter()
        .enumerate()
        .find_map(|(row, week)| {
            week.days
                .iter()
                .enumerate()
                .find(|(_, day)| day.date == date && state.shows(day))
                .map(|(col, day)| (place, row, col, *day))
        })
}

/// The months named in the strip; none in the other views.
fn month_spans(state: &CalendarState) -> Vec<MonthSpan> {
    state
        .grid_at(0)
        .filter(|_| state.view() == CalendarView::Continuous)
        .map_or_else(Vec::new, |grid| grid.month_spans().collect())
}

/// The first day of row `row` that the grid in place `slot` holds.
pub fn row_start(state: &CalendarState, slot: usize, row: usize) -> Option<Date> {
    state
        .grid_at(slot)?
        .weeks()
        .get(row)?
        .days
        .iter()
        .find(|day| state.shows(day))
        .map(|day| day.date)
}

/// The grid and row of the week header identified by `first`.
fn row_of_week(state: &CalendarState, first: Date) -> Option<(usize, usize)> {
    let (slot, row, ..) = cell(state, first)?;
    (row_start(state, slot, row) == Some(first)).then_some((slot, row))
}

/// The rows of the grid in place `slot` that a client counts: all of an only
/// grid, and of a month's own grid those that hold one of its days.
pub fn rows(state: &CalendarState, slot: usize) -> usize {
    (0..state.grid_rows(slot))
        .filter(|row| row_start(state, slot, *row).is_some())
        .count()
}

/// The place of the grid in `slot`: from its column headers, or its heading in
/// the stacked view, down to its last row. The stacked view's one row of column
/// headers is part of the top grid's place.
fn grid_rect(layout: &CalendarLayout, state: &CalendarState, slot: usize) -> ClientRect {
    let header = layout.week_header.unwrap_or(layout.weekday_headers[0]);
    let left = layout.strip.unwrap_or(header).left;
    let top = if state.view() == CalendarView::Stacked && slot > 0 {
        layout.heading_rect(state, slot).top
    } else {
        header.top
    };
    let row = state.grid_rows(slot).saturating_sub(1);
    let last = layout.day_rect(state, slot, row, DAYS_PER_WEEK - 1);
    ClientRect {
        left: layout.in_month(slot, ClientRect::new(left, top, 0, 0)).left,
        top,
        right: last.right,
        bottom: last.bottom,
    }
}

impl Element {
    /// Whether the element is in the tree now.
    pub fn exists(self, snapshot: &Snapshot) -> bool {
        match self {
            Self::Title(key) => title_slot(&snapshot.state, key).is_some(),
            Self::Grid(key) => slot(&snapshot.state, key).is_some(),
            Self::MonthSpan(month) => month_spans(&snapshot.state)
                .iter()
                .any(|span| span.month == month),
            Self::ColumnHeader(key, col) => {
                slot(&snapshot.state, key).is_some() && usize::from(col) < DAYS_PER_WEEK
            }
            Self::WeekHeader(first) => {
                !snapshot.layout.options.hide_week_numbers
                    && row_of_week(&snapshot.state, first).is_some()
            }
            Self::Day(date) => cell(&snapshot.state, date).is_some(),
            Self::Today => !snapshot.layout.options.hide_today,
            Self::SelectedDay | Self::Copy => !snapshot.layout.options.hide_selected_day,
            _ => true,
        }
    }

    pub fn parent(self, snapshot: &Snapshot) -> Option<Self> {
        match self {
            Self::Root => None,
            Self::ColumnHeader(key, _) => Some(Self::Grid(key)),
            Self::MonthSpan(_) => Some(Self::Grid(None)),
            Self::WeekHeader(date) | Self::Day(date) => Some(Self::grid_of(snapshot, date)),
            _ => Some(Self::Root),
        }
    }

    /// The grid that holds `date`.
    pub fn grid_of(snapshot: &Snapshot, date: Date) -> Self {
        let month = YearMonth::of(date);
        Self::Grid((snapshot.state.grids() > 1).then_some(month))
    }

    pub fn children(self, snapshot: &Snapshot) -> Vec<Self> {
        match self {
            Self::Root => title_keys(&snapshot.state)
                .map(Self::Title)
                .chain([Self::PreviousMonth, Self::NextMonth])
                .chain(grid_keys(&snapshot.state).map(Self::Grid))
                .chain([Self::Today, Self::SelectedDay, Self::Copy, Self::CopyStatus])
                .filter(|element| element.exists(snapshot))
                .collect(),
            Self::Grid(key) => {
                let state = &snapshot.state;
                let Some(grid) = slot(state, key).and_then(|slot| state.grid_at(slot)) else {
                    return Vec::new();
                };
                let mut children: Vec<_> = (0..DAYS_PER_WEEK as u8)
                    .map(|col| Self::ColumnHeader(key, col))
                    .collect();
                let spans = month_spans(state);
                for (row, week) in grid.weeks().iter().enumerate() {
                    children.extend(
                        spans
                            .iter()
                            .find(|span| span.row == row)
                            .map(|span| Self::MonthSpan(span.month)),
                    );
                    let mut days = week.days.iter().filter(|day| state.shows(day)).peekable();
                    children.extend(
                        days.peek()
                            .map(|day| Self::WeekHeader(day.date))
                            .filter(|_| !snapshot.layout.options.hide_week_numbers),
                    );
                    children.extend(days.map(|day| Self::Day(day.date)));
                }
                children
            }
            _ => Vec::new(),
        }
    }

    /// The sibling after this one, or before it.
    pub fn sibling(self, snapshot: &Snapshot, next: bool) -> Option<Self> {
        let siblings = self.parent(snapshot)?.children(snapshot);
        let at = siblings.iter().position(|element| *element == self)?;
        let at = if next {
            at.checked_add(1)?
        } else {
            at.checked_sub(1)?
        };
        siblings.get(at).copied()
    }

    pub const fn kind(self) -> Kind {
        match self {
            Self::Root => Kind::Pane,
            Self::Title(_) | Self::MonthSpan(_) | Self::SelectedDay | Self::CopyStatus => {
                Kind::Text
            }
            Self::PreviousMonth | Self::NextMonth | Self::Today | Self::Copy => Kind::Button,
            Self::Grid(_) => Kind::Calendar,
            Self::ColumnHeader(..) | Self::WeekHeader(_) => Kind::HeaderItem,
            Self::Day(_) => Kind::DataItem,
        }
    }

    pub fn name(self, snapshot: &Snapshot) -> String {
        let state = &snapshot.state;
        match self {
            Self::Root => ROOT_NAME.into(),
            Self::Title(key) | Self::Grid(key) => {
                header_title(snapshot.day.names(), key.unwrap_or_else(|| state.shown()))
            }
            Self::MonthSpan(month) => header_title(snapshot.day.names(), month),
            Self::PreviousMonth => "Previous month".into(),
            Self::NextMonth => "Next month".into(),
            Self::Today => "Today".into(),
            // Lines are read as the clock reads its own.
            Self::SelectedDay => snapshot.day.text().replace('\n', ", "),
            Self::Copy => "Copy".into(),
            Self::CopyStatus => snapshot.day.status().replace('\n', " "),
            Self::ColumnHeader(_, col) => state
                .rule()
                .weekdays()
                .get(usize::from(col))
                .map_or_else(String::new, |day| snapshot.day.names().weekday(*day).into()),
            Self::WeekHeader(first) => format!("Week {}", state.rule().week_number(first).week),
            // Today is only marked visually otherwise.
            Self::Day(date) => {
                let name = day_name(state, date, snapshot.layout.options, snapshot.day.names());
                if date == state.today() {
                    format!("{name}, today")
                } else {
                    name
                }
            }
        }
    }

    pub fn automation_id(self) -> String {
        // Among three, the month is part of the id.
        let of = |key: MonthKey| {
            key.map_or_else(String::new, |month| {
                format!("-{}-{:02}", month.year(), u8::from(month.month()))
            })
        };
        match self {
            Self::Root => "ElevenClock-rs.Calendar".into(),
            Self::Title(key) => format!("Month{}", of(key)),
            Self::PreviousMonth => "PreviousMonth".into(),
            Self::NextMonth => "NextMonth".into(),
            Self::Grid(key) => format!("Grid{}", of(key)),
            Self::MonthSpan(month) => format!("MonthSpan{}", of(Some(month))),
            Self::ColumnHeader(key, col) => format!("Weekday{}-{col}", of(key)),
            Self::WeekHeader(first) => format!("Week-{first}"),
            Self::Day(date) => format!("Day-{date}"),
            Self::Today => "Today".into(),
            Self::SelectedDay => "SelectedDay".into(),
            Self::Copy => "Copy".into(),
            Self::CopyStatus => "CopyStatus".into(),
        }
    }

    /// Days past the supported range are shown but cannot be chosen.
    pub fn is_enabled(self, snapshot: &Snapshot) -> bool {
        match self {
            Self::Day(date) => cell(&snapshot.state, date).is_some_and(|(.., day)| day.in_range),
            _ => true,
        }
    }

    /// Whether clients list it: the status says nothing until a copy was tried.
    pub fn is_listed(self, snapshot: &Snapshot) -> bool {
        self != Self::CopyStatus || snapshot.day.copied().is_some()
    }

    pub fn is_focusable(self, snapshot: &Snapshot) -> bool {
        // The grid that takes the keyboard is the current month's.
        if let Self::Grid(_) = self {
            return self == Self::grid_of(snapshot, snapshot.state.cursor());
        }
        matches!(
            self,
            Self::PreviousMonth | Self::NextMonth | Self::Day(_) | Self::Today | Self::Copy
        ) && self.is_enabled(snapshot)
    }

    /// Client rectangle in physical pixels.
    pub fn rect(self, snapshot: &Snapshot) -> Option<ClientRect> {
        let layout = &snapshot.layout;
        match self {
            Self::Root => Some(ClientRect::new(0, 0, layout.size.width, layout.size.height)),
            Self::Title(key) => title_slot(&snapshot.state, key)
                .map(|slot| layout.in_month(slot, layout.header_title)),
            Self::PreviousMonth => Some(layout.prev_button),
            Self::NextMonth => Some(layout.next_button),
            Self::Grid(key) => {
                slot(&snapshot.state, key).map(|slot| grid_rect(layout, &snapshot.state, slot))
            }
            Self::MonthSpan(month) => month_spans(&snapshot.state)
                .iter()
                .find(|span| span.month == month)
                .and_then(|span| layout.span_rect(span.row, span.rows)),
            Self::ColumnHeader(key, col) => slot(&snapshot.state, key)
                .zip(layout.weekday_headers.get(usize::from(col)))
                .map(|(slot, rect)| layout.in_month(slot, *rect)),
            Self::WeekHeader(first) => row_of_week(&snapshot.state, first)
                .and_then(|(slot, row)| layout.week_rect(&snapshot.state, slot, row)),
            Self::Day(date) => cell(&snapshot.state, date)
                .map(|(slot, row, col, _)| layout.day_rect(&snapshot.state, slot, row, col)),
            Self::Today => layout.today_button,
            Self::SelectedDay => layout.day_text,
            Self::CopyStatus => Some(snapshot.status_rect()),
            Self::Copy => layout.copy_button,
        }
    }

    /// The deepest element at a client point.
    pub fn at(snapshot: &Snapshot, x: i32, y: i32) -> Self {
        // Without the selected day, a failed copy is shown over the title.
        if snapshot.layout.options.hide_selected_day
            && snapshot.day.failed()
            && snapshot.status_rect().contains(x, y)
        {
            return Self::CopyStatus;
        }
        let holds = |element: &Self| {
            element
                .rect(snapshot)
                .is_some_and(|rect| rect.contains(x, y))
        };
        title_keys(&snapshot.state)
            .map(Self::Title)
            .chain([
                Self::PreviousMonth,
                Self::NextMonth,
                Self::Today,
                Self::SelectedDay,
                Self::Copy,
            ])
            .find(holds)
            .or_else(|| {
                // The grid under the point, then what of it is there.
                let grid = grid_keys(&snapshot.state).map(Self::Grid).find(holds)?;
                grid.children(snapshot)
                    .into_iter()
                    .find(holds)
                    .or(Some(grid))
            })
            .unwrap_or(Self::Root)
    }

    /// The element that has, or would have, the keyboard. On the grid that is
    /// the selected day or, after browsing, the same day of the current month.
    pub fn focus_target(snapshot: &Snapshot) -> Self {
        match snapshot.focus {
            Focus::PreviousMonth => Self::PreviousMonth,
            Focus::NextMonth => Self::NextMonth,
            Focus::Grid => Self::Day(snapshot.state.cursor()),
            Focus::Today => Self::Today,
            Focus::Copy => Self::Copy,
        }
    }

    pub fn has_focus(self, snapshot: &Snapshot) -> bool {
        snapshot.active && self == Self::focus_target(snapshot)
    }

    /// Two numbers that identify the element, for runtime ids and messages.
    pub fn key(self) -> (u8, i32) {
        match self {
            Self::Root => (0, 0),
            Self::Title(month) => (1, month_code(month)),
            Self::PreviousMonth => (2, 0),
            Self::NextMonth => (3, 0),
            Self::Grid(month) => (4, month_code(month)),
            Self::ColumnHeader(month, col) => (5, month_code(month) * 8 + i32::from(col)),
            Self::WeekHeader(first) => (6, first.to_julian_day()),
            Self::Day(date) => (7, date.to_julian_day()),
            Self::Today => (8, 0),
            Self::SelectedDay => (9, 0),
            Self::Copy => (10, 0),
            Self::CopyStatus => (11, 0),
            Self::MonthSpan(month) => (12, month_code(Some(month))),
        }
    }

    pub fn from_key(kind: u8, value: i32) -> Option<Self> {
        let date = || Date::from_julian_day(value).ok();
        Some(match kind {
            0 => Self::Root,
            1 => Self::Title(month_from_code(value)?),
            2 => Self::PreviousMonth,
            3 => Self::NextMonth,
            4 => Self::Grid(month_from_code(value)?),
            5 => Self::ColumnHeader(
                month_from_code(value.div_euclid(8))?,
                u8::try_from(value.rem_euclid(8)).ok()?,
            ),
            6 => Self::WeekHeader(date()?),
            7 => Self::Day(date()?),
            8 => Self::Today,
            9 => Self::SelectedDay,
            10 => Self::Copy,
            11 => Self::CopyStatus,
            12 => Self::MonthSpan(month_from_code(value)??),
            _ => return None,
        })
    }

    const fn button(self) -> Option<HitTarget> {
        match self {
            Self::PreviousMonth => Some(HitTarget::PrevMonth),
            Self::NextMonth => Some(HitTarget::NextMonth),
            Self::Today => Some(HitTarget::Today),
            Self::Copy => Some(HitTarget::Copy),
            _ => None,
        }
    }
}

/// A month as a number for [`Element::key`]; zero for the only title or grid.
fn month_code(month: MonthKey) -> i32 {
    month.map_or(0, |month| {
        month.year() * 12 + i32::from(u8::from(month.month()))
    })
}

/// The month `code` stands for, or `None` if it stands for none.
fn month_from_code(code: i32) -> Option<MonthKey> {
    if code == 0 {
        return Some(None);
    }
    let month = Month::try_from(u8::try_from((code - 1).rem_euclid(12) + 1).ok()?).ok()?;
    // The stacked view reaches one month past each end of the supported range.
    let year = (code - 1).div_euclid(12);
    let first = Date::from_calendar_date(year, month, 1).ok()?;
    (MIN_YEAR - 1..=MAX_YEAR + 1)
        .contains(&year)
        .then(|| Some(YearMonth::of(first)))
}

impl Snapshot {
    /// Where the copy status is, see [`CalendarLayout::status_rect`].
    pub fn status_rect(&self) -> ClientRect {
        let slot = self.state.slot_of(self.state.shown()).unwrap_or(0);
        self.layout.status_rect(slot)
    }
}

/// A UI Automation client's request. It arrives on another thread and is queued
/// to the UI thread as two numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    /// Press a button. The keyboard stays where it is.
    Invoke(Element),
    /// Select a day. The keyboard stays where it is.
    Select(Date),
    /// Move the keyboard to a button, the grid or a day (which selects it).
    Focus(Element),
}
impl Action {
    pub fn encode(self) -> (usize, isize) {
        let (op, element) = match self {
            Self::Invoke(element) => (1, element),
            Self::Select(date) => (2, Element::Day(date)),
            Self::Focus(element) => (3, element),
        };
        let (kind, value) = element.key();
        (op | usize::from(kind) << 8, value as isize)
    }

    pub fn decode(first: usize, second: isize) -> Option<Self> {
        let kind = u8::try_from(first >> 8).ok()?;
        let element = Element::from_key(kind, i32::try_from(second).ok()?)?;
        match (first & 0xFF, element) {
            (1, element) => Some(Self::Invoke(element)),
            (2, Element::Day(date)) => Some(Self::Select(date)),
            (3, element) => Some(Self::Focus(element)),
            _ => None,
        }
    }

    /// Apply the request. One that no longer fits the grid does nothing.
    /// So does one for a part `options` has hidden since it was posted.
    pub fn apply(
        self,
        state: &mut CalendarState,
        focus: &mut Focus,
        options: CalendarOptions,
    ) -> PopupOutcome {
        let select = |state: &mut CalendarState, date| {
            let shown = cell(state, date).is_some_and(|(.., day)| day.in_range);
            shown && state.select(date)
        };
        let changed = match self {
            Self::Invoke(element) => {
                return element
                    .button()
                    .filter(|target| target.is_shown(options))
                    .map_or(PopupOutcome::Ignored, |target| handle_click(state, target));
            }
            Self::Select(date) => select(state, date),
            Self::Focus(element) => {
                let before = *focus;
                let mut moved = false;
                match element {
                    Element::Grid(_) => *focus = Focus::Grid,
                    Element::Day(date) if cell(state, date).is_some_and(|c| c.3.in_range) => {
                        *focus = Focus::Grid;
                        moved = select(state, date);
                    }
                    _ => {
                        if let Some(target) = element.button().filter(|t| t.is_shown(options)) {
                            *focus = Focus::of(target);
                        }
                    }
                }
                moved || before != *focus
            }
        };
        if changed {
            PopupOutcome::Repaint
        } else {
            PopupOutcome::Ignored
        }
    }
}

/// An event to raise after a change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Notice {
    /// This grid's children changed: it shows other weeks or days, or week
    /// numbers were hidden or shown.
    GridRebuilt(Element),
    /// The pop-up's children changed: parts were hidden or shown, one grid
    /// became three or back, or the months of three grids moved.
    PartsChanged,
    Focused(Element),
    Selected(Element),
    /// The months changed while the keyboard was not on the grid, so no day is
    /// announced: this title, a polite live region, says the current month.
    MonthAnnounced(Element),
    /// A copy was tried: the status, a polite live region, says how it went.
    CopyAnnounced,
}

/// What changed between two snapshots, so that a screen reader says it once: a
/// move on the grid is the newly focused day (its name holds the month), and a
/// month changed from a button is the month title alone.
pub fn notices(old: &Snapshot, new: &Snapshot) -> Vec<Notice> {
    let mut notices = Vec::new();
    let (before, after) = (old.layout.options, new.layout.options);
    let month = old.state.first_shown() != new.state.first_shown();
    // Only these change which elements there are. Children are not listed
    // for anything else, such as the pointer moving.
    if before != after || month || old.state.shown() != new.state.shown() {
        let weeks = before.hide_week_numbers != after.hide_week_numbers;
        if weeks || Element::Root.children(old) != Element::Root.children(new) {
            notices.push(Notice::PartsChanged);
        }
        // A grid that stays is told apart from a new one, which needs no notice.
        notices.extend(
            grid_keys(&new.state)
                .map(Element::Grid)
                .filter(|grid| grid.exists(old) && grid.children(old) != grid.children(new))
                .map(Notice::GridRebuilt),
        );
    }
    let focused = Element::focus_target(new);
    if new.active && old.active && focused != Element::focus_target(old) {
        notices.push(Notice::Focused(focused));
    }
    let selected = old.state.selected() != new.state.selected();
    // On the grid, the newly focused day says the month; without the keyboard, no
    // day is focused.
    let on_grid = new.focus == Focus::Grid && (selected || new.active);
    if month && old.state.view() == new.state.view() && !on_grid {
        let side_by_side = new.state.view() == CalendarView::SideBySide;
        let key = side_by_side.then_some(new.state.shown());
        notices.push(Notice::MonthAnnounced(Element::Title(key)));
    } else if selected {
        notices.push(Notice::Selected(Element::Day(new.state.selected())));
    }
    if old.day.attempts() != new.day.attempts() {
        notices.push(Notice::CopyAnnounced);
    }
    notices
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::{Clipboard, ClipboardError};
    use clock_core::{CalendarSpacing, CompiledFormat};
    use time::Month;

    struct Works;
    impl Clipboard for Works {
        fn set_text(&mut self, _: &str) -> Result<(), ClipboardError> {
            Ok(())
        }
    }

    fn format() -> CompiledFormat {
        CompiledFormat::parse("%H:%M\n%g%V.%u").unwrap()
    }

    fn d(year: i32, month: u8, day: u8) -> Date {
        Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
    }

    fn snapshot(today: Date) -> Snapshot {
        Snapshot {
            state: CalendarState::new(today),
            day: DayLine::new(&format(), today),
            focus: Focus::Grid,
            active: true,
            origin: (100, 200),
            layout: CalendarLayout::for_dpi(144),
        }
    }

    #[test]
    fn days_are_named_by_full_date_and_iso_week() {
        let state = CalendarState::new(d(2026, 12, 27));
        for (date, name) in [
            (d(2026, 10, 13), "Tuesday 13 October 2026, week 42"),
            (d(2026, 11, 30), "Monday 30 November 2026, week 49"),
            (d(2026, 12, 1), "Tuesday 1 December 2026, week 49"),
            // Week 53 of 2026 runs into January 2027.
            (d(2026, 12, 28), "Monday 28 December 2026, week 53"),
            (d(2026, 12, 31), "Thursday 31 December 2026, week 53"),
            (d(2027, 1, 1), "Friday 1 January 2027, week 53"),
            (d(2027, 1, 3), "Sunday 3 January 2027, week 53"),
            (d(2027, 1, 4), "Monday 4 January 2027, week 1"),
            // 29 December 2025 already belongs to week 1 of 2026.
            (d(2025, 12, 29), "Monday 29 December 2025, week 1"),
        ] {
            let options = CalendarOptions::default();
            assert_eq!(day_name(&state, date, options, &DateNames::ENGLISH), name);
            let hidden = CalendarOptions {
                hide_week_numbers: true,
                ..options
            };
            assert_eq!(
                day_name(&state, date, hidden, &DateNames::ENGLISH),
                name.split_once(", week").unwrap().0
            );
        }
    }

    #[test]
    fn the_tree_holds_the_buttons_and_a_grid_of_headers_and_42_days() {
        let snapshot = snapshot(d(2026, 12, 27));
        let names = |element: Element| -> Vec<String> {
            element
                .children(&snapshot)
                .iter()
                .map(|child| child.name(&snapshot))
                .collect()
        };
        assert_eq!(
            names(Element::Root),
            [
                "December 2026",
                "Previous month",
                "Next month",
                "December 2026",
                "Today",
                "2652.7",
                "Copy",
                ""
            ]
        );
        let grid = Element::Grid(None).children(&snapshot);
        assert_eq!(grid.len(), 7 + 6 * 8);
        assert_eq!(names(Element::Grid(None))[..2], ["Monday", "Tuesday"]);
        assert_eq!(grid[7].name(&snapshot), "Week 49");
        assert_eq!(grid[8].name(&snapshot), "Monday 30 November 2026, week 49");
        let days: Vec<_> = grid
            .iter()
            .filter(|element| element.kind() == Kind::DataItem)
            .collect();
        assert_eq!(days.len(), 42);
        assert_eq!(
            Element::Day(d(2026, 12, 27)).name(&snapshot),
            "Sunday 27 December 2026, week 52, today"
        );

        // Navigation agrees with the child lists, and every element is found
        // again by its key and, if it is a leaf, at its own position.
        for parent in [Element::Root, Element::Grid(None)] {
            let children = parent.children(&snapshot);
            for (at, child) in children.iter().enumerate() {
                assert_eq!(child.parent(&snapshot), Some(parent));
                assert!(child.exists(&snapshot));
                assert_eq!(
                    child.sibling(&snapshot, true),
                    children.get(at + 1).copied()
                );
                assert_eq!(
                    child.sibling(&snapshot, false),
                    at.checked_sub(1).and_then(|at| children.get(at).copied())
                );
                let (kind, value) = child.key();
                assert_eq!(Element::from_key(kind, value), Some(*child));
                // The status shares its place with the day and is not hit.
                if !matches!(child, Element::Grid(_) | Element::CopyStatus) {
                    let rect = child.rect(&snapshot).unwrap();
                    assert_eq!(Element::at(&snapshot, rect.left + 1, rect.top + 1), *child);
                }
            }
        }
        assert_eq!(Element::at(&snapshot, 0, 0), Element::Root);
        assert!(!Element::Day(d(2027, 3, 1)).exists(&snapshot));
    }

    struct Refuses;
    impl Clipboard for Refuses {
        fn set_text(&mut self, _: &str) -> Result<(), ClipboardError> {
            Err(ClipboardError {
                fault: crate::support::ClipboardFault::Busy,
                replaced: false,
            })
        }
    }

    #[test]
    fn the_tree_holds_only_what_is_shown() {
        for bits in 0..24u8 {
            let options = CalendarOptions {
                spacing: CalendarSpacing::ALL[usize::from(bits / 8)],
                hide_today: bits & 1 != 0,
                hide_selected_day: bits & 2 != 0,
                hide_week_numbers: bits & 4 != 0,
                view: CalendarView::Month,
            };
            let mut snapshot = snapshot(d(2026, 12, 27));
            snapshot.layout = CalendarLayout::new(144, options);
            let mut expected = vec![
                "Month",
                "PreviousMonth",
                "NextMonth",
                "Grid",
                "Today",
                "SelectedDay",
                "Copy",
                "CopyStatus",
            ];
            expected.retain(|id| match *id {
                "Today" => !options.hide_today,
                "SelectedDay" | "Copy" => !options.hide_selected_day,
                _ => true,
            });
            let children = Element::Root.children(&snapshot);
            let ids: Vec<_> = children.iter().map(|c| c.automation_id()).collect();
            assert_eq!(ids, expected, "{options:?}");
            for element in [Element::Today, Element::SelectedDay, Element::Copy] {
                let shown = children.contains(&element);
                assert_eq!(element.exists(&snapshot), shown, "{options:?}");
                assert_eq!(element.rect(&snapshot).is_some(), shown, "{options:?}");
            }
            for (at, child) in children.iter().enumerate() {
                assert_eq!(
                    child.sibling(&snapshot, true),
                    children.get(at + 1).copied()
                );
                if !matches!(child, Element::Grid(_) | Element::CopyStatus) {
                    let rect = child.rect(&snapshot).unwrap();
                    assert_eq!(Element::at(&snapshot, rect.left + 1, rect.top + 1), *child);
                }
            }

            // The grid: weekday headers, then per row its week, if shown, and days.
            let grid = Element::Grid(None).children(&snapshot);
            let week = Element::WeekHeader(d(2026, 11, 30));
            let day = Element::Day(d(2026, 11, 30));
            let per_row = if options.hide_week_numbers { 7 } else { 8 };
            assert_eq!(grid.len(), 7 + 6 * per_row, "{options:?}");
            assert_eq!(week.exists(&snapshot), !options.hide_week_numbers);
            assert_eq!(
                week.rect(&snapshot),
                snapshot.layout.week_cells.map(|c| c[0])
            );
            assert_eq!(
                day.name(&snapshot),
                if options.hide_week_numbers {
                    "Monday 30 November 2026"
                } else {
                    "Monday 30 November 2026, week 49"
                }
            );
            assert_eq!(
                day.sibling(&snapshot, false),
                Some(if options.hide_week_numbers {
                    Element::ColumnHeader(None, 6)
                } else {
                    week
                })
            );
            for (at, child) in grid.iter().enumerate() {
                assert!(child.exists(&snapshot));
                assert_eq!(child.sibling(&snapshot, true), grid.get(at + 1).copied());
                let rect = child.rect(&snapshot).unwrap();
                assert_eq!(Element::at(&snapshot, rect.left + 1, rect.top + 1), *child);
            }
            // The grid's place starts at its first child.
            let bounds = Element::Grid(None).rect(&snapshot).unwrap();
            let first = grid[0].rect(&snapshot).unwrap();
            let left = snapshot
                .layout
                .week_header
                .map_or(first.left, |header| header.left);
            assert_eq!((bounds.left, bounds.top), (left, first.top));
            assert_eq!(left, snapshot.layout.header_title.left);

            // A request posted before its part was hidden does nothing.
            let mut state = snapshot.state;
            let mut focus = Focus::Grid;
            state.select(d(2026, 12, 9));
            for element in [Element::Today, Element::Copy] {
                if children.contains(&element) {
                    continue;
                }
                for action in [Action::Invoke(element), Action::Focus(element)] {
                    assert_eq!(
                        action.apply(&mut state, &mut focus, options),
                        PopupOutcome::Ignored,
                        "{options:?} {action:?}"
                    );
                }
            }
            assert_eq!(focus, Focus::Grid);

            // A copy is still confirmed, or its failure told and, without the
            // selected day, found where it is shown.
            let title = snapshot.layout.header_title;
            let at_title = |snapshot: &Snapshot| Element::at(snapshot, title.left, title.top);
            let before = snapshot.clone();
            snapshot.day.copy(&mut Works);
            assert_eq!(notices(&before, &snapshot), [Notice::CopyAnnounced]);
            assert!(Element::CopyStatus.is_listed(&snapshot));
            assert_eq!(at_title(&snapshot), Element::Title(None));
            snapshot.day.copy(&mut Refuses);
            assert_eq!(
                Element::CopyStatus.name(&snapshot),
                "The clipboard is in use. Nothing was copied."
            );
            assert_eq!(
                Element::CopyStatus.rect(&snapshot),
                Some(snapshot.status_rect())
            );
            assert_eq!(
                at_title(&snapshot),
                if options.hide_selected_day {
                    Element::CopyStatus
                } else {
                    Element::Title(None)
                }
            );
        }
    }

    #[test]
    fn hiding_the_focused_part_moves_the_keyboard_to_the_day_and_says_so() {
        let day = Element::Day(d(2026, 12, 27));
        for (focus, hidden) in [
            (
                Focus::Today,
                CalendarOptions {
                    hide_today: true,
                    ..Default::default()
                },
            ),
            (
                Focus::Copy,
                CalendarOptions {
                    hide_selected_day: true,
                    ..Default::default()
                },
            ),
        ] {
            let mut old = snapshot(d(2026, 12, 27));
            old.focus = focus;
            let mut new = old.clone();
            new.layout = CalendarLayout::new(144, hidden);
            new.focus = old.focus.within(hidden);
            assert_eq!(
                notices(&old, &new),
                [Notice::PartsChanged, Notice::Focused(day)]
            );
            assert_eq!(notices(&new, &new), []);
        }
        // Hiding the week numbers changes the grid too, and only once.
        let old = snapshot(d(2026, 12, 27));
        let mut new = old.clone();
        new.layout = CalendarLayout::new(
            144,
            CalendarOptions {
                hide_week_numbers: true,
                ..Default::default()
            },
        );
        assert_eq!(
            notices(&old, &new),
            [
                Notice::PartsChanged,
                Notice::GridRebuilt(Element::Grid(None))
            ]
        );
        assert_eq!(
            notices(&new, &old),
            [
                Notice::PartsChanged,
                Notice::GridRebuilt(Element::Grid(None))
            ]
        );
        assert_eq!(notices(&new, &new), []);
        let mut month = new.clone();
        month.state.select(d(2027, 1, 27));
        let rebuilt = notices(&old, &month)
            .into_iter()
            .filter(|notice| matches!(notice, Notice::GridRebuilt(_)))
            .count();
        assert_eq!(rebuilt, 1);
        // Spacing alone leaves the same elements.
        let old = snapshot(d(2026, 12, 27));
        for spacing in CalendarSpacing::ALL {
            let mut new = old.clone();
            new.layout = CalendarLayout::new(
                144,
                CalendarOptions {
                    spacing,
                    ..Default::default()
                },
            );
            assert_eq!(notices(&old, &new), [], "{spacing:?}");
        }
    }

    #[test]
    fn days_past_the_supported_range_cannot_be_chosen() {
        let mut snapshot = snapshot(clock_core::calendar::max_date());
        let beyond = d(9999, 1, 1);
        let day = Element::Day(beyond);
        assert!(day.exists(&snapshot));
        assert!(!day.is_enabled(&snapshot) && !day.is_focusable(&snapshot));
        let before = snapshot.state;
        for action in [Action::Select(beyond), Action::Focus(day)] {
            assert_eq!(
                action.apply(
                    &mut snapshot.state,
                    &mut snapshot.focus,
                    CalendarOptions::default()
                ),
                PopupOutcome::Ignored
            );
        }
        assert_eq!(snapshot.state, before);
    }

    #[test]
    fn actions_survive_the_message_queue_and_only_focus_moves_the_keyboard() {
        let mut snapshot = snapshot(d(2026, 12, 27));
        for element in [Element::Copy, Element::CopyStatus, Element::SelectedDay] {
            assert_eq!(Element::from_key(element.key().0, 0), Some(element));
        }
        // Only the window can copy, and Invoke says so.
        assert_eq!(
            Action::Invoke(Element::Copy).apply(
                &mut snapshot.state,
                &mut snapshot.focus,
                CalendarOptions::default()
            ),
            PopupOutcome::Copy
        );
        let mut apply = |action: Action| {
            let (first, second) = action.encode();
            assert_eq!(Action::decode(first, second), Some(action));
            action.apply(
                &mut snapshot.state,
                &mut snapshot.focus,
                CalendarOptions::default(),
            );
            (snapshot.state.selected(), snapshot.focus)
        };
        assert_eq!(
            apply(Action::Invoke(Element::NextMonth)),
            (d(2026, 12, 27), Focus::Grid),
            "months are only browsed"
        );
        assert_eq!(
            apply(Action::Invoke(Element::Today)),
            (d(2026, 12, 27), Focus::Grid)
        );
        assert_eq!(
            apply(Action::Focus(Element::Today)),
            (d(2026, 12, 27), Focus::Today)
        );
        assert_eq!(
            apply(Action::Select(d(2026, 12, 9))),
            (d(2026, 12, 9), Focus::Today)
        );
        assert_eq!(
            apply(Action::Focus(Element::Copy)),
            (d(2026, 12, 9), Focus::Copy)
        );
        assert_eq!(
            apply(Action::Focus(Element::Day(d(2026, 12, 10)))),
            (d(2026, 12, 10), Focus::Grid)
        );
        // A day of a month that is no longer shown.
        assert_eq!(
            apply(Action::Select(d(2027, 6, 1))),
            (d(2026, 12, 10), Focus::Grid)
        );
        assert_eq!(Action::decode(0, 0), None);
        assert_eq!(Action::decode(2 | 8 << 8, 0), None);
    }

    fn side_by_side(today: Date, options: CalendarOptions) -> Snapshot {
        let mut snapshot = snapshot(today);
        snapshot.layout = CalendarLayout::new(144, options);
        snapshot.state.set_view(options.view);
        snapshot
    }

    fn three(today: Date) -> Snapshot {
        side_by_side(
            today,
            CalendarOptions {
                view: CalendarView::SideBySide,
                ..Default::default()
            },
        )
    }

    fn every_element(snapshot: &Snapshot, parent: Element) -> Vec<Element> {
        let children = parent.children(snapshot);
        for (at, child) in children.iter().enumerate() {
            assert_eq!(child.parent(snapshot), Some(parent), "{child:?}");
            assert!(child.exists(snapshot), "{child:?}");
            assert_eq!(child.sibling(snapshot, true), children.get(at + 1).copied());
            assert_eq!(
                child.sibling(snapshot, false),
                at.checked_sub(1).map(|at| children[at])
            );
        }
        children
            .into_iter()
            .flat_map(|child| [vec![child], every_element(snapshot, child)].concat())
            .collect()
    }

    #[test]
    fn every_element_can_be_reached_and_found_again_with_every_option() {
        // Months of four, five and six rows, and both year boundaries.
        let todays = [d(2026, 12, 27), d(2027, 2, 10), d(2027, 1, 1)];
        for bits in 0..96u8 {
            let options = CalendarOptions {
                spacing: CalendarSpacing::ALL[usize::from(bits / 32)],
                hide_today: bits & 1 != 0,
                hide_selected_day: bits & 2 != 0,
                hide_week_numbers: bits & 4 != 0,
                view: CalendarView::ALL[usize::from(bits / 8 % 4)],
            };
            for today in todays {
                let snapshot = side_by_side(today, options);
                let months = snapshot.state.grids();
                let all = every_element(&snapshot, Element::Root);
                let distinct = |values: Vec<String>| {
                    let mut unique = values.clone();
                    unique.sort();
                    unique.dedup();
                    assert_eq!(unique.len(), values.len(), "{options:?} {today}");
                };
                distinct(all.iter().map(|e| e.automation_id()).collect());
                distinct(all.iter().map(|e| format!("{:?}", e.key())).collect());
                for element in &all {
                    let (kind, value) = element.key();
                    assert_eq!(Element::from_key(kind, value), Some(*element));
                    let rect = element.rect(&snapshot).unwrap();
                    assert!(rect.right <= snapshot.layout.size.width);
                    // The status shares its place with the day and is not hit.
                    // The stacked view's grids share one row of column headers,
                    // found as the top one's.
                    let shared = options.view == CalendarView::Stacked
                        && matches!(element, Element::ColumnHeader(key, _)
                            if *key != key_at(&snapshot.state, 0));
                    if !matches!(element, Element::Grid(_) | Element::CopyStatus) && !shared {
                        assert_eq!(
                            Element::at(&snapshot, rect.left + 1, rect.top + 1),
                            *element,
                            "{options:?} {today}"
                        );
                    }
                }
                let count = |kind| all.iter().filter(|e| e.kind() == kind).count();
                assert_eq!(count(Kind::Calendar), months);
                let days: Vec<Date> = all
                    .iter()
                    .filter_map(|element| match element {
                        Element::Day(date) => Some(*date),
                        _ => None,
                    })
                    .collect();
                assert!(days.windows(2).all(|p| p[0].next_day() == Some(p[1])));
                match options.view {
                    CalendarView::Month => assert_eq!(days.len(), 42),
                    CalendarView::Continuous => assert_eq!(days.len(), 70),
                    CalendarView::Stacked => {
                        let current = snapshot.state.shown().days_in_month();
                        assert!(days.len() > usize::from(current));
                        assert_eq!(
                            (0..3)
                                .map(|slot| rows(&snapshot.state, slot))
                                .sum::<usize>(),
                            10
                        );
                    }
                    CalendarView::SideBySide => {
                        let expected: usize = (0..3)
                            .map(|slot| {
                                usize::from(snapshot.state.month_at(slot).unwrap().days_in_month())
                            })
                            .sum();
                        assert_eq!(days.len(), expected);
                    }
                }
                // Every grid: a week header before each row that has days, naming
                // the week of those days.
                for slot in 0..months {
                    let grid = Element::Grid(key_at(&snapshot.state, slot));
                    let children = grid.children(&snapshot);
                    let headers = children
                        .iter()
                        .filter(|e| matches!(e, Element::WeekHeader(_)))
                        .count();
                    let wanted = if options.hide_week_numbers {
                        0
                    } else {
                        rows(&snapshot.state, slot)
                    };
                    assert_eq!(
                        grid.name(&snapshot),
                        header_title(
                            &DateNames::ENGLISH,
                            snapshot
                                .state
                                .month_at(slot)
                                .unwrap_or_else(|| snapshot.state.shown())
                        )
                    );
                    assert_eq!(headers, wanted, "{options:?} {today} {slot}");
                    let mut week = None;
                    for child in children {
                        match child {
                            Element::WeekHeader(first) => week = Some(first.iso_week()),
                            Element::Day(date) if !options.hide_week_numbers => {
                                assert_eq!(week, Some(date.iso_week()));
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn three_months_are_named_grids_and_a_shared_week_is_in_both() {
        let snapshot = three(d(2026, 12, 27));
        let names: Vec<_> = Element::Root
            .children(&snapshot)
            .iter()
            .map(|child| child.name(&snapshot))
            .collect();
        assert_eq!(
            names,
            [
                "November 2026",
                "December 2026",
                "January 2027",
                "Previous month",
                "Next month",
                "November 2026",
                "December 2026",
                "January 2027",
                "Today",
                "2652.7",
                "Copy",
                ""
            ]
        );
        let grid = |month| Element::Grid(Some(month));
        let november = snapshot.state.month_at(0).unwrap();
        let december = snapshot.state.month_at(1).unwrap();
        // Week 49 has Monday 30 November, and the rest of it is December's.
        let (old, new) = (
            Element::WeekHeader(d(2026, 11, 30)),
            Element::WeekHeader(d(2026, 12, 1)),
        );
        assert_eq!(old.name(&snapshot), "Week 49");
        assert_eq!(new.name(&snapshot), "Week 49");
        assert_eq!(old.parent(&snapshot), Some(grid(november)));
        assert_eq!(new.parent(&snapshot), Some(grid(december)));
        assert_eq!(
            old.sibling(&snapshot, true),
            Some(Element::Day(d(2026, 11, 30)))
        );
        assert_eq!(
            old.sibling(&snapshot, true)
                .unwrap()
                .sibling(&snapshot, true),
            None
        );
        // The week of 28 December is in both too, under its first day in each.
        let (last, first) = (
            Element::WeekHeader(d(2026, 12, 28)),
            Element::WeekHeader(d(2027, 1, 1)),
        );
        assert_eq!(last.name(&snapshot), "Week 53");
        assert_eq!(first.name(&snapshot), "Week 53");
        assert!(!Element::WeekHeader(d(2027, 1, 2)).exists(&snapshot));
        // February 2027 has four rows, and nothing below them.
        let short = three(d(2027, 2, 10));
        assert_eq!((rows(&short.state, 0), rows(&short.state, 1)), (5, 4));
        let below = short.layout.in_month(1, short.layout.day_cells[5][0]);
        assert_eq!(
            Element::at(&short, below.left + 1, below.top + 1),
            grid(short.state.month_at(1).unwrap())
        );
        // Only the grid with the selected day takes the keyboard.
        assert!(grid(december).is_focusable(&snapshot));
        assert!(!grid(november).is_focusable(&snapshot));
    }

    #[test]
    fn a_held_element_of_three_months_is_there_only_while_its_month_is() {
        let start = three(d(2026, 12, 27));
        let held = |month: usize| Element::Grid(Some(start.state.month_at(month).unwrap()));
        let (november, december) = (held(0), held(1));
        let title = Element::Title(Some(start.state.month_at(1).unwrap()));
        let mut moved = start.clone();
        moved
            .state
            .apply(clock_core::calendar::CalendarMove::NextMonth);
        assert!(!november.exists(&moved) && !Element::Day(d(2026, 11, 30)).exists(&moved));
        assert!(!Element::WeekHeader(d(2026, 11, 30)).exists(&moved));
        assert!(december.exists(&moved) && title.exists(&moved));
        assert!(Element::ColumnHeader(Some(start.state.month_at(1).unwrap()), 0).exists(&moved));
        // The only grid and the three are different elements.
        let one = snapshot(d(2026, 12, 27));
        assert!(!december.exists(&one) && !title.exists(&one));
        assert!(!Element::Grid(None).exists(&start) && !Element::Title(None).exists(&start));
        assert!(!Element::ColumnHeader(None, 0).exists(&start));
    }

    #[test]
    fn three_months_say_what_changed_once() {
        use Notice::{Focused, GridRebuilt, MonthAnnounced, PartsChanged, Selected};
        use clock_core::calendar::CalendarMove;
        let start = three(d(2026, 12, 27));
        // Into a month on screen: only the day.
        let mut new = start.clone();
        new.state.select(d(2027, 1, 3));
        let day = Element::Day(d(2027, 1, 3));
        assert_eq!(notices(&start, &new), [Focused(day), Selected(day)]);
        // Past the last one: other grids.
        let mut new = start.clone();
        new.state.select(d(2027, 2, 1));
        let day = Element::Day(d(2027, 2, 1));
        assert_eq!(
            notices(&start, &new),
            [PartsChanged, Focused(day), Selected(day)]
        );
        // Next month from the button: the selected day's title says it.
        let mut button = start.clone();
        button.focus = Focus::NextMonth;
        let mut next = button.clone();
        next.state.apply(CalendarMove::NextMonth);
        let title = Element::Title(Some(next.state.shown()));
        assert_eq!(
            notices(&button, &next),
            [PartsChanged, MonthAnnounced(title)]
        );
        // Week numbers change every grid's children.
        let hidden = side_by_side(
            d(2026, 12, 27),
            CalendarOptions {
                hide_week_numbers: true,
                view: CalendarView::SideBySide,
                ..Default::default()
            },
        );
        let grids: Vec<_> = (0..3)
            .map(|slot| GridRebuilt(Element::Grid(start.state.month_at(slot))))
            .collect();
        assert_eq!(
            notices(&start, &hidden),
            [vec![PartsChanged], grids].concat()
        );
        // One month, and back: the pop-up's children, and the day stays.
        let one = snapshot(d(2026, 12, 27));
        assert_eq!(notices(&start, &one), [PartsChanged]);
        assert_eq!(notices(&one, &start), [PartsChanged]);
    }

    #[test]
    fn actions_reach_days_and_grids_of_every_month_on_screen() {
        let mut snapshot = three(d(2026, 12, 27));
        let january = Element::Grid(snapshot.state.month_at(2));
        for (action, selected) in [
            (Action::Select(d(2027, 1, 20)), d(2027, 1, 20)),
            (Action::Focus(Element::Day(d(2026, 11, 2))), d(2026, 11, 2)),
            (Action::Focus(january), d(2026, 11, 2)),
            // Not on screen.
            (Action::Select(d(2027, 2, 1)), d(2026, 11, 2)),
        ] {
            let (first, second) = action.encode();
            assert_eq!(Action::decode(first, second), Some(action));
            let options = snapshot.layout.options;
            action.apply(&mut snapshot.state, &mut snapshot.focus, options);
            assert_eq!(snapshot.state.selected(), selected, "{action:?}");
        }
        assert_eq!(snapshot.state.first_shown().month(), Month::November);
    }

    #[test]
    fn a_change_is_announced_once() {
        use Notice::{CopyAnnounced, Focused, Selected};
        const GRID: Notice = Notice::GridRebuilt(Element::Grid(None));
        const MONTH: Notice = Notice::MonthAnnounced(Element::Title(None));
        let start = snapshot(d(2026, 12, 27));
        let changed = |change: fn(&mut Snapshot)| {
            let mut new = start.clone();
            change(&mut new);
            notices(&start, &new)
        };
        assert_eq!(changed(|_| {}), []);
        // A move on the grid: focus and selection on the same element.
        let day = Element::Day(d(2026, 12, 28));
        assert_eq!(
            changed(|s| {
                s.state.select(d(2026, 12, 28));
            }),
            [Focused(day), Selected(day)]
        );
        let day = Element::Day(d(2027, 1, 27));
        assert_eq!(
            changed(|s| {
                s.state.select(d(2027, 1, 27));
            }),
            [GRID, Focused(day), Selected(day)]
        );
        // From a button, the month is said by its title alone.
        let mut on_button = start.clone();
        on_button.focus = Focus::NextMonth;
        let mut next = on_button.clone();
        next.state.select(d(2027, 1, 27));
        assert_eq!(notices(&on_button, &next), [GRID, MONTH]);
        // Also where browsing leaves the selected day alone.
        let mut next = on_button.clone();
        next.state.browse(1);
        assert_eq!(notices(&on_button, &next), [GRID, MONTH]);
        // With the wheel on the grid, the day the keyboard is on says it.
        assert_eq!(changed(|s| _ = s.state.browse(1)), [GRID, Focused(day)]);
        // Tab moves only the focus.
        assert_eq!(
            changed(|s| s.focus = Focus::Today),
            [Focused(Element::Today)]
        );
        // Windows reports the focus itself when the window gains or loses it.
        assert_eq!(changed(|s| s.active = false), []);
        // Every copy is said once, the second time too.
        let mut copied = start.clone();
        copied.day.copy(&mut Works);
        assert_eq!(notices(&start, &copied), [CopyAnnounced]);
        let mut again = copied.clone();
        again.day.copy(&mut Works);
        assert_eq!(notices(&copied, &again), [CopyAnnounced]);
        assert_eq!(notices(&again, &again), []);
        assert_eq!(Element::CopyStatus.name(&again), "Copied to the clipboard.");
        assert!(Element::CopyStatus.is_listed(&again) && !Element::CopyStatus.is_listed(&start));
    }

    fn tall(view: CalendarView, today: Date) -> Snapshot {
        side_by_side(
            today,
            CalendarOptions {
                view,
                ..Default::default()
            },
        )
    }

    fn names_of(snapshot: &Snapshot, parent: Element) -> Vec<String> {
        parent
            .children(snapshot)
            .iter()
            .map(|child| child.name(snapshot))
            .collect()
    }

    #[test]
    fn the_continuous_view_is_one_grid_with_its_months_before_their_weeks() {
        let snapshot = tall(CalendarView::Continuous, d(2026, 12, 27));
        assert_eq!(
            names_of(&snapshot, Element::Root)[..4],
            [
                "December 2026",
                "Previous month",
                "Next month",
                "December 2026"
            ]
        );
        let grid = Element::Grid(None);
        assert_eq!(rows(&snapshot.state, 0), 10);
        let names = names_of(&snapshot, grid);
        let months: Vec<_> = names
            .iter()
            .enumerate()
            // "Month YYYY": the only names of two words but the week numbers'.
            .filter(|(_, name)| name.split(' ').count() == 2 && !name.starts_with("Week"))
            .map(|(at, name)| (at, name.as_str()))
            .collect();
        // After the seven column headers; each row is a week header and 7 days.
        assert_eq!(
            months,
            [
                (7, "November 2026"),
                (7 + 1 + 2 * 8, "December 2026"),
                (7 + 2 + 7 * 8, "January 2027")
            ]
        );
        assert_eq!(names.len(), 7 + 3 + 10 * 8);
        let span = Element::MonthSpan(snapshot.state.shown());
        assert_eq!(span.kind(), Kind::Text);
        assert!(!span.is_focusable(&snapshot));
        assert_eq!(span.parent(&snapshot), Some(grid));
        let rect = span.rect(&snapshot).unwrap();
        assert_eq!(Element::at(&snapshot, rect.left, rect.top), span);
        // Another month is not in the strip.
        assert!(!Element::MonthSpan(YearMonth::of(d(2027, 3, 1))).exists(&snapshot));
    }

    #[test]
    fn the_stacked_view_is_a_grid_per_month_with_its_rows_under_one_title() {
        let snapshot = tall(CalendarView::Stacked, d(2026, 12, 27));
        assert_eq!(
            names_of(&snapshot, Element::Root),
            [
                "December 2026",
                "Previous month",
                "Next month",
                "November 2026",
                "December 2026",
                "January 2027",
                "Today",
                "2652.7",
                "Copy",
                ""
            ]
        );
        assert_eq!([0, 1, 2].map(|slot| rows(&snapshot.state, slot)), [3, 5, 2]);
        let grid = |slot| Element::Grid(snapshot.state.month_at(slot));
        let november = names_of(&snapshot, grid(0));
        assert_eq!(
            november[7..9],
            ["Week 47", "Monday 16 November 2026, week 47"]
        );
        assert_eq!(november.last().unwrap(), "Monday 30 November 2026, week 49");
        // Its blank cells and heading are the grid's.
        let blank = snapshot.layout.day_rect(&snapshot.state, 0, 2, 3);
        assert_eq!(Element::at(&snapshot, blank.left, blank.top), grid(0));
        let heading = snapshot.layout.heading_rect(&snapshot.state, 1);
        assert_eq!(Element::at(&snapshot, heading.left, heading.top), grid(1));
        assert!(grid(1).is_focusable(&snapshot) && !grid(0).is_focusable(&snapshot));
    }

    #[test]
    fn the_stacked_view_names_the_months_past_the_supported_range() {
        for (today, slot, name) in [
            (clock_core::calendar::min_date(), 0, "December 1899"),
            (clock_core::calendar::max_date(), 2, "January 9999"),
        ] {
            let snapshot = tall(CalendarView::Stacked, today);
            let grid = Element::Grid(snapshot.state.month_at(slot));
            assert_eq!(grid.name(&snapshot), name);
            assert!(grid.exists(&snapshot));
            let (kind, value) = grid.key();
            assert_eq!(Element::from_key(kind, value), Some(grid));
            let days: Vec<_> = grid
                .children(&snapshot)
                .into_iter()
                .filter(|child| child.kind() == Kind::DataItem)
                .collect();
            assert!(!days.is_empty());
            assert!(days.iter().all(|day| !day.is_enabled(&snapshot)));
            assert!(days.iter().all(|day| day.parent(&snapshot) == Some(grid)));
        }
    }

    #[test]
    fn the_tall_views_say_what_changed_once() {
        use Notice::{Focused, GridRebuilt, MonthAnnounced, PartsChanged, Selected};
        use clock_core::calendar::CalendarMove;
        let title = MonthAnnounced(Element::Title(None));
        for view in [CalendarView::Continuous, CalendarView::Stacked] {
            let start = tall(view, d(2026, 12, 27));
            // Within the month: only the day.
            let mut new = start.clone();
            new.state.select(d(2026, 12, 9));
            let day = Element::Day(d(2026, 12, 9));
            assert_eq!(notices(&start, &new), [Focused(day), Selected(day)]);
            // Into a month whose days are already there, from the grid and
            // from a button.
            let mut new = start.clone();
            new.state.select(d(2027, 1, 3));
            let day = Element::Day(d(2027, 1, 3));
            let changed: Vec<_> = if view == CalendarView::Continuous {
                vec![GridRebuilt(Element::Grid(None))]
            } else {
                // October's grid is new, November's gone, the others stay with
                // other rows.
                [0, 1]
                    .map(|slot| GridRebuilt(Element::Grid(new.state.month_at(slot))))
                    .into_iter()
                    .collect()
            };
            let parts: Vec<_> = (view == CalendarView::Stacked)
                .then_some(PartsChanged)
                .into_iter()
                .chain(changed)
                .collect();
            assert_eq!(
                notices(&start, &new),
                [parts.clone(), vec![Focused(day), Selected(day)]].concat(),
                "{view:?}"
            );
            let mut button = start.clone();
            button.focus = Focus::NextMonth;
            let mut next = button.clone();
            next.state.apply(CalendarMove::NextMonth);
            let said = notices(&button, &next);
            assert_eq!(said.last(), Some(&title), "{view:?}");
            assert!(!said.iter().any(|n| matches!(n, Selected(_) | Focused(_))));
            // A held day that left the screen is not there any more.
            let gone = Element::Day(d(2026, 11, 16));
            assert!(gone.exists(&start));
            let mut later = start.clone();
            later.state.select(d(2027, 3, 1));
            assert!(!gone.exists(&later) && !Element::WeekHeader(d(2026, 11, 16)).exists(&later));
            let held = Element::Grid(start.state.month_at(1).filter(|_| start.state.grids() > 1));
            assert_eq!(held.exists(&later), view == CalendarView::Continuous);
        }
        // Between the views: the one grid changes, or the pop-up's children do.
        let one = snapshot(d(2026, 12, 27));
        let continuous = tall(CalendarView::Continuous, d(2026, 12, 27));
        let stacked = tall(CalendarView::Stacked, d(2026, 12, 27));
        assert_eq!(
            notices(&one, &continuous),
            [GridRebuilt(Element::Grid(None))]
        );
        assert_eq!(notices(&one, &stacked), [PartsChanged]);
        assert_eq!(notices(&stacked, &continuous), [PartsChanged]);
        assert_eq!(notices(&stacked, &stacked), []);
    }

    #[test]
    fn days_are_named_with_the_names_of_windows() {
        let state = CalendarState::new(d(2026, 12, 27));
        assert_eq!(
            day_name(
                &state,
                d(2026, 10, 13),
                CalendarOptions::default(),
                &crate::test_names::dutch()
            ),
            "dinsdag 13 oktober 2026, week 42"
        );
    }
}
