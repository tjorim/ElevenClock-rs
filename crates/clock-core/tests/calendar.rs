use clock_core::calendar::{
    CalendarMove, CalendarState, DAYS_PER_WEEK, GRID_WEEKS, IsoWeek, MAX_YEAR, MIN_YEAR, MonthGrid,
    WeekRule, YearMonth, clamp_date, is_in_range, max_date, min_date,
};
use proptest::prelude::*;
use time::{Date, Month, Weekday};

fn d(year: i32, month: u8, day: u8) -> Date {
    Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
}

#[test]
fn week_53_year_december_2026_and_january_2027() {
    // 2026 is a 53-week ISO year: 2026-12-31 is Thursday (2026-W53),
    // and 2027-01-01..03 are Fri..Sun still in 2026-W53.
    let dec = MonthGrid::for_month(
        YearMonth::new(2026, Month::December).unwrap(),
        WeekRule::Iso,
    );
    assert_eq!(dec.weeks[0].days[0].date, d(2026, 11, 30));
    assert!(!dec.weeks[0].days[0].in_shown_month);
    assert!(dec.weeks[0].days[1].in_shown_month);
    assert_eq!(
        dec.weeks[0].iso_week,
        IsoWeek {
            year: 2026,
            week: 49
        }
    );
    assert_eq!(
        dec.weeks[4].iso_week,
        IsoWeek {
            year: 2026,
            week: 53
        }
    );
    assert_eq!(dec.weeks[4].days[0].date, d(2026, 12, 28));
    assert_eq!(dec.weeks[4].days[3].date, d(2026, 12, 31));
    assert!(dec.weeks[4].days[3].in_shown_month);
    assert_eq!(dec.weeks[4].days[4].date, d(2027, 1, 1));
    assert!(!dec.weeks[4].days[4].in_shown_month);
    assert_eq!(
        dec.weeks[5].iso_week,
        IsoWeek {
            year: 2027,
            week: 1
        }
    );

    // 1 January 2027 belongs to ISO year 2026, week 53.
    let jan = MonthGrid::for_month(YearMonth::new(2027, Month::January).unwrap(), WeekRule::Iso);
    assert_eq!(
        jan.weeks[0].iso_week,
        IsoWeek {
            year: 2026,
            week: 53
        }
    );
    assert_eq!(jan.weeks[0].days[0].date, d(2026, 12, 28));
    assert_eq!(jan.weeks[0].days[4].date, d(2027, 1, 1));
    assert!(jan.weeks[0].days[4].in_shown_month);
    assert_eq!(
        jan.weeks[1].iso_week,
        IsoWeek {
            year: 2027,
            week: 1
        }
    );
    assert_eq!(jan.weeks[1].days[0].date, d(2027, 1, 4));
}

#[test]
fn january_1_in_previous_iso_year_week_52_and_december_29_to_31_in_next_iso_year() {
    // 2023-01-01 is Sunday -> 2022-W52.
    let jan_2023 =
        MonthGrid::for_month(YearMonth::new(2023, Month::January).unwrap(), WeekRule::Iso);
    assert_eq!(
        jan_2023.weeks[0].iso_week,
        IsoWeek {
            year: 2022,
            week: 52
        }
    );
    assert_eq!(jan_2023.weeks[0].days[0].date, d(2022, 12, 26));
    assert_eq!(jan_2023.weeks[0].days[6].date, d(2023, 1, 1));
    assert!(jan_2023.weeks[0].days[6].in_shown_month);

    // 2025-12-29 (Mon), 30 (Tue), 31 (Wed) belong to 2026-W01.
    let dec_2025 = MonthGrid::for_month(
        YearMonth::new(2025, Month::December).unwrap(),
        WeekRule::Iso,
    );
    assert_eq!(
        dec_2025.weeks[4].iso_week,
        IsoWeek {
            year: 2026,
            week: 1
        }
    );
    assert_eq!(dec_2025.weeks[4].days[0].date, d(2025, 12, 29));
    assert_eq!(dec_2025.weeks[4].days[1].date, d(2025, 12, 30));
    assert_eq!(dec_2025.weeks[4].days[2].date, d(2025, 12, 31));
    assert!(dec_2025.weeks[4].days[0].in_shown_month);
    assert!(dec_2025.weeks[4].days[1].in_shown_month);
    assert!(dec_2025.weeks[4].days[2].in_shown_month);
    assert_eq!(dec_2025.weeks[4].days[3].date, d(2026, 1, 1));
    assert!(!dec_2025.weeks[4].days[3].in_shown_month);
}

#[test]
fn leap_years_and_month_day_clamping() {
    // 2024 is leap: Jan 31 -> Feb 29.
    let mut state = CalendarState::new(d(2024, 1, 31));
    assert!(state.apply(CalendarMove::NextMonth));
    assert_eq!(state.selected(), d(2024, 2, 29));
    assert_eq!(
        state.shown(),
        YearMonth::new(2024, Month::February).unwrap()
    );

    // Year move off leap day clamps to Feb 28 in non-leap year.
    assert!(state.apply(CalendarMove::NextYear));
    assert_eq!(state.selected(), d(2025, 2, 28));
    assert_eq!(
        state.shown(),
        YearMonth::new(2025, Month::February).unwrap()
    );

    // 2025 is non-leap: Jan 31 -> Feb 28.
    let mut non_leap = CalendarState::new(d(2025, 1, 31));
    assert!(non_leap.apply(CalendarMove::NextMonth));
    assert_eq!(non_leap.selected(), d(2025, 2, 28));

    // Century rules: 1900 is NOT leap; 2000 IS leap.
    let mut c1900 = CalendarState::new(d(1900, 1, 31));
    assert!(c1900.apply(CalendarMove::NextMonth));
    assert_eq!(c1900.selected(), d(1900, 2, 28));

    let mut c2000 = CalendarState::new(d(2000, 1, 31));
    assert!(c2000.apply(CalendarMove::NextMonth));
    assert_eq!(c2000.selected(), d(2000, 2, 29));

    // 31-day to 30-day month clamping.
    let mut may31 = CalendarState::new(d(2026, 5, 31));
    assert!(may31.apply(CalendarMove::PrevMonth));
    assert_eq!(may31.selected(), d(2026, 4, 30));
}

#[test]
fn navigation_moves_and_month_rollover() {
    let mut state = CalendarState::new(d(2026, 3, 1)); // Sunday
    assert_eq!(state.shown(), YearMonth::new(2026, Month::March).unwrap());

    // StartOfWeek from Sunday 2026-03-01 jumps back to Monday 2026-02-23 and updates shown month.
    assert!(state.apply(CalendarMove::StartOfWeek));
    assert_eq!(state.selected(), d(2026, 2, 23));
    assert_eq!(
        state.shown(),
        YearMonth::new(2026, Month::February).unwrap()
    );

    // EndOfWeek jumps to Sunday 2026-03-01 and returns to March.
    assert!(state.apply(CalendarMove::EndOfWeek));
    assert_eq!(state.selected(), d(2026, 3, 1));
    assert_eq!(state.shown(), YearMonth::new(2026, Month::March).unwrap());

    // Day and week moves across month boundaries.
    assert!(state.apply(CalendarMove::PrevDay));
    assert_eq!(state.selected(), d(2026, 2, 28));
    assert_eq!(
        state.shown(),
        YearMonth::new(2026, Month::February).unwrap()
    );

    assert!(state.apply(CalendarMove::NextWeek));
    assert_eq!(state.selected(), d(2026, 3, 7));
    assert_eq!(state.shown(), YearMonth::new(2026, Month::March).unwrap());

    assert!(state.apply(CalendarMove::PrevWeek));
    assert_eq!(state.selected(), d(2026, 2, 28));

    assert!(state.apply(CalendarMove::NextDay));
    assert_eq!(state.selected(), d(2026, 3, 1));

    // Move away, then return to today.
    assert!(state.apply(CalendarMove::NextYear));
    assert_eq!(state.selected(), d(2027, 3, 1));
    assert!(state.apply(CalendarMove::PrevYear));
    assert_eq!(state.selected(), d(2026, 3, 1));

    assert!(state.apply(CalendarMove::NextMonth));
    assert_eq!(state.selected(), d(2026, 4, 1));
    assert!(state.apply(CalendarMove::Today));
    assert_eq!(state.selected(), d(2026, 3, 1));
    assert!(!state.apply(CalendarMove::Today));
}

#[test]
fn range_ends_stop_every_move_and_grid_stays_valid() {
    assert_eq!(min_date(), d(MIN_YEAR, 1, 1));
    assert_eq!(max_date(), d(MAX_YEAR, 12, 31));
    assert!(YearMonth::new(MIN_YEAR - 1, Month::December).is_none());
    assert!(YearMonth::new(MAX_YEAR + 1, Month::January).is_none());

    // Minimum end: 1900-01-01 (Monday).
    let mut at_min = CalendarState::new(min_date());
    for action in [
        CalendarMove::PrevDay,
        CalendarMove::PrevWeek,
        CalendarMove::PrevMonth,
        CalendarMove::PrevYear,
        CalendarMove::StartOfWeek,
    ] {
        assert!(!at_min.apply(action), "{action:?} should stop at min_date");
        assert_eq!(at_min.selected(), min_date());
        assert_eq!(at_min.shown(), YearMonth::min());
    }
    let min_grid = at_min.grid();
    assert_eq!(min_grid.weeks[0].days[0].date, min_date());
    assert!(min_grid.weeks[0].days[0].in_range);

    // Near minimum: PrevWeek clamps cleanly to min_date.
    let mut near_min = CalendarState::new(d(MIN_YEAR, 1, 4));
    assert!(near_min.apply(CalendarMove::PrevWeek));
    assert_eq!(near_min.selected(), min_date());

    // Maximum end: 9998-12-31.
    let mut at_max = CalendarState::new(max_date());
    for action in [
        CalendarMove::NextDay,
        CalendarMove::NextWeek,
        CalendarMove::NextMonth,
        CalendarMove::NextYear,
        CalendarMove::EndOfWeek,
    ] {
        assert!(!at_max.apply(action), "{action:?} should stop at max_date");
        assert_eq!(at_max.selected(), max_date());
        assert_eq!(at_max.shown(), YearMonth::max());
    }
    // December MAX_YEAR grid builds without overflow, and trailing MAX_YEAR+1 days
    // are marked out of range.
    let max_grid = at_max.grid();
    assert!(
        max_grid
            .weeks
            .iter()
            .flat_map(|w| w.days)
            .any(|day| day.date == max_date() && day.in_shown_month && day.in_range)
    );
    assert!(
        max_grid
            .weeks
            .iter()
            .flat_map(|w| w.days)
            .any(|day| day.date > max_date() && !day.in_shown_month && !day.in_range)
    );

    // Near maximum: NextWeek clamps cleanly to max_date.
    let mut near_max = CalendarState::new(d(MAX_YEAR, 12, 28));
    assert!(near_max.apply(CalendarMove::NextWeek));
    assert_eq!(near_max.selected(), max_date());

    // Out-of-range inputs clamp cleanly.
    assert!(!is_in_range(d(MIN_YEAR - 1, 12, 31)));
    assert!(!is_in_range(d(MAX_YEAR + 1, 1, 1)));
    assert_eq!(clamp_date(d(MIN_YEAR - 1, 12, 31)), min_date());
    assert_eq!(clamp_date(d(MAX_YEAR + 1, 1, 1)), max_date());
    let clamped = CalendarState::new(d(MAX_YEAR + 1, 6, 15));
    assert_eq!(clamped.today(), max_date());
    assert_eq!(clamped.selected(), max_date());
}

proptest! {
    #[test]
    fn every_row_is_seven_consecutive_days_sharing_one_iso_week(
        year in MIN_YEAR..=MAX_YEAR,
        month_num in 1u8..=12u8,
    ) {
        let month = Month::try_from(month_num).unwrap();
        let ym = YearMonth::new(year, month).unwrap();
        let grid = MonthGrid::for_month(ym, WeekRule::Iso);

        prop_assert_eq!(grid.weeks.len(), GRID_WEEKS);

        let mut shown_count = 0usize;
        let mut previous_date: Option<Date> = None;

        for week in &grid.weeks {
            prop_assert_eq!(week.days.len(), DAYS_PER_WEEK);
            prop_assert_eq!(week.days[0].date.weekday(), Weekday::Monday);
            prop_assert_eq!(week.days[6].date.weekday(), Weekday::Sunday);

            for day in &week.days {
                if let Some(prev) = previous_date {
                    prop_assert_eq!(prev.next_day(), Some(day.date));
                }
                previous_date = Some(day.date);

                let (iso_year, iso_week, _) = day.date.to_iso_week_date();
                prop_assert_eq!(
                    IsoWeek { year: iso_year, week: iso_week },
                    week.iso_week
                );

                let expected_in_month = day.date.year() == year && day.date.month() == month;
                prop_assert_eq!(day.in_shown_month, expected_in_month);
                if day.in_shown_month {
                    shown_count += 1;
                }
            }
        }

        prop_assert_eq!(shown_count, usize::from(ym.days_in_month()));
    }
}
