//! What each calendar view shows, shared with the website's preview.
//!
//! `tests/fixtures/calendar-vectors.json` is made by this test from the real
//! [`CalendarState`] and read by `scripts/calendar-dates.test.mjs`, so that the
//! app and `site/src/scripts/calendar-dates.js` cannot drift apart. After a
//! deliberate change, write it anew and fix the website until both pass:
//!
//! ```sh
//! UPDATE_CALENDAR_VECTORS=1 cargo test -p clock-core --test calendar_vectors --locked
//! ```
//!
//! A grid is its month, the first day of its first row, the ISO week number of
//! each row and, per row, one character for each day: `.` of the current month,
//! `d` dimmed, a space where the day is left blank, and `x` for a day past the
//! supported range, which is shown but cannot be chosen.
use clock_core::{
    CalendarView,
    calendar::{CalendarMove, CalendarState, YearMonth},
};
use serde_json::{Value, json};
use time::{Date, Month};

const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/calendar-vectors.json"
);

const VIEWS: [(&str, CalendarView); 4] = [
    ("month", CalendarView::Month),
    ("continuous", CalendarView::Continuous),
    ("stacked", CalendarView::Stacked),
    ("side_by_side", CalendarView::SideBySide),
];

/// The day a calendar is opened on.
const DAYS: [&str; 11] = [
    // Year boundaries, around the 53 weeks of ISO 2026 and 2020.
    "2026-12-27",
    "2027-01-01",
    "2025-12-29",
    "2021-01-03",
    // A leap day, and a February of four rows.
    "2024-02-29",
    "2027-02-10",
    // A month of six rows.
    "2026-08-15",
    // The first and last supported months.
    "1900-01-01",
    "1900-01-31",
    "9998-12-01",
    "9998-12-31",
];

/// Sequences of steps: a view, the day it starts on and what is done there.
const WALKS: [(&str, &str, &[&str]); 12] = [
    // Side by side, the months move only as far as the selection needs.
    (
        "side_by_side",
        "2026-12-27",
        &[
            "select 2027-01-31",
            "next-day",
            "prev-day",
            "select 2026-12-03",
            "prev-week",
            "next-month",
            "today",
            "next-year",
            "today",
            "view month",
            "view side_by_side",
        ],
    ),
    // A day of the month is kept as far as the next month has it.
    (
        "month",
        "2027-01-31",
        &[
            "next-month",
            "next-month",
            "prev-year",
            "start-of-week",
            "end-of-week",
            "next-week",
            "today",
        ],
    ),
    (
        "month",
        "2024-02-29",
        &["next-year", "prev-year", "next-day", "prev-day"],
    ),
    (
        "stacked",
        "2026-12-27",
        &[
            "prev-week",
            "select 2027-01-03",
            "prev-day",
            "prev-day",
            "today",
        ],
    ),
    // Browsing leaves the selected day, and keys go on from the month on screen.
    (
        "month",
        "2026-12-31",
        &[
            "browse 1",
            "browse 1",
            "next-day",
            "browse -2",
            "today is 2027-01-01",
            "next-week",
            "browse 1",
            "today",
            "browse 3",
            "view side_by_side",
            "view month",
            "select 2027-01-01",
            "browse -1",
            "today is 2027-01-02",
            "prev-month",
        ],
    ),
    (
        "side_by_side",
        "2026-12-27",
        &[
            "browse 1",
            "browse 1",
            "prev-day",
            "browse -1",
            "browse -4",
            "end-of-week",
            "browse 2",
            "view stacked",
            "browse 1",
            "today",
        ],
    ),
    (
        "continuous",
        "2026-12-27",
        &[
            "browse 1",
            "browse -1",
            "browse -1",
            "start-of-week",
            "browse 2",
            "next-year",
        ],
    ),
    (
        "month",
        "1900-01-15",
        &["browse -1", "browse 2", "browse -5"],
    ),
    (
        "side_by_side",
        "9998-12-31",
        &["browse 1", "browse -3", "browse 9"],
    ),
    // Nothing moves past the ends of the range.
    (
        "continuous",
        "1900-01-01",
        &[
            "prev-day",
            "prev-month",
            "prev-year",
            "start-of-week",
            "next-month",
        ],
    ),
    (
        "side_by_side",
        "1900-01-01",
        &["prev-month", "next-month", "prev-month", "prev-week"],
    ),
    (
        "side_by_side",
        "9998-12-31",
        &[
            "next-day",
            "next-month",
            "next-year",
            "end-of-week",
            "prev-month",
            "prev-year",
        ],
    ),
];

fn date(text: &str) -> Date {
    let mut parts = text.split('-').map(|part| part.parse::<u16>().unwrap());
    let year = i32::from(parts.next().unwrap());
    let month = Month::try_from(parts.next().unwrap() as u8).unwrap();
    Date::from_calendar_date(year, month, parts.next().unwrap() as u8).unwrap()
}

fn month_text(month: YearMonth) -> String {
    format!("{}-{:02}", month.year(), u8::from(month.month()))
}

fn view(name: &str) -> CalendarView {
    VIEWS.iter().find(|(known, _)| *known == name).unwrap().1
}

fn step(state: &mut CalendarState, step: &str) {
    if let Some(day) = step.strip_prefix("select ") {
        state.select(date(day));
        return;
    }
    if let Some(name) = step.strip_prefix("view ") {
        state.set_view(view(name));
        return;
    }
    if let Some(months) = step.strip_prefix("browse ") {
        state.browse(months.parse().unwrap());
        return;
    }
    if let Some(day) = step.strip_prefix("today is ") {
        state.follow_today(date(day));
        return;
    }
    state.apply(match step {
        "prev-day" => CalendarMove::PrevDay,
        "next-day" => CalendarMove::NextDay,
        "prev-week" => CalendarMove::PrevWeek,
        "next-week" => CalendarMove::NextWeek,
        "start-of-week" => CalendarMove::StartOfWeek,
        "end-of-week" => CalendarMove::EndOfWeek,
        "prev-month" => CalendarMove::PrevMonth,
        "next-month" => CalendarMove::NextMonth,
        "prev-year" => CalendarMove::PrevYear,
        "next-year" => CalendarMove::NextYear,
        "today" => CalendarMove::Today,
        other => panic!("unknown step {other}"),
    });
}

/// Everything on screen.
fn screen(state: &CalendarState) -> Value {
    let grids: Vec<Value> = (0..state.grids())
        .map(|slot| {
            let grid = state.grid_at(slot).unwrap();
            let weeks: Vec<u8> = grid.weeks().iter().map(|week| week.iso_week.week).collect();
            let days: Vec<String> = grid
                .weeks()
                .iter()
                .map(|week| {
                    week.days
                        .iter()
                        .map(|day| match () {
                            () if !state.shows(day) => ' ',
                            () if !day.in_range => 'x',
                            () if state.is_dimmed(day) => 'd',
                            () => '.',
                        })
                        .collect()
                })
                .collect();
            json!({
                "month": month_text(grid.month),
                "start": grid.weeks()[0].days[0].date.to_string(),
                "weeks": weeks,
                "days": days,
            })
        })
        .collect();
    let mut screen = json!({ "selected": state.selected().to_string(), "grids": grids });
    // The keyboard is on another day after browsing.
    if state.cursor() != state.selected() {
        screen["cursor"] = json!(state.cursor().to_string());
    }
    // The months named in the continuous view's strip: month, first row, rows.
    if state.view() == CalendarView::Continuous {
        screen["spans"] = state
            .grid_at(0)
            .unwrap()
            .month_spans()
            .map(|span| json!([month_text(span.month), span.row, span.rows]))
            .collect();
    }
    screen
}

fn open(view_name: &str, today: &str) -> CalendarState {
    let mut state = CalendarState::new(date(today));
    state.set_view(view(view_name));
    state
}

/// One case a line, so that a change can be read.
fn vectors() -> String {
    let lines = |cases: Vec<Value>| {
        cases
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join(",\n")
    };
    let opened = VIEWS
        .iter()
        .flat_map(|(name, _)| {
            DAYS.iter().map(
                move |today| json!({ "view": name, "today": today, "shows": screen(&open(name, today)) }),
            )
        })
        .collect();
    let walks = WALKS
        .iter()
        .map(|(name, today, steps)| {
            let mut state = open(name, today);
            let steps: Vec<Value> = steps
                .iter()
                .map(|action| {
                    step(&mut state, action);
                    json!({ "do": action, "shows": screen(&state) })
                })
                .collect();
            json!({ "view": name, "today": today, "steps": steps })
        })
        .collect();
    format!(
        "{{\n\"opened\": [\n{}\n],\n\"walks\": [\n{}\n]\n}}\n",
        lines(opened),
        lines(walks)
    )
}

#[test]
fn the_website_is_tested_against_what_the_calendar_shows() {
    let expected = vectors();
    if std::env::var_os("UPDATE_CALENDAR_VECTORS").is_some() {
        std::fs::write(PATH, &expected).unwrap();
    }
    // A checkout on Windows may have changed the line ends.
    let written = std::fs::read_to_string(PATH).unwrap().replace("\r\n", "\n");
    assert!(
        written == expected,
        "{PATH} is out of date: write it anew with UPDATE_CALENDAR_VECTORS=1, \
         then make the website's tests pass"
    );
}
