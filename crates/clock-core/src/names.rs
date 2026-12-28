//! The day, month and AM/PM names a format writes. English is built in; other
//! names are read by the platform layer and passed in as a value.
use std::{borrow::Cow, ops::Deref, sync::Arc};
use time::{Month, Weekday};

/// Longest name taken from outside, in characters: what Windows allows.
pub const MAX_NAME_SCALARS: usize = 79;

/// One name of a [`DateNames`], as [`DateNames::from_source`] asks for it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DateName {
    Weekday(Weekday),
    WeekdayShort(Weekday),
    /// For where there is room for about two letters.
    WeekdayShortest(Weekday),
    Month(Month),
    MonthShort(Month),
    /// The form beside a day number.
    MonthGenitive(Month),
    MonthShortGenitive(Month),
    Am,
    Pm,
}

type Name = Cow<'static, str>;

/// A full set of names. Weekdays start at Monday.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct DateNames {
    weekdays: [Name; 7],
    weekdays_short: [Name; 7],
    weekdays_shortest: [Name; 7],
    months: [Name; 12],
    months_short: [Name; 12],
    months_genitive: [Name; 12],
    months_short_genitive: [Name; 12],
    am: Name,
    pm: Name,
}

macro_rules! names {
    ($($name:literal),+) => {
        [$(Cow::Borrowed($name)),+]
    };
}

const WEEKDAYS: [Name; 7] = names!(
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday"
);
const WEEKDAYS_SHORT: [Name; 7] = names!("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun");
const WEEKDAYS_SHORTEST: [Name; 7] = names!("Mo", "Tu", "We", "Th", "Fr", "Sa", "Su");
const MONTHS: [Name; 12] = names!(
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December"
);
const MONTHS_SHORT: [Name; 12] = names!(
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"
);

static ENGLISH: DateNames = DateNames::ENGLISH;

impl DateNames {
    pub const ENGLISH: Self = Self {
        weekdays: WEEKDAYS,
        weekdays_short: WEEKDAYS_SHORT,
        weekdays_shortest: WEEKDAYS_SHORTEST,
        months: MONTHS,
        months_short: MONTHS_SHORT,
        months_genitive: MONTHS,
        months_short_genitive: MONTHS_SHORT,
        am: Cow::Borrowed("AM"),
        pm: Cow::Borrowed("PM"),
    };

    /// Names from outside, which are not trusted: control, line-break and
    /// text-direction override characters are dropped. `None` if a name is
    /// missing or longer than [`MAX_NAME_SCALARS`], or if a day or month name
    /// is empty. Many regions have neither AM nor PM; those are then English, as
    /// a 12-hour clock says nothing without them.
    pub fn from_source(mut source: impl FnMut(DateName) -> Option<String>) -> Option<Self> {
        let mut read = |which: DateName| {
            let raw = source(which)?;
            if raw.chars().count() > MAX_NAME_SCALARS {
                return None;
            }
            let clean: String = raw.chars().filter(|c| is_name_char(*c)).collect();
            let clean = clean.trim();
            (!clean.is_empty() || matches!(which, DateName::Am | DateName::Pm))
                .then(|| Cow::Owned(clean.to_owned()))
        };
        let mut names = Self::ENGLISH;
        for (index, day) in weekdays().enumerate() {
            names.weekdays[index] = read(DateName::Weekday(day))?;
            names.weekdays_short[index] = read(DateName::WeekdayShort(day))?;
            names.weekdays_shortest[index] = read(DateName::WeekdayShortest(day))?;
        }
        let mut month = Month::January;
        for index in 0..12 {
            names.months[index] = read(DateName::Month(month))?;
            names.months_short[index] = read(DateName::MonthShort(month))?;
            names.months_genitive[index] = read(DateName::MonthGenitive(month))?;
            names.months_short_genitive[index] = read(DateName::MonthShortGenitive(month))?;
            month = month.next();
        }
        let (am, pm) = (read(DateName::Am)?, read(DateName::Pm)?);
        if !(am.is_empty() && pm.is_empty()) {
            (names.am, names.pm) = (am, pm);
        }
        Some(names)
    }

    pub fn weekday(&self, day: Weekday) -> &str {
        &self.weekdays[weekday_index(day)]
    }
    pub fn weekday_short(&self, day: Weekday) -> &str {
        &self.weekdays_short[weekday_index(day)]
    }
    pub fn weekday_shortest(&self, day: Weekday) -> &str {
        &self.weekdays_shortest[weekday_index(day)]
    }
    /// `genitive` is the form beside a day number.
    pub fn month(&self, month: Month, genitive: bool) -> &str {
        let names = if genitive {
            &self.months_genitive
        } else {
            &self.months
        };
        &names[month as usize - 1]
    }
    pub fn month_short(&self, month: Month, genitive: bool) -> &str {
        let names = if genitive {
            &self.months_short_genitive
        } else {
            &self.months_short
        };
        &names[month as usize - 1]
    }
    /// The text for before noon or after it, by the hour 0 to 23.
    pub fn am_pm(&self, hour: u8) -> &str {
        if hour < 12 { &self.am } else { &self.pm }
    }
}

/// Line and paragraph separators break a line without being control characters,
/// and embeddings, overrides and isolates can reorder the rest of it.
fn is_name_char(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn weekday_index(day: Weekday) -> usize {
    usize::from(day.number_days_from_monday())
}

fn weekdays() -> impl Iterator<Item = Weekday> {
    std::iter::successors(Some(Weekday::Monday), |day| Some(day.next())).take(7)
}

/// The names in use, cheap to copy around and to compare. The default is
/// English and allocates nothing.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct Names(Option<Arc<DateNames>>);

impl Deref for Names {
    type Target = DateNames;
    fn deref(&self) -> &DateNames {
        self.0.as_deref().unwrap_or(&ENGLISH)
    }
}

impl From<DateNames> for Names {
    fn from(names: DateNames) -> Self {
        Self(Some(Arc::new(names)))
    }
}
