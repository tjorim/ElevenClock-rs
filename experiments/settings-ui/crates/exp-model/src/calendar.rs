//! ISO month grid: Monday first, week numbers from `time`.

use time::{Date, Month, Weekday};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DayCell {
    pub day: u8,
    pub in_month: bool,
    pub iso_week: u8,
    pub iso_year: i32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MonthGrid {
    pub year: i32,
    pub month: Month,
    pub weeks: Vec<WeekRow>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WeekRow {
    pub iso_week: u8,
    pub days: [DayCell; 7],
}

pub fn month_grid(year: i32, month: Month) -> MonthGrid {
    let first = Date::from_calendar_date(year, month, 1).expect("valid month");
    let start = first.prev_day_until_monday();
    let mut weeks = Vec::new();
    let mut cursor = start;
    loop {
        let (_iso_year, iso_week, _) = cursor.to_iso_week_date();
        let mut days = Vec::with_capacity(7);
        for _ in 0..7 {
            let (cell_year, cell_week, _) = cursor.to_iso_week_date();
            days.push(DayCell {
                day: cursor.day(),
                in_month: cursor.month() == month && cursor.year() == year,
                iso_week: cell_week,
                iso_year: cell_year,
            });
            cursor = cursor.next_day().expect("date range");
        }
        weeks.push(WeekRow {
            iso_week,
            days: days.try_into().unwrap(),
        });
        if (cursor.month() != month || cursor.year() != year)
            && weeks.len() >= 4
            && cursor.weekday() == Weekday::Monday
        {
            break;
        }
        if weeks.len() >= 6 {
            break;
        }
    }
    MonthGrid { year, month, weeks }
}

trait MondaySeek {
    fn prev_day_until_monday(self) -> Date;
}

impl MondaySeek for Date {
    fn prev_day_until_monday(self) -> Date {
        let mut date = self;
        while date.weekday() != Weekday::Monday {
            date = date.previous_day().expect("date range");
        }
        date
    }
}

pub fn month_title(year: i32, month: Month) -> String {
    format!("{month} {year}")
}

pub const WEEKDAY_LABELS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn october_2026_starts_on_monday_and_shows_iso_weeks() {
        let grid = month_grid(2026, Month::October);
        assert_eq!(grid.weeks[0].days[0].day, 28); // 28 Sep 2026 is a Monday
        assert!(!grid.weeks[0].days[0].in_month);
        assert_eq!(grid.weeks[0].iso_week, 40);
        let thirteenth = grid
            .weeks
            .iter()
            .flat_map(|week| week.days.iter())
            .find(|day| day.in_month && day.day == 13)
            .unwrap();
        assert_eq!(thirteenth.iso_week, 42);
    }

    #[test]
    fn january_2027_keeps_iso_week_year_boundary() {
        let grid = month_grid(2027, Month::January);
        let first = grid
            .weeks
            .iter()
            .flat_map(|week| week.days.iter())
            .find(|day| day.in_month && day.day == 1)
            .unwrap();
        assert_eq!(first.iso_week, 53);
        assert_eq!(first.iso_year, 2026);
    }
}
