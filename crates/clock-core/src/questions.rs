//! A clock put together from a few questions, for people who do not know the format
//! codes. The answers make a format, and a format that they could have made gives them
//! back. Any other format is the user's own, and no answers are made up for it.

/// How the clock shows the time.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TimeStyle {
    Hidden,
    /// 09:05 and 21:05
    #[default]
    Hours24,
    /// 9:05 AM and 9:05 PM
    Hours12,
}

/// How the clock shows the day of the week.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WeekdayStyle {
    #[default]
    Hidden,
    Short,
    Full,
}

/// How the clock shows the date.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DateStyle {
    Hidden,
    /// 13/10/2026
    #[default]
    DayFirst,
    /// 10/13/2026
    MonthFirst,
    /// 2026-10-13
    YearFirst,
    /// 13 Oct 2026
    Named,
}

/// How the clock shows the week.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WeekStyle {
    #[default]
    Hidden,
    /// W42
    Number,
    /// 2642.2: year, week and day
    IsoDate,
}

/// The answers. The default is a plain time and date, as Windows shows them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Answers {
    pub time: TimeStyle,
    /// Only means something with a time.
    pub seconds: bool,
    pub weekday: WeekdayStyle,
    pub date: DateStyle,
    pub week: WeekStyle,
}

impl TimeStyle {
    pub const ALL: [Self; 3] = [Self::Hours24, Self::Hours12, Self::Hidden];
}
impl WeekdayStyle {
    pub const ALL: [Self; 3] = [Self::Hidden, Self::Short, Self::Full];
    const fn code(self) -> &'static str {
        match self {
            Self::Hidden => "",
            Self::Short => "%a",
            Self::Full => "%A",
        }
    }
}
impl DateStyle {
    pub const ALL: [Self; 5] = [
        Self::DayFirst,
        Self::MonthFirst,
        Self::YearFirst,
        Self::Named,
        Self::Hidden,
    ];
    const fn code(self) -> &'static str {
        match self {
            Self::Hidden => "",
            Self::DayFirst => "%d/%m/%Y",
            Self::MonthFirst => "%m/%d/%Y",
            Self::YearFirst => "%Y-%m-%d",
            Self::Named => "%-d %b %Y",
        }
    }
}
impl WeekStyle {
    pub const ALL: [Self; 3] = [Self::Hidden, Self::Number, Self::IsoDate];
    const fn code(self) -> &'static str {
        match self {
            Self::Hidden => "",
            Self::Number => "W%V",
            Self::IsoDate => "%g%V.%u",
        }
    }
}

fn join(parts: [&str; 2]) -> String {
    let shown: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    shown.join(" ")
}

impl Answers {
    /// The format, on one or two lines because a taskbar has room for two; `None` when
    /// everything is hidden.
    pub fn format(self) -> Option<String> {
        let time = match (self.time, self.seconds) {
            (TimeStyle::Hidden, _) => "",
            (TimeStyle::Hours24, false) => "%H:%M",
            (TimeStyle::Hours24, true) => "%H:%M:%S",
            (TimeStyle::Hours12, false) => "%-I:%M %p",
            (TimeStyle::Hours12, true) => "%-I:%M:%S %p",
        };
        let (weekday, date, week) = (self.weekday.code(), self.date.code(), self.week.code());
        // The week goes on the shorter line: that of the time, or without a date that of
        // the weekday.
        let lines = if date.is_empty() {
            [time.to_owned(), join([weekday, week])]
        } else if time.is_empty() {
            [join([weekday, date]), week.to_owned()]
        } else {
            [join([time, week]), join([weekday, date])]
        };
        let shown: Vec<String> = lines.into_iter().filter(|line| !line.is_empty()).collect();
        (!shown.is_empty()).then(|| shown.join("\n"))
    }

    /// The answers that make exactly this format, if there are any.
    pub fn of(format: &str) -> Option<Self> {
        Self::all().find(|answers| answers.format().as_deref() == Some(format))
    }

    /// Every set of answers that means something else than the others.
    fn all() -> impl Iterator<Item = Self> {
        TimeStyle::ALL.into_iter().flat_map(|time| {
            [false, true]
                .into_iter()
                .filter(move |seconds| time != TimeStyle::Hidden || !seconds)
                .flat_map(move |seconds| {
                    WeekdayStyle::ALL.into_iter().flat_map(move |weekday| {
                        DateStyle::ALL.into_iter().flat_map(move |date| {
                            WeekStyle::ALL.into_iter().map(move |week| Self {
                                time,
                                seconds,
                                weekday,
                                date,
                                week,
                            })
                        })
                    })
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{CompiledFormat, PRESETS};
    use time::{Date, Month};

    fn shown(answers: Answers) -> Vec<String> {
        let format = CompiledFormat::parse(&answers.format().unwrap()).unwrap();
        let day = Date::from_calendar_date(2026, Month::October, 13).unwrap();
        let now = day.with_hms(21, 5, 7).unwrap().assume_utc();
        format.render(now).unwrap().lines
    }

    #[test]
    fn every_answer_makes_a_format_that_gives_it_back() {
        let mut seen = std::collections::HashSet::new();
        for answers in Answers::all() {
            let Some(format) = answers.format() else {
                assert!(answers.time == TimeStyle::Hidden && answers.date == DateStyle::Hidden);
                continue;
            };
            CompiledFormat::parse(&format).unwrap();
            assert!(format.lines().count() <= 2, "{format}");
            assert_eq!(Answers::of(&format), Some(answers), "{format}");
            assert!(seen.insert(format));
        }
        assert_eq!(seen.len(), 5 * 3 * 5 * 3 - 1);
    }

    #[test]
    fn the_week_goes_where_there_is_room() {
        let plain = Answers::default();
        assert_eq!(shown(plain), ["21:05", "13/10/2026"]);
        let full = Answers {
            time: TimeStyle::Hours12,
            seconds: true,
            weekday: WeekdayStyle::Short,
            date: DateStyle::Named,
            week: WeekStyle::Number,
        };
        assert_eq!(shown(full), ["9:05:07 PM W42", "Tue 13 Oct 2026"]);
        let no_date = Answers {
            date: DateStyle::Hidden,
            ..full
        };
        assert_eq!(shown(no_date), ["9:05:07 PM", "Tue W42"]);
        let no_time = Answers {
            time: TimeStyle::Hidden,
            seconds: false,
            ..full
        };
        assert_eq!(shown(no_time), ["Tue 13 Oct 2026", "W42"]);
    }

    #[test]
    fn a_format_of_ones_own_has_no_answers() {
        for own in ["", "%H.%M", "%H:%M / NYC %{%H:%M%}", "%d/%m/%Y\n%H:%M"] {
            assert_eq!(Answers::of(own), None, "{own}");
        }
        // The presets that fit the questions can be changed with them.
        let known = PRESETS.map(|preset| Answers::of(preset.format).is_some());
        assert_eq!(known, [true, false, true, false]);
    }
}
