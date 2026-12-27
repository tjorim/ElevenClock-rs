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
//! Days and week headers are identified by their date, not their place, so
//! another month is made of other elements.
use super::{
    CalendarLayout, ClientRect, DayLine, Focus, HitTarget, PopupOutcome, handle_click, header_title,
};
use clock_core::{
    CalendarOptions,
    calendar::{CalendarDay, CalendarState, DAYS_PER_WEEK, GRID_WEEKS},
    format::{month_name, weekday_name},
};
use time::Date;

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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Element {
    Root,
    Title,
    PreviousMonth,
    NextMonth,
    Grid,
    /// Weekday column, `0..7`.
    ColumnHeader(u8),
    /// A row's ISO week, identified by the date of its first day.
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
pub fn day_name(state: &CalendarState, date: Date, options: CalendarOptions) -> String {
    let mut name = format!(
        "{} {} {} {}",
        weekday_name(date.weekday()),
        date.day(),
        month_name(date.month()),
        date.year(),
    );
    if !options.hide_week_numbers {
        name = format!("{name}, week {}", state.rule().week_number(date).week);
    }
    name
}

/// The grid cell that shows `date`: row, column and the day.
pub fn cell(state: &CalendarState, date: Date) -> Option<(usize, usize, CalendarDay)> {
    state
        .grid()
        .weeks
        .iter()
        .enumerate()
        .find_map(|(row, week)| {
            week.days
                .iter()
                .enumerate()
                .find(|(_, day)| day.date == date)
                .map(|(col, day)| (row, col, *day))
        })
}

/// The first day of grid row `row`.
pub fn row_start(state: &CalendarState, row: usize) -> Option<Date> {
    state.grid().weeks.get(row).map(|week| week.days[0].date)
}

fn row_of_week(state: &CalendarState, first: Date) -> Option<usize> {
    (0..GRID_WEEKS).find(|row| row_start(state, *row) == Some(first))
}

fn grid_rect(layout: &CalendarLayout) -> ClientRect {
    let last = layout.day_cells[GRID_WEEKS - 1][DAYS_PER_WEEK - 1];
    let first = layout.week_header.unwrap_or(layout.weekday_headers[0]);
    ClientRect {
        left: first.left,
        top: first.top,
        right: last.right,
        bottom: last.bottom,
    }
}

impl Element {
    /// Whether the element is in the tree now.
    pub fn exists(self, snapshot: &Snapshot) -> bool {
        match self {
            Self::ColumnHeader(col) => usize::from(col) < DAYS_PER_WEEK,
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

    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Root => None,
            Self::ColumnHeader(_) | Self::WeekHeader(_) | Self::Day(_) => Some(Self::Grid),
            _ => Some(Self::Root),
        }
    }

    pub fn children(self, snapshot: &Snapshot) -> Vec<Self> {
        match self {
            Self::Root => vec![
                Self::Title,
                Self::PreviousMonth,
                Self::NextMonth,
                Self::Grid,
                Self::Today,
                Self::SelectedDay,
                Self::Copy,
                Self::CopyStatus,
            ]
            .into_iter()
            .filter(|element| element.exists(snapshot))
            .collect(),
            Self::Grid => {
                let mut children: Vec<_> =
                    (0..DAYS_PER_WEEK as u8).map(Self::ColumnHeader).collect();
                for week in &snapshot.state.grid().weeks {
                    children.extend(
                        Some(Self::WeekHeader(week.days[0].date))
                            .filter(|header| header.exists(snapshot)),
                    );
                    children.extend(week.days.iter().map(|day| Self::Day(day.date)));
                }
                children
            }
            _ => Vec::new(),
        }
    }

    /// The sibling after this one, or before it.
    pub fn sibling(self, snapshot: &Snapshot, next: bool) -> Option<Self> {
        let siblings = self.parent()?.children(snapshot);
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
            Self::Title | Self::SelectedDay | Self::CopyStatus => Kind::Text,
            Self::PreviousMonth | Self::NextMonth | Self::Today | Self::Copy => Kind::Button,
            Self::Grid => Kind::Calendar,
            Self::ColumnHeader(_) | Self::WeekHeader(_) => Kind::HeaderItem,
            Self::Day(_) => Kind::DataItem,
        }
    }

    pub fn name(self, snapshot: &Snapshot) -> String {
        let state = &snapshot.state;
        match self {
            Self::Root => ROOT_NAME.into(),
            Self::Title | Self::Grid => header_title(state.shown()),
            Self::PreviousMonth => "Previous month".into(),
            Self::NextMonth => "Next month".into(),
            Self::Today => "Today".into(),
            // Lines are read as the clock reads its own.
            Self::SelectedDay => snapshot.day.text().replace('\n', ", "),
            Self::Copy => "Copy".into(),
            Self::CopyStatus => snapshot.day.status().replace('\n', " "),
            Self::ColumnHeader(col) => state
                .rule()
                .weekdays()
                .get(usize::from(col))
                .map_or_else(String::new, |day| weekday_name(*day).into()),
            Self::WeekHeader(first) => format!("Week {}", state.rule().week_number(first).week),
            // Today is only marked visually otherwise.
            Self::Day(date) => {
                let name = day_name(state, date, snapshot.layout.options);
                if date == state.today() {
                    format!("{name}, today")
                } else {
                    name
                }
            }
        }
    }

    pub fn automation_id(self) -> String {
        match self {
            Self::Root => "ElevenClock-rs.Calendar".into(),
            Self::Title => "Month".into(),
            Self::PreviousMonth => "PreviousMonth".into(),
            Self::NextMonth => "NextMonth".into(),
            Self::Grid => "Grid".into(),
            Self::ColumnHeader(col) => format!("Weekday-{col}"),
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
        matches!(
            self,
            Self::PreviousMonth
                | Self::NextMonth
                | Self::Grid
                | Self::Day(_)
                | Self::Today
                | Self::Copy
        ) && self.is_enabled(snapshot)
    }

    /// Client rectangle in physical pixels.
    pub fn rect(self, snapshot: &Snapshot) -> Option<ClientRect> {
        let layout = &snapshot.layout;
        match self {
            Self::Root => Some(ClientRect::new(0, 0, layout.size.width, layout.size.height)),
            Self::Title => Some(layout.header_title),
            Self::PreviousMonth => Some(layout.prev_button),
            Self::NextMonth => Some(layout.next_button),
            Self::Grid => Some(grid_rect(layout)),
            Self::ColumnHeader(col) => layout.weekday_headers.get(usize::from(col)).copied(),
            Self::WeekHeader(first) => layout
                .week_cells
                .and_then(|cells| row_of_week(&snapshot.state, first).map(|row| cells[row])),
            Self::Day(date) => {
                cell(&snapshot.state, date).map(|(row, col, _)| layout.day_cells[row][col])
            }
            Self::Today => layout.today_button,
            Self::SelectedDay => layout.day_text,
            Self::CopyStatus => Some(layout.status_rect()),
            Self::Copy => layout.copy_button,
        }
    }

    /// The deepest element at a client point.
    pub fn at(snapshot: &Snapshot, x: i32, y: i32) -> Self {
        // Without the selected day, a failed copy is shown over the title.
        if snapshot.layout.options.hide_selected_day
            && snapshot.day.failed()
            && snapshot.layout.status_rect().contains(x, y)
        {
            return Self::CopyStatus;
        }
        [
            Self::Title,
            Self::PreviousMonth,
            Self::NextMonth,
            Self::Today,
            Self::SelectedDay,
            Self::Copy,
        ]
        .into_iter()
        .chain(Self::Grid.children(snapshot))
        .chain([Self::Grid])
        .find(|element| {
            element
                .rect(snapshot)
                .is_some_and(|rect| rect.contains(x, y))
        })
        .unwrap_or(Self::Root)
    }

    /// The element that has, or would have, the keyboard. On the grid that is
    /// the selected day.
    pub fn focus_target(snapshot: &Snapshot) -> Self {
        match snapshot.focus {
            Focus::PreviousMonth => Self::PreviousMonth,
            Focus::NextMonth => Self::NextMonth,
            Focus::Grid => Self::Day(snapshot.state.selected()),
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
            Self::Title => (1, 0),
            Self::PreviousMonth => (2, 0),
            Self::NextMonth => (3, 0),
            Self::Grid => (4, 0),
            Self::ColumnHeader(col) => (5, i32::from(col)),
            Self::WeekHeader(first) => (6, first.to_julian_day()),
            Self::Day(date) => (7, date.to_julian_day()),
            Self::Today => (8, 0),
            Self::SelectedDay => (9, 0),
            Self::Copy => (10, 0),
            Self::CopyStatus => (11, 0),
        }
    }

    pub fn from_key(kind: u8, value: i32) -> Option<Self> {
        let date = || Date::from_julian_day(value).ok();
        Some(match kind {
            0 => Self::Root,
            1 => Self::Title,
            2 => Self::PreviousMonth,
            3 => Self::NextMonth,
            4 => Self::Grid,
            5 => Self::ColumnHeader(u8::try_from(value).ok()?),
            6 => Self::WeekHeader(date()?),
            7 => Self::Day(date()?),
            8 => Self::Today,
            9 => Self::SelectedDay,
            10 => Self::Copy,
            11 => Self::CopyStatus,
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
                    Element::Grid => *focus = Focus::Grid,
                    Element::Day(date) if cell(state, date).is_some_and(|c| c.2.in_range) => {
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
    /// The grid shows another month: clients must read its children again.
    GridRebuilt,
    /// Parts were hidden or shown: clients must read the pop-up's children again.
    PartsChanged,
    Focused(Element),
    Selected(Element),
    /// The month changed while the keyboard was not on the grid, so no day is
    /// announced: the title, a polite live region, says the new month.
    MonthAnnounced,
    /// A copy was tried: the status, a polite live region, says how it went.
    CopyAnnounced,
}

/// What changed between two snapshots, so that a screen reader says it once: a
/// move on the grid is the newly focused day (its name holds the month), and a
/// month changed from a button is the month title alone.
pub fn notices(old: &Snapshot, new: &Snapshot) -> Vec<Notice> {
    let mut notices = Vec::new();
    let (before, after) = (old.layout.options, new.layout.options);
    let weeks = before.hide_week_numbers != after.hide_week_numbers;
    if weeks
        || (before.hide_today, before.hide_selected_day)
            != (after.hide_today, after.hide_selected_day)
    {
        notices.push(Notice::PartsChanged);
    }
    let month = old.state.shown() != new.state.shown();
    // The week headers are children of the grid, and the days are renamed.
    if month || weeks {
        notices.push(Notice::GridRebuilt);
    }
    let focused = Element::focus_target(new);
    if new.active && old.active && focused != Element::focus_target(old) {
        notices.push(Notice::Focused(focused));
    }
    if old.state.selected() != new.state.selected() {
        if month && new.focus != Focus::Grid {
            notices.push(Notice::MonthAnnounced);
        } else {
            notices.push(Notice::Selected(Element::Day(new.state.selected())));
        }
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
            assert_eq!(day_name(&state, date, options), name);
            let hidden = CalendarOptions {
                hide_week_numbers: true,
                ..options
            };
            assert_eq!(
                day_name(&state, date, hidden),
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
        let grid = Element::Grid.children(&snapshot);
        assert_eq!(grid.len(), 7 + 6 * 8);
        assert_eq!(names(Element::Grid)[..2], ["Monday", "Tuesday"]);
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
        for parent in [Element::Root, Element::Grid] {
            let children = parent.children(&snapshot);
            for (at, child) in children.iter().enumerate() {
                assert_eq!(child.parent(), Some(parent));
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
                if !matches!(child, Element::Grid | Element::CopyStatus) {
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
                if !matches!(child, Element::Grid | Element::CopyStatus) {
                    let rect = child.rect(&snapshot).unwrap();
                    assert_eq!(Element::at(&snapshot, rect.left + 1, rect.top + 1), *child);
                }
            }

            // The grid: weekday headers, then per row its week, if shown, and days.
            let grid = Element::Grid.children(&snapshot);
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
                    Element::ColumnHeader(6)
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
            let bounds = Element::Grid.rect(&snapshot).unwrap();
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
            assert_eq!(at_title(&snapshot), Element::Title);
            snapshot.day.copy(&mut Refuses);
            assert_eq!(
                Element::CopyStatus.name(&snapshot),
                "The clipboard is in use. Nothing was copied."
            );
            assert_eq!(
                Element::CopyStatus.rect(&snapshot),
                Some(snapshot.layout.status_rect())
            );
            assert_eq!(
                at_title(&snapshot),
                if options.hide_selected_day {
                    Element::CopyStatus
                } else {
                    Element::Title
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
            [Notice::PartsChanged, Notice::GridRebuilt]
        );
        assert_eq!(
            notices(&new, &old),
            [Notice::PartsChanged, Notice::GridRebuilt]
        );
        assert_eq!(notices(&new, &new), []);
        let mut month = new.clone();
        month.state.select(d(2027, 1, 27));
        let rebuilt = notices(&old, &month)
            .into_iter()
            .filter(|notice| *notice == Notice::GridRebuilt)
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
            (d(2027, 1, 27), Focus::Grid)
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

    #[test]
    fn a_change_is_announced_once() {
        use Notice::{CopyAnnounced, Focused, GridRebuilt, MonthAnnounced, Selected};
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
            [GridRebuilt, Focused(day), Selected(day)]
        );
        // From a button, the month is said by its title alone.
        let mut on_button = start.clone();
        on_button.focus = Focus::NextMonth;
        let mut next = on_button.clone();
        next.state.select(d(2027, 1, 27));
        assert_eq!(notices(&on_button, &next), [GridRebuilt, MonthAnnounced]);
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
}
