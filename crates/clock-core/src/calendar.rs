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

/// Construct a calendar date from numeric `(year, month, day)` if valid and
/// inside `[min_date(), max_date()]`.
pub fn date_from_ymd(year: i32, month: u8, day: u8) -> Option<Date> {
    let month = Month::try_from(month).ok()?;
    let date = Date::from_calendar_date(year, month, day).ok()?;
    is_in_range(date).then_some(date)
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

/// State of an open month calendar: the shown month, the selected day and the
/// caller-supplied "today".
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CalendarState {
    shown: YearMonth,
    selected: Date,
    today: Date,
    rule: WeekRule,
}
impl CalendarState {
    /// Start on `today` (clamped into the supported range).
    pub fn new(today: Date) -> Self {
        let today = clamp_date(today);
        Self {
            shown: YearMonth::from_date(today),
            selected: today,
            today,
            rule: WeekRule::Iso,
        }
    }

    pub const fn shown(&self) -> YearMonth {
        self.shown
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

    /// Build the six-week grid for the currently shown month.
    pub fn grid(&self) -> MonthGrid {
        MonthGrid::for_month(self.shown, self.rule)
    }

    /// Update the reference "today" (clamped into range) without changing the
    /// user's current selection or shown month.
    pub fn set_today(&mut self, today: Date) {
        self.today = clamp_date(today);
    }

    /// Select `date` (clamped into range) and show its month. Returns whether
    /// the selection or shown month changed.
    pub fn select(&mut self, date: Date) -> bool {
        let target = clamp_date(date);
        let target_month = YearMonth::from_date(target);
        let changed = target != self.selected || target_month != self.shown;
        self.selected = target;
        self.shown = target_month;
        changed
    }

    /// Apply a navigation move. Moves stop at the ends of `[min_date(), max_date()]`,
    /// month/year moves clamp the day of the month, and moving the selection out
    /// of the shown month updates the shown month. Returns whether state changed.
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
            CalendarMove::Today => self.select(self.today),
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
        let target_month = self.shown.shift_months(months);
        let target = target_month.clamp_day(self.selected.day());
        self.select(target)
    }
}
