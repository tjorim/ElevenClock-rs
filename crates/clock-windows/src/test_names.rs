//! Names to test with, so that no test depends on the machine's region.
use clock_core::{DateName, DateNames, Names};
use time::{Month, Weekday};

pub(crate) fn dutch() -> Names {
    let weekdays = [
        "maandag",
        "dinsdag",
        "woensdag",
        "donderdag",
        "vrijdag",
        "zaterdag",
        "zondag",
    ];
    let months = [
        "januari",
        "februari",
        "maart",
        "april",
        "mei",
        "juni",
        "juli",
        "augustus",
        "september",
        "oktober",
        "november",
        "december",
    ];
    let day = |day: Weekday, letters: usize| {
        weekdays[usize::from(day.number_days_from_monday())][..letters].to_owned()
    };
    let month = |month: Month| months[usize::from(u8::from(month)) - 1];
    DateNames::from_source(|name| {
        Some(match name {
            DateName::Weekday(at) => weekdays[usize::from(at.number_days_from_monday())].into(),
            DateName::WeekdayShort(at) | DateName::WeekdayShortest(at) => day(at, 2),
            DateName::Month(at) | DateName::MonthGenitive(at) => month(at).into(),
            DateName::MonthShort(at) | DateName::MonthShortGenitive(at) => month(at)[..3].into(),
            DateName::Am => "vm".into(),
            DateName::Pm => "nm".into(),
        })
    })
    .expect("every name is given")
    .into()
}
