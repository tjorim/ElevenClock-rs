//! Month calendar grid and date navigation model.
//!
//! Pure date logic using `time::Date`: reads no system clock and holds no UI
//! state. "Today" is passed in by the caller. First-day-of-week and
//! week-numbering rules are isolated in [`WeekRule`]; only ISO 8601 (Monday
//! first, week 1 contains the year's first Thursday) is implemented.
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
/// The most months that can be on screen side by side.
pub const MAX_MONTHS: u8 = 3;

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
        let weeks = std::array::from_fn(|row| {
            let row_start = grid_start + Duration::days((row * DAYS_PER_WEEK) as i64);
            let iso_week = rule.week_number(row_start);
            let days = std::array::from_fn(|col| {
                let date = row_start + Duration::days(col as i64);
                CalendarDay {
                    date,
                    in_shown_month: date.year() == month.year() && date.month() == month.month(),
                    in_range: is_in_range(date),
                }
            });
            CalendarWeek { iso_week, days }
        });
        Self { month, rule, weeks }
    }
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

/// State of an open month calendar: the months on screen, the selected day and
/// the caller-supplied "today".
///
/// One month or [`MAX_MONTHS`] consecutive months are on screen, and the
/// selected day is always in one of them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarState {
    /// The first month on screen.
    first: YearMonth,
    /// How many months are on screen.
    months: u8,
    selected: Date,
    today: Date,
    rule: WeekRule,
}
impl CalendarState {
    /// Start on `today` (clamped into the supported range).
    pub fn new(today: Date) -> Self {
        let today = clamp_date(today);
        Self {
            first: YearMonth::from_date(today),
            months: 1,
            selected: today,
            today,
            rule: WeekRule::Iso,
        }
    }

    /// The month of the selected day.
    pub fn shown(&self) -> YearMonth {
        YearMonth::from_date(self.selected)
    }

    /// How many months are on screen.
    pub const fn months(&self) -> u8 {
        self.months
    }

    /// The first month on screen.
    pub const fn first_shown(&self) -> YearMonth {
        self.first
    }

    /// The month in place `slot`, counted from the left; `None` past the last.
    pub fn month_at(&self, slot: usize) -> Option<YearMonth> {
        (slot < usize::from(self.months)).then(|| self.first.shift_months(slot as i32))
    }

    /// The place `month` has on screen, if it is there.
    pub fn slot_of(&self, month: YearMonth) -> Option<usize> {
        (0..usize::from(self.months)).find(|slot| self.month_at(*slot) == Some(month))
    }

    /// Whether `day`, of the grid of a month on screen, belongs to that grid.
    /// Side by side, days outside each month are left blank, so that every date
    /// is there once.
    pub const fn shows(&self, day: &CalendarDay) -> bool {
        self.months == 1 || day.in_shown_month
    }

    /// Put `months` months on screen (`1..=MAX_MONTHS`), with the selected
    /// day's in the middle. The same number again changes nothing.
    pub fn set_months(&mut self, months: u8) {
        let months = months.clamp(1, MAX_MONTHS);
        if months != self.months {
            self.months = months;
            self.center(self.shown());
        }
    }

    /// Show `month` in the middle, as far as the supported range allows.
    fn center(&mut self, month: YearMonth) {
        self.first = self.first_clamped(month.shift_months(-i32::from(self.months / 2)));
    }

    /// `first`, moved back so that no month on screen is past the last one.
    fn first_clamped(&self, first: YearMonth) -> YearMonth {
        first.min(YearMonth::max().shift_months(1 - i32::from(self.months)))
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

    /// Build the six-week grid for the selected day's month.
    pub fn grid(&self) -> MonthGrid {
        MonthGrid::for_month(self.shown(), self.rule)
    }

    /// The six-week grid of the month in place `slot`; `None` past the last.
    pub fn grid_at(&self, slot: usize) -> Option<MonthGrid> {
        self.month_at(slot)
            .map(|month| MonthGrid::for_month(month, self.rule))
    }

    /// Update the reference "today" (clamped into range) without changing the
    /// user's current selection or shown month.
    pub fn set_today(&mut self, today: Date) {
        self.today = clamp_date(today);
    }

    /// Select `date` (clamped into range). The months on screen stay while its
    /// month is one of them, and move just far enough to show it otherwise.
    /// Returns whether the selection or the months changed.
    pub fn select(&mut self, date: Date) -> bool {
        let target = clamp_date(date);
        let month = YearMonth::from_date(target);
        let before = (self.selected, self.first);
        self.selected = target;
        let last = self.first.shift_months(i32::from(self.months) - 1);
        if month < self.first {
            self.first = month;
        } else if month > last {
            self.first = month.shift_months(1 - i32::from(self.months));
        }
        before != (self.selected, self.first)
    }

    /// Apply a navigation move. Moves stop at the ends of `[min_date(), max_date()]`
    /// and month/year moves clamp the day of the month. Month and year moves move
    /// the months on screen along with the selection. Day and week moves and
    /// Today move them only if the new day's month is not on screen: a day or
    /// week move by as little as needed, Today with its month in the middle.
    /// Returns whether state changed.
    pub fn apply(&mut self, action: CalendarMove) -> bool {
        match action {
            CalendarMove::PrevDay => self.shift_days(-1),
            CalendarMove::NextDay => self.shift_days(1),
            CalendarMove::PrevWeek => self.shift_days(-(DAYS_PER_WEEK as i64)),
            CalendarMove::NextWeek => self.shift_days(DAYS_PER_WEEK as i64),
            CalendarMove::StartOfWeek => self.select(self.rule.week_start(self.selected)),
            CalendarMove::EndOfWeek => self.select(self.rule.week_end(self.selected)),
            CalendarMove::PrevMonth => self.shift_months(-1),
            CalendarMove::NextMonth => self.shift_months(1),
            CalendarMove::PrevYear => self.shift_months(-12),
            CalendarMove::NextYear => self.shift_months(12),
            CalendarMove::Today => {
                let month = YearMonth::from_date(self.today);
                let away = self.slot_of(month).is_none();
                if away {
                    self.center(month);
                }
                self.select(self.today) || away
            }
        }
    }

    fn shift_days(&mut self, days: i64) -> bool {
        let target = self.selected.checked_add(Duration::days(days)).map_or_else(
            || if days < 0 { min_date() } else { max_date() },
            clamp_date,
        );
        self.select(target)
    }

    fn shift_months(&mut self, months: i32) -> bool {
        let target = self
            .shown()
            .shift_months(months)
            .clamp_day(self.selected.day());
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
        state.set_months(3);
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
                    grid.weeks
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
    fn changing_the_number_of_months_centers_the_selected_one() {
        let mut state = three(d(2026, 12, 27));
        state.select(d(2027, 1, 5));
        state.set_months(3);
        assert_eq!(state.first_shown(), m(2026, 11), "nothing changed");
        state.set_months(1);
        assert_eq!((state.months(), state.first_shown()), (1, m(2027, 1)));
        state.set_months(3);
        assert_eq!(state.first_shown(), m(2026, 12));
    }
}
