//! Month calendar grid and date navigation model.
//!
//! Pure date logic using `time::Date`: reads no system clock and holds no UI
//! state. "Today" is passed in by the caller. First-day-of-week and
//! week-numbering rules are isolated in [`WeekRule`]; only ISO 8601 (Monday
//! first, week 1 contains the year's first Thursday) is implemented.
use crate::CalendarView;
use time::{Date, Duration, Month, Weekday};

/// Earliest supported calendar year (inclusive).
pub const MIN_YEAR: i32 = 1900;
/// Latest supported calendar year (inclusive). Kept below `time::Date::MAX`
/// (9999) so the trailing days of December's six-week grid always fit in
/// `time::Date` without overflow.
pub const MAX_YEAR: i32 = 9998;
/// Fixed number of week rows in a month grid.
pub const GRID_WEEKS: usize = 6;
/// Number of days in each week row.
pub const DAYS_PER_WEEK: usize = 7;
/// Rows of weeks in the two tall views.
pub const TALL_WEEKS: usize = 10;
/// The most grids on screen at once, and the months side by side.
pub const MAX_MONTHS: u8 = 3;
/// Weeks the continuous view shows before the one-month view's six.
const WEEKS_BEFORE: usize = 2;

/// Earliest selectable date (`MIN_YEAR-01-01`).
pub fn min_date() -> Date {
    Date::from_calendar_date(MIN_YEAR, Month::January, 1).expect("MIN_YEAR-01-01 is valid")
}

/// Latest selectable date (`MAX_YEAR-12-31`).
pub fn max_date() -> Date {
    Date::from_calendar_date(MAX_YEAR, Month::December, 31).expect("MAX_YEAR-12-31 is valid")
}

/// Whether `date` lies within the supported calendar range `[min_date(), max_date()]`.
pub fn is_in_range(date: Date) -> bool {
    date >= min_date() && date <= max_date()
}

/// Clamp `date` into `[min_date(), max_date()]`.
pub fn clamp_date(date: Date) -> Date {
    date.clamp(min_date(), max_date())
}

/// ISO 8601 week-year and week number (`1..=53`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct IsoWeek {
    pub year: i32,
    pub week: u8,
}

/// Week-start and week-numbering policy, kept in one place so regional rules
/// can be added later without scattering Monday/ISO assumptions.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum WeekRule {
    /// ISO 8601: weeks begin on Monday; week 1 contains the first Thursday.
    #[default]
    Iso,
}
impl WeekRule {
    /// First day of each row in the grid.
    pub const fn first_weekday(self) -> Weekday {
        match self {
            Self::Iso => Weekday::Monday,
        }
    }

    /// Column weekdays in display order.
    pub const fn weekdays(self) -> [Weekday; DAYS_PER_WEEK] {
        match self {
            Self::Iso => [
                Weekday::Monday,
                Weekday::Tuesday,
                Weekday::Wednesday,
                Weekday::Thursday,
                Weekday::Friday,
                Weekday::Saturday,
                Weekday::Sunday,
            ],
        }
    }

    /// Zero-based offset (`0..=6`) of `weekday` from the start of the week.
    pub const fn days_from_week_start(self, weekday: Weekday) -> u8 {
        match self {
            Self::Iso => weekday.number_days_from_monday(),
        }
    }

    /// First day of the week containing `date`.
    pub fn week_start(self, date: Date) -> Date {
        let offset = i64::from(self.days_from_week_start(date.weekday()));
        date - Duration::days(offset)
    }

    /// Last day of the week containing `date`.
    pub fn week_end(self, date: Date) -> Date {
        self.week_start(date) + Duration::days((DAYS_PER_WEEK - 1) as i64)
    }

    /// Week-year and week number for the row containing `date`.
    pub fn week_number(self, date: Date) -> IsoWeek {
        match self {
            Self::Iso => {
                let (year, week, _) = date.to_iso_week_date();
                IsoWeek { year, week }
            }
        }
    }
}

/// A validated calendar month within `[MIN_YEAR, MAX_YEAR]`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct YearMonth {
    year: i32,
    month: Month,
}
impl YearMonth {
    const MIN_LINEAR: i64 = (MIN_YEAR as i64) * 12;
    const MAX_LINEAR: i64 = (MAX_YEAR as i64) * 12 + 11;

    /// Construct a `YearMonth` if `year` is within `MIN_YEAR..=MAX_YEAR`.
    pub const fn new(year: i32, month: Month) -> Option<Self> {
        if year < MIN_YEAR || year > MAX_YEAR {
            return None;
        }
        Some(Self { year, month })
    }

    /// Earliest supported month (`MIN_YEAR-01`).
    pub const fn min() -> Self {
        Self {
            year: MIN_YEAR,
            month: Month::January,
        }
    }

    /// Latest supported month (`MAX_YEAR-12`).
    pub const fn max() -> Self {
        Self {
            year: MAX_YEAR,
            month: Month::December,
        }
    }

    /// The month containing `date` (clamped into the supported range).
    pub fn from_date(date: Date) -> Self {
        let clamped = clamp_date(date);
        Self {
            year: clamped.year(),
            month: clamped.month(),
        }
    }

    pub const fn year(self) -> i32 {
        self.year
    }

    pub const fn month(self) -> Month {
        self.month
    }

    /// Number of calendar days in this month (28, 29, 30 or 31).
    pub fn days_in_month(self) -> u8 {
        self.month.length(self.year)
    }

    /// First day of this month.
    pub fn first_day(self) -> Date {
        Date::from_calendar_date(self.year, self.month, 1).expect("valid YearMonth")
    }

    /// Date in this month with `day` clamped to `1..=self.days_in_month()`.
    pub fn clamp_day(self, day: u8) -> Date {
        let day = day.clamp(1, self.days_in_month());
        Date::from_calendar_date(self.year, self.month, day).expect("clamped day is valid")
    }

    /// The month `date` is in. A grid of a tall view can reach the month just
    /// outside the supported range, whose days cannot be chosen.
    pub fn of(date: Date) -> Self {
        Self {
            year: date.year(),
            month: date.month(),
        }
    }

    /// The month before (`-1`) or after (`1`) this one, also past the ends of
    /// the supported range.
    fn neighbor(self, delta: i32) -> Self {
        let linear = self.year * 12 + i32::from(u8::from(self.month) - 1) + delta;
        let month = Month::try_from((linear.rem_euclid(12) + 1) as u8);
        Self {
            year: linear.div_euclid(12),
            month: month.expect("1..=12 is a valid Month"),
        }
    }

    /// How many weeks hold a day of this month: 4, 5 or 6.
    fn weeks(self, rule: WeekRule) -> usize {
        let before = rule.days_from_week_start(self.first_day().weekday());
        usize::from(before + self.days_in_month()).div_ceil(DAYS_PER_WEEK)
    }

    /// Move by `delta` months, clamping at `Self::min()` and `Self::max()`.
    pub fn shift_months(self, delta: i32) -> Self {
        let linear = i64::from(self.year) * 12 + i64::from(u8::from(self.month) - 1);
        let target = (linear + i64::from(delta)).clamp(Self::MIN_LINEAR, Self::MAX_LINEAR);
        let year = target.div_euclid(12) as i32;
        let month_num = (target.rem_euclid(12) + 1) as u8;
        let month = Month::try_from(month_num).expect("1..=12 is a valid Month");
        Self { year, month }
    }
}

/// One cell in a six-week month grid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarDay {
    pub date: Date,
    /// True when `date` belongs to the grid's shown month.
    pub in_shown_month: bool,
    /// True when `date` lies inside `[min_date(), max_date()]`. Trailing days in
    /// `MAX_YEAR-12` fall in `MAX_YEAR + 1` and are out of range.
    pub in_range: bool,
}

/// One row of seven consecutive days sharing a week number.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarWeek {
    pub iso_week: IsoWeek,
    pub days: [CalendarDay; DAYS_PER_WEEK],
}

/// Fixed six-week grid for one shown month.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonthGrid {
    pub month: YearMonth,
    pub rule: WeekRule,
    pub weeks: [CalendarWeek; GRID_WEEKS],
}
impl MonthGrid {
    /// Build the fixed six-week grid for `month` under `rule`.
    pub fn for_month(month: YearMonth, rule: WeekRule) -> Self {
        let grid_start = rule.week_start(month.first_day());
        let weeks = std::array::from_fn(|row| week(month, rule, grid_start, row));
        Self { month, rule, weeks }
    }
}

/// Row `row` of a grid of `month` that starts on `start`.
fn week(month: YearMonth, rule: WeekRule, start: Date, row: usize) -> CalendarWeek {
    let row_start = start + Duration::days((row * DAYS_PER_WEEK) as i64);
    let iso_week = rule.week_number(row_start);
    let days = std::array::from_fn(|col| {
        let date = row_start + Duration::days(col as i64);
        CalendarDay {
            date,
            in_shown_month: YearMonth::of(date) == month,
            in_range: is_in_range(date),
        }
    });
    CalendarWeek { iso_week, days }
}

/// One grid on screen: the rows of weeks of the view's grid in one place.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarGrid {
    /// The month it is of; in the continuous view the current one.
    pub month: YearMonth,
    all: [CalendarWeek; TALL_WEEKS],
    rows: usize,
}
impl CalendarGrid {
    /// Its rows of weeks, from the top.
    pub fn weeks(&self) -> &[CalendarWeek] {
        &self.all[..self.rows]
    }

    /// The months that the rows of one unbroken grid go with, from the top: each
    /// with its first row and how many. A week goes with the month that holds
    /// its Thursday, the ISO rule.
    pub fn month_spans(&self) -> impl Iterator<Item = MonthSpan> + '_ {
        let of = |week: &CalendarWeek| YearMonth::of(week.days[3].date);
        let mut row = 0;
        self.weeks()
            .chunk_by(move |a, b| of(a) == of(b))
            .map(move |weeks| {
                let span = MonthSpan {
                    month: of(&weeks[0]),
                    row,
                    rows: weeks.len(),
                };
                row += weeks.len();
                span
            })
    }
}

/// The rows that go with one month in the continuous view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonthSpan {
    pub month: YearMonth,
    /// The first of them.
    pub row: usize,
    pub rows: usize,
}

/// Navigation commands for [`CalendarState`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CalendarMove {
    PrevDay,
    NextDay,
    PrevWeek,
    NextWeek,
    StartOfWeek,
    EndOfWeek,
    PrevMonth,
    NextMonth,
    PrevYear,
    NextYear,
    Today,
}

/// State of an open calendar: the view, the selected day and the
/// caller-supplied "today".
///
/// Selecting a day makes its month the current one. [`CalendarState::browse`]
/// shows other months and leaves the selected day where it is, so that it can be
/// off the screen. Side by side, [`MAX_MONTHS`] consecutive months are on screen
/// and the current one is among them; the other views move with the current month.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarState {
    /// Side by side, the first month on screen; otherwise the current one.
    first: YearMonth,
    month: YearMonth,
    view: CalendarView,
    selected: Date,
    today: Date,
    rule: WeekRule,
}
impl CalendarState {
    /// Start on `today` (clamped into the supported range) with one month.
    pub fn new(today: Date) -> Self {
        let today = clamp_date(today);
        Self {
            first: YearMonth::from_date(today),
            month: YearMonth::from_date(today),
            view: CalendarView::Month,
            selected: today,
            today,
            rule: WeekRule::Iso,
        }
    }

    /// The current month: the selected day's, or the one browsed to.
    pub const fn shown(&self) -> YearMonth {
        self.month
    }

    /// The day the keyboard is on and moves from: the selected one or, in another
    /// month, the same day of that month.
    pub fn cursor(&self) -> Date {
        if YearMonth::from_date(self.selected) == self.month {
            self.selected
        } else {
            self.month.clamp_day(self.selected.day())
        }
    }

    pub const fn view(&self) -> CalendarView {
        self.view
    }

    /// How many months the selection can move among before what is on screen
    /// moves: three side by side, one otherwise.
    const fn span(&self) -> u8 {
        match self.view {
            CalendarView::SideBySide => MAX_MONTHS,
            _ => 1,
        }
    }

    /// How many grids are on screen: one per month side by side and stacked.
    pub const fn grids(&self) -> usize {
        match self.view {
            CalendarView::Stacked | CalendarView::SideBySide => MAX_MONTHS as usize,
            CalendarView::Month | CalendarView::Continuous => 1,
        }
    }

    /// The first month on screen side by side.
    pub const fn first_shown(&self) -> YearMonth {
        self.first
    }

    /// The month of the grid in place `slot`, from the left or the top; `None`
    /// past the last. Stacked, one of them can be outside the supported range.
    pub fn month_at(&self, slot: usize) -> Option<YearMonth> {
        (slot < self.grids()).then(|| match self.view {
            CalendarView::Month | CalendarView::Continuous => self.shown(),
            CalendarView::Stacked => self.shown().neighbor(slot as i32 - 1),
            CalendarView::SideBySide => self.first.shift_months(slot as i32),
        })
    }

    /// The place of the grid of `month`, if it has one on screen.
    pub fn slot_of(&self, month: YearMonth) -> Option<usize> {
        (0..self.grids()).find(|slot| self.month_at(*slot) == Some(month))
    }

    /// Whether `day`, of the grid of a month on screen, is there. Where every
    /// month has its own grid, days outside each are left blank, so that every
    /// date is there once.
    pub const fn shows(&self, day: &CalendarDay) -> bool {
        matches!(self.view, CalendarView::Month | CalendarView::Continuous) || day.in_shown_month
    }

    /// Whether `day`, of one of the grids, is drawn as another month's.
    pub fn is_dimmed(&self, day: &CalendarDay) -> bool {
        if self.view.is_tall() {
            YearMonth::of(day.date) != self.shown()
        } else {
            !day.in_shown_month
        }
    }

    /// Change the view. Side by side starts with the current month in the
    /// middle. The same view again changes nothing.
    pub fn set_view(&mut self, view: CalendarView) {
        if view != self.view {
            self.view = view;
            self.center(self.shown());
        }
    }

    /// Show `month` in the middle, as far as the supported range allows.
    fn center(&mut self, month: YearMonth) {
        self.first = self.first_clamped(month.shift_months(-i32::from(self.span() / 2)));
    }

    /// `first`, moved back so that no month on screen is past the last one.
    fn first_clamped(&self, first: YearMonth) -> YearMonth {
        first.min(YearMonth::max().shift_months(1 - i32::from(self.span())))
    }

    pub const fn selected(&self) -> Date {
        self.selected
    }

    pub const fn today(&self) -> Date {
        self.today
    }

    pub const fn rule(&self) -> WeekRule {
        self.rule
    }

    /// Build the six-week grid for the current month.
    pub fn grid(&self) -> MonthGrid {
        MonthGrid::for_month(self.shown(), self.rule)
    }

    /// The month of the grid in place `slot`, the first day of its first row
    /// and how many rows it has.
    fn rows_of(&self, slot: usize) -> Option<(YearMonth, Date, usize)> {
        let month = self.month_at(slot)?;
        let start = self.rule.week_start(month.first_day());
        let weeks_later = |weeks: usize| start + Duration::days((weeks * DAYS_PER_WEEK) as i64);
        Some(match self.view {
            CalendarView::Month | CalendarView::SideBySide => (month, start, GRID_WEEKS),
            CalendarView::Continuous => (
                month,
                start - Duration::days((WEEKS_BEFORE * DAYS_PER_WEEK) as i64),
                TALL_WEEKS,
            ),
            CalendarView::Stacked => {
                // The current month whole; what is left of the ten rows is the
                // end of the month before, which gets the odd one, and the
                // start of the month after.
                let rest = TALL_WEEKS - self.shown().weeks(self.rule);
                match slot {
                    0 => {
                        let rows = rest.div_ceil(2);
                        (month, weeks_later(month.weeks(self.rule) - rows), rows)
                    }
                    1 => (month, start, month.weeks(self.rule)),
                    _ => (month, start, rest / 2),
                }
            }
        })
    }

    /// How many rows of weeks the grid in place `slot` is laid out with.
    pub fn grid_rows(&self, slot: usize) -> usize {
        self.rows_of(slot).map_or(0, |(.., rows)| rows)
    }

    /// The grid in place `slot`; `None` past the last.
    pub fn grid_at(&self, slot: usize) -> Option<CalendarGrid> {
        let (month, start, rows) = self.rows_of(slot)?;
        // Past the rows there are, the array repeats the first one.
        let all = std::array::from_fn(|row| {
            let row = if row < rows { row } else { 0 };
            week(month, self.rule, start, row)
        });
        Some(CalendarGrid { month, all, rows })
    }

    /// Update the reference "today" (clamped into range) without changing the
    /// user's current selection or shown month.
    pub fn set_today(&mut self, today: Date) {
        self.today = clamp_date(today);
    }

    /// Midnight or a clock change: a selection still on the old today follows it,
    /// without leaving a month that was browsed to.
    pub fn follow_today(&mut self, today: Date) {
        let (follows, browsing) = (
            self.selected == self.today,
            YearMonth::from_date(self.selected) != self.month,
        );
        self.set_today(today);
        if follows && browsing {
            self.selected = self.today;
        } else if follows {
            self.select(self.today);
        }
    }

    /// Show the month `months` further, or as many months side by side, and leave
    /// the selected day alone. Side by side, the current month is the one closest
    /// to that day. Returns whether anything changed.
    pub fn browse(&mut self, months: i32) -> bool {
        let before = (self.month, self.first);
        self.first = self.first_clamped(self.first.shift_months(months));
        let last = self.first.shift_months(i32::from(self.span()) - 1);
        self.month = YearMonth::from_date(self.selected).clamp(self.first, last);
        before != (self.month, self.first)
    }

    /// Select `date` (clamped into range). The months on screen side by side
    /// stay while its month is one of them, and move just far enough to show it otherwise.
    /// Returns whether the selection or the months changed.
    pub fn select(&mut self, date: Date) -> bool {
        let target = clamp_date(date);
        let month = YearMonth::from_date(target);
        let before = (self.selected, self.month, self.first);
        self.selected = target;
        self.month = month;
        let last = self.first.shift_months(i32::from(self.span()) - 1);
        if month < self.first {
            self.first = month;
        } else if month > last {
            self.first = month.shift_months(1 - i32::from(self.span()));
        }
        before != (self.selected, self.month, self.first)
    }

    /// Apply a navigation move, which selects the day it leads to and starts from
    /// [`Self::cursor`]. Moves stop at the ends of `[min_date(), max_date()]`
    /// and month/year moves clamp the day of the month. In the views of one
    /// current month, that month follows the selected day. Side by side, month
    /// and year moves take the months along with the selection; day and week
    /// moves and Today move them only if the new day's month is not on screen:
    /// a day or week move by as little as needed, Today with its month in the
    /// middle.
    /// Returns whether state changed.
    pub fn apply(&mut self, action: CalendarMove) -> bool {
        match action {
            CalendarMove::PrevDay => self.shift_days(-1),
            CalendarMove::NextDay => self.shift_days(1),
            CalendarMove::PrevWeek => self.shift_days(-(DAYS_PER_WEEK as i64)),
            CalendarMove::NextWeek => self.shift_days(DAYS_PER_WEEK as i64),
            CalendarMove::StartOfWeek => self.select(self.rule.week_start(self.cursor())),
            CalendarMove::EndOfWeek => self.select(self.rule.week_end(self.cursor())),
            CalendarMove::PrevMonth => self.shift_months(-1),
            CalendarMove::NextMonth => self.shift_months(1),
            CalendarMove::PrevYear => self.shift_months(-12),
            CalendarMove::NextYear => self.shift_months(12),
            CalendarMove::Today => {
                let month = YearMonth::from_date(self.today);
                let last = self.first.shift_months(i32::from(self.span()) - 1);
                let away = month < self.first || month > last;
                if away {
                    self.center(month);
                }
                self.select(self.today) || away
            }
        }
    }

    fn shift_days(&mut self, days: i64) -> bool {
        let target = self.cursor().checked_add(Duration::days(days)).map_or_else(
            || if days < 0 { min_date() } else { max_date() },
            clamp_date,
        );
        self.select(target)
    }

    fn shift_months(&mut self, months: i32) -> bool {
        let target = self
            .shown()
            .shift_months(months)
            .clamp_day(self.cursor().day());
        let first = self.first;
        self.first = self.first_clamped(first.shift_months(months));
        self.select(target) || self.first != first
    }
}

#[cfg(test)]
mod side_by_side {
    use super::*;

    fn d(year: i32, month: u8, day: u8) -> Date {
        Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
    }

    fn m(year: i32, month: u8) -> YearMonth {
        YearMonth::new(year, Month::try_from(month).unwrap()).unwrap()
    }

    fn three(today: Date) -> CalendarState {
        let mut state = CalendarState::new(today);
        state.set_view(CalendarView::SideBySide);
        state
    }

    fn shown(state: &CalendarState) -> (YearMonth, Date) {
        (state.first_shown(), state.selected())
    }

    #[test]
    fn opens_around_the_selected_month_across_a_year_boundary() {
        let state = three(d(2026, 12, 27));
        assert_eq!(state.month_at(0), Some(m(2026, 11)));
        assert_eq!(state.month_at(1), Some(m(2026, 12)));
        assert_eq!(state.month_at(2), Some(m(2027, 1)));
        assert_eq!(state.month_at(3), None);
        assert_eq!(state.slot_of(m(2027, 1)), Some(2));
        assert_eq!(state.slot_of(m(2027, 2)), None);
    }

    #[test]
    fn every_date_of_three_months_is_there_once() {
        // Months of 4, 5 and 6 rows: February 2027 starts on a Monday.
        for today in [d(2027, 2, 10), d(2026, 12, 27), d(2026, 8, 15)] {
            let state = three(today);
            let mut dates: Vec<Date> = Vec::new();
            for slot in 0..3 {
                let grid = state.grid_at(slot).unwrap();
                dates.extend(
                    grid.weeks()
                        .iter()
                        .flat_map(|week| week.days)
                        .filter(|day| state.shows(day))
                        .map(|day| day.date),
                );
            }
            let first = state.first_shown().first_day();
            for (offset, date) in dates.iter().enumerate() {
                assert_eq!(*date, first + Duration::days(offset as i64));
            }
            let days: usize = (0..3)
                .map(|slot| usize::from(state.month_at(slot).unwrap().days_in_month()))
                .sum();
            assert_eq!(dates.len(), days);
        }
    }

    #[test]
    fn days_and_clicks_move_the_months_only_to_keep_the_day_on_screen() {
        let mut state = three(d(2026, 12, 27));
        // Into the next and the previous month: already on screen.
        for date in [d(2027, 1, 31), d(2026, 11, 1), d(2027, 1, 31)] {
            assert!(state.select(date));
            assert_eq!(shown(&state), (m(2026, 11), date));
        }
        // One day further leaves the screen: one month on.
        assert!(state.apply(CalendarMove::NextDay));
        assert_eq!(shown(&state), (m(2026, 12), d(2027, 2, 1)));
        // And back, which is on screen again.
        assert!(state.apply(CalendarMove::PrevDay));
        assert_eq!(shown(&state), (m(2026, 12), d(2027, 1, 31)));
        // Before the first month: that month becomes the first.
        state.select(d(2026, 12, 3));
        assert!(state.apply(CalendarMove::PrevWeek));
        assert_eq!(shown(&state), (m(2026, 11), d(2026, 11, 26)));
    }

    #[test]
    fn month_and_year_moves_take_the_months_along() {
        let mut state = three(d(2027, 1, 31));
        assert!(state.apply(CalendarMove::NextMonth));
        assert_eq!(shown(&state), (m(2027, 1), d(2027, 2, 28)));
        assert!(state.apply(CalendarMove::PrevMonth));
        assert_eq!(shown(&state), (m(2026, 12), d(2027, 1, 28)));
        // The selected day keeps its place, here the left one.
        state.select(d(2026, 12, 9));
        assert!(state.apply(CalendarMove::NextMonth));
        assert_eq!(shown(&state), (m(2027, 1), d(2027, 1, 9)));
        assert!(state.apply(CalendarMove::PrevYear));
        assert_eq!(shown(&state), (m(2026, 1), d(2026, 1, 9)));
    }

    #[test]
    fn today_stays_put_when_on_screen_and_returns_to_the_middle_otherwise() {
        let today = d(2026, 12, 27);
        let mut state = three(today);
        state.apply(CalendarMove::NextMonth);
        // December is now on the left, and stays there.
        assert!(state.apply(CalendarMove::Today));
        assert_eq!(shown(&state), (m(2026, 12), today));
        assert!(!state.apply(CalendarMove::Today));
        for _ in 0..5 {
            state.apply(CalendarMove::NextMonth);
        }
        assert!(state.apply(CalendarMove::Today));
        assert_eq!(shown(&state), (m(2026, 11), today));
    }

    #[test]
    fn the_ends_of_the_range_keep_three_real_months() {
        let low = three(min_date());
        assert_eq!(shown(&low), (YearMonth::min(), min_date()));
        let high = three(max_date());
        assert_eq!(shown(&high), (m(9998, 10), max_date()));
        let mut state = low;
        assert!(!state.apply(CalendarMove::PrevMonth));
        assert!(!state.apply(CalendarMove::PrevDay));
        assert!(state.apply(CalendarMove::NextMonth));
        assert_eq!(shown(&state), (m(1900, 2), d(1900, 2, 1)));
        // Back to January, where the months cannot move further.
        assert!(state.apply(CalendarMove::PrevMonth));
        assert_eq!(shown(&state), (YearMonth::min(), min_date()));
        let mut state = high;
        assert!(!state.apply(CalendarMove::NextMonth));
        assert!(state.apply(CalendarMove::PrevMonth));
        assert_eq!(shown(&state), (m(9998, 9), d(9998, 11, 30)));
    }

    #[test]
    fn changing_the_view_centers_the_selected_month() {
        let mut state = three(d(2026, 12, 27));
        state.select(d(2027, 1, 5));
        state.set_view(CalendarView::SideBySide);
        assert_eq!(state.first_shown(), m(2026, 11), "nothing changed");
        state.set_view(CalendarView::Month);
        assert_eq!((state.grids(), state.first_shown()), (1, m(2027, 1)));
        state.set_view(CalendarView::SideBySide);
        assert_eq!(state.first_shown(), m(2026, 12));
    }
}

#[cfg(test)]
mod tall {
    use super::*;

    fn d(year: i32, month: u8, day: u8) -> Date {
        Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
    }

    fn m(year: i32, month: u8) -> YearMonth {
        YearMonth::of(d(year, month, 1))
    }

    fn with(view: CalendarView, today: Date) -> CalendarState {
        let mut state = CalendarState::new(today);
        state.set_view(view);
        state
    }

    /// The dates on screen, in the order of the grids.
    fn dates(state: &CalendarState) -> Vec<Date> {
        (0..state.grids())
            .flat_map(|slot| {
                let grid = state.grid_at(slot).unwrap();
                grid.weeks()
                    .iter()
                    .flat_map(|week| week.days)
                    .filter(|day| state.shows(day))
                    .map(|day| day.date)
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn rows(state: &CalendarState) -> Vec<usize> {
        (0..state.grids()).map(|s| state.grid_rows(s)).collect()
    }

    fn consecutive(dates: &[Date]) -> bool {
        dates.windows(2).all(|p| p[0].next_day() == Some(p[1]))
    }

    /// Months of 4, 5 and 6 rows: February 2027 starts on a Monday and August
    /// 2026 on a Saturday.
    #[test]
    fn stacked_has_ten_rows_around_the_whole_current_month() {
        for (today, expected) in [
            (d(2027, 2, 10), [3, 4, 3]),
            (d(2026, 12, 27), [3, 5, 2]),
            (d(2027, 1, 1), [3, 5, 2]),
            (d(2026, 8, 15), [2, 6, 2]),
        ] {
            let state = with(CalendarView::Stacked, today);
            assert_eq!(rows(&state), expected, "{today}");
            let shown = state.shown();
            assert_eq!(state.month_at(0), Some(shown.shift_months(-1)));
            assert_eq!(state.month_at(1), Some(shown));
            assert_eq!(state.month_at(2), Some(shown.shift_months(1)));
            let dates = dates(&state);
            assert!(consecutive(&dates), "{today}: each date once");
            // Every row holds a day of its month.
            for slot in 0..3 {
                let grid = state.grid_at(slot).unwrap();
                assert!(
                    grid.weeks()
                        .iter()
                        .all(|week| week.days.iter().any(|day| state.shows(day)))
                );
            }
            // The end of the month before and the start of the one after.
            let before = state.grid_at(0).unwrap();
            assert_eq!(
                before
                    .weeks()
                    .last()
                    .unwrap()
                    .days
                    .iter()
                    .rfind(|day| state.shows(day))
                    .unwrap()
                    .date,
                shown.first_day().previous_day().unwrap()
            );
            assert!(dates.contains(&shown.clamp_day(31)));
            assert!(dates.contains(&shown.shift_months(1).first_day()));
        }
    }

    #[test]
    fn continuous_is_the_one_month_grid_with_two_weeks_before_and_after() {
        for today in [
            d(2027, 2, 10),
            d(2026, 12, 27),
            d(2027, 1, 1),
            d(2026, 6, 1),
            d(2026, 8, 31),
        ] {
            let state = with(CalendarView::Continuous, today);
            let grid = state.grid_at(0).unwrap();
            assert_eq!((state.grids(), grid.weeks().len()), (1, TALL_WEEKS));
            assert!(state.grid_at(1).is_none());
            let month = state.grid();
            assert_eq!(grid.weeks()[2..8], month.weeks, "{today}");
            assert!(consecutive(&dates(&state)));
            assert_eq!(dates(&state).len(), 70);
        }
    }

    #[test]
    fn a_week_goes_with_the_month_of_its_thursday() {
        let spans = |today| -> Vec<(YearMonth, usize, usize)> {
            with(CalendarView::Continuous, today)
                .grid_at(0)
                .unwrap()
                .month_spans()
                .map(|span| (span.month, span.row, span.rows))
                .collect()
        };
        // The week of 30 November is December's, that of 28 December too.
        assert_eq!(
            spans(d(2026, 12, 27)),
            [(m(2026, 11), 0, 2), (m(2026, 12), 2, 5), (m(2027, 1), 7, 3)]
        );
        // January 2027 begins on a Friday: its first week is December's.
        assert_eq!(
            spans(d(2027, 1, 15)),
            [(m(2026, 12), 0, 3), (m(2027, 1), 3, 4), (m(2027, 2), 7, 3)]
        );
        // Every row is in exactly one span, and none is a single row.
        for months in 0..48 {
            let month = m(2026, 1).shift_months(months);
            let spans = spans(month.first_day());
            assert_eq!(spans.iter().map(|s| s.2).sum::<usize>(), TALL_WEEKS);
            assert!(spans.iter().all(|s| (2..=6).contains(&s.2)), "{spans:?}");
            assert!(spans.iter().any(|s| s.0 == month));
        }
    }

    #[test]
    fn any_day_of_another_month_makes_it_current() {
        for view in [CalendarView::Continuous, CalendarView::Stacked] {
            let mut state = with(view, d(2026, 12, 27));
            let dimmed = |state: &CalendarState| -> Vec<Date> {
                (0..state.grids())
                    .flat_map(|slot| {
                        let grid = state.grid_at(slot).unwrap();
                        grid.weeks()
                            .iter()
                            .flat_map(|week| week.days)
                            .filter(|day| state.shows(day) && !state.is_dimmed(day))
                            .map(|day| day.date)
                            .collect::<Vec<_>>()
                    })
                    .collect()
            };
            let current = dimmed(&state);
            assert_eq!(
                (current.first(), current.len()),
                (Some(&d(2026, 12, 1)), 31)
            );
            assert!(state.apply(CalendarMove::PrevWeek));
            assert_eq!(state.shown(), m(2026, 12));
            // A click on a dimmed day, a day move across the year, a month move.
            assert!(state.select(d(2027, 1, 3)));
            assert_eq!(
                (state.shown(), state.first_shown()),
                (m(2027, 1), m(2027, 1))
            );
            assert_eq!(dimmed(&state).len(), 31);
            state.select(d(2027, 1, 1));
            assert!(state.apply(CalendarMove::PrevDay));
            assert_eq!(state.shown(), m(2026, 12));
            assert!(state.apply(CalendarMove::NextMonth));
            assert_eq!(
                (state.shown(), state.selected()),
                (m(2027, 1), d(2027, 1, 31))
            );
            assert!(state.apply(CalendarMove::Today));
            assert_eq!(
                (state.shown(), state.selected()),
                (m(2026, 12), d(2026, 12, 27))
            );
            assert!(!state.apply(CalendarMove::Today));
        }
    }

    #[test]
    fn the_ends_of_the_range_keep_ten_rows_with_days_that_cannot_be_chosen() {
        for view in [CalendarView::Continuous, CalendarView::Stacked] {
            for today in [min_date(), max_date()] {
                let state = with(view, today);
                assert_eq!(rows(&state).iter().sum::<usize>(), TALL_WEEKS);
                let dates = dates(&state);
                assert!(consecutive(&dates), "{view:?} {today}");
                assert!(dates.iter().any(|date| !is_in_range(*date)));
                for slot in 0..state.grids() {
                    for week in state.grid_at(slot).unwrap().weeks() {
                        assert!(
                            week.days
                                .iter()
                                .all(|day| day.in_range == is_in_range(day.date))
                        );
                    }
                }
            }
        }
        let low = with(CalendarView::Stacked, min_date());
        assert_eq!(low.month_at(0), Some(m(1899, 12)));
        let high = with(CalendarView::Stacked, max_date());
        assert_eq!(high.month_at(2), Some(m(9999, 1)));
        let mut state = with(CalendarView::Continuous, min_date());
        assert!(!state.apply(CalendarMove::PrevMonth));
        assert!(!state.apply(CalendarMove::PrevDay));
    }
}
