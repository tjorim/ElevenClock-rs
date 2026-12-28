//! Day, month and AM/PM names from outside: where they are written, the genitive
//! rule, and what is made of names that could break a line.
use clock_core::{
    CompiledFormat, DateName, DateNames, Names, Preferences, names::MAX_NAME_SCALARS,
};
use time::{Month, OffsetDateTime, Weekday, format_description::well_known::Rfc3339};

/// Monday 28 December 2026, in the afternoon.
fn monday() -> OffsetDateTime {
    OffsetDateTime::parse("2026-12-28T14:05:09+01:00", &Rfc3339).unwrap()
}

/// Every name says what it is, such as `Month:December`.
fn tagged(which: DateName) -> Option<String> {
    Some(match which {
        DateName::Weekday(day) => format!("W:{day}"),
        DateName::WeekdayShort(day) => format!("w:{day}"),
        DateName::WeekdayShortest(day) => format!("s:{day}"),
        DateName::Month(month) => format!("M:{month}"),
        DateName::MonthShort(month) => format!("m:{month}"),
        DateName::MonthGenitive(month) => format!("G:{month}"),
        DateName::MonthShortGenitive(month) => format!("g:{month}"),
        DateName::Am => "fm".into(),
        DateName::Pm => "em".into(),
    })
}

fn names(source: impl FnMut(DateName) -> Option<String>) -> Names {
    DateNames::from_source(source).unwrap().into()
}

fn lines(format: &str, names: &Names) -> Vec<String> {
    CompiledFormat::parse(format)
        .unwrap()
        .with_names(names.clone())
        .render(monday())
        .unwrap()
        .lines
}

#[test]
fn english_is_the_default() {
    let format = "%A %a %B %b %p";
    let plain = lines(format, &Names::default());
    assert_eq!(plain, ["Monday Mon December Dec PM"]);
    assert_eq!(
        CompiledFormat::parse(format)
            .unwrap()
            .render(monday())
            .unwrap()
            .lines,
        plain
    );
    let english = DateNames::ENGLISH;
    assert_eq!(english.weekday_shortest(Weekday::Wednesday), "We");
    assert_eq!(english.month(Month::May, true), "May");
    assert_eq!((english.am_pm(11), english.am_pm(12)), ("AM", "PM"));
}

#[test]
fn every_name_directive_writes_the_given_names() {
    let names = names(tagged);
    assert_eq!(
        lines("%A|%a|%B|%b|%p|%%A", &names),
        ["W:Monday|w:Monday|M:December|m:December|em|%A"]
    );
    assert_eq!(names.weekday_shortest(Weekday::Sunday), "s:Sunday");
    // Numbers stay numbers.
    assert_eq!(lines("%u %m %d", &names), ["1 12 28"]);
}

#[test]
fn a_month_takes_the_genitive_form_beside_a_day_number_on_its_line() {
    let names = names(tagged);
    for (format, expected) in [
        ("%B", vec!["M:December"]),
        ("%B %Y", vec!["M:December 2026"]),
        ("%d %B", vec!["28 G:December"]),
        ("%B %-d", vec!["G:December 28"]),
        ("%d.%b", vec!["28.g:December"]),
        ("%A %d %Y, %b", vec!["W:Monday 28 2026, g:December"]),
        // A day of the year is no day number beside a month.
        ("%j %B", vec!["362 M:December"]),
        ("%%d %B", vec!["%d M:December"]),
        // Each line on its own.
        ("%d\n%B", vec!["28", "M:December"]),
        (
            "%B\n%d %b\r\n%B",
            vec!["M:December", "28 g:December", "M:December"],
        ),
    ] {
        assert_eq!(lines(format, &names), expected, "{format:?}");
    }
}

#[test]
fn a_picked_day_uses_the_same_names_and_rule() {
    let format = CompiledFormat::parse("%H:%M %p\n%A %d %B\n%B %Y")
        .unwrap()
        .with_names(names(tagged));
    assert_eq!(
        format.render_day(monday().date()).lines,
        ["W:Monday 28 G:December", "M:December 2026"]
    );
}

#[test]
fn a_region_without_am_and_pm_shows_the_english_ones() {
    let names_with = |pm: &'static str| {
        names(move |which| match which {
            DateName::Am => Some(String::new()),
            DateName::Pm => Some(pm.into()),
            other => tagged(other),
        })
    };
    assert_eq!(lines("%I:%M %p", &names_with("")), ["02:05 PM"]);
    // One of the two still tells them apart, so it is taken as it is.
    let one = names_with("em");
    assert_eq!((one.am_pm(0), one.am_pm(12)), ("", "em"));
}

#[test]
fn names_cannot_break_or_reorder_a_line() {
    let names = names(|which| match which {
        DateName::Weekday(_) => Some(" Mon\nda\r\ty\u{0}\u{2028}\u{2029}\u{202e}\u{2067} ".into()),
        // A right-to-left mark is part of how some languages write a name.
        DateName::Am | DateName::Pm => Some("\u{200f}\u{635}".into()),
        other => tagged(other),
    });
    assert_eq!(lines("%A", &names), ["Monday"]);
    assert_eq!(lines("%p", &names), ["\u{200f}\u{635}"]);
}

#[test]
fn an_unusable_set_of_names_is_refused_as_a_whole() {
    let with = |bad: DateName, value: Option<String>| {
        DateNames::from_source(|which| {
            if which == bad {
                value.clone()
            } else {
                tagged(which)
            }
        })
    };
    let day = DateName::WeekdayShortest(Weekday::Friday);
    assert!(with(day, None).is_none());
    assert!(with(day, Some(String::new())).is_none());
    assert!(with(day, Some("\n \u{202e}".into())).is_none());
    assert!(with(day, Some("x".repeat(MAX_NAME_SCALARS + 1))).is_none());
    assert!(with(day, Some("x".repeat(MAX_NAME_SCALARS))).is_some());
    assert!(with(DateName::Am, None).is_none());
    assert!(with(DateName::MonthGenitive(Month::June), Some(String::new())).is_none());
}

#[test]
fn long_names_keep_the_output_bound() {
    let names = names(|_| Some("x".repeat(MAX_NAME_SCALARS)));
    let six = CompiledFormat::parse(&"%A".repeat(6))
        .unwrap()
        .with_names(names.clone());
    assert_eq!(six.render(monday()).unwrap().lines[0].len(), 6 * 79);
    let seven = CompiledFormat::parse(&"%A".repeat(7))
        .unwrap()
        .with_names(names);
    assert!(seven.render(monday()).is_err(), "over the taskbar's bound");
    // A picked day has no such bound.
    assert_eq!(seven.render_day(monday().date()).lines[0].len(), 7 * 79);
}

#[test]
fn other_names_make_another_format_and_other_preferences() {
    let format = CompiledFormat::parse("%A").unwrap();
    let other = format.clone().with_names(names(tagged));
    assert_ne!(format, other);
    assert_eq!(other, format.clone().with_names(names(tagged)));
    assert_eq!(format, other.clone().with_names(Names::default()));

    let preferences = Preferences::default().validate().unwrap();
    assert!(!preferences.windows_date_names());
    let named = preferences.clone().with_names(names(tagged));
    assert_ne!(preferences, named);
    assert_eq!(preferences.draft(), named.draft(), "names are not saved");
}

#[test]
fn the_tooltip_writes_the_clocks_names_and_can_be_turned_off() {
    let preferences = Preferences::default().validate().unwrap();
    let text = |preferences: &clock_core::ValidatedPreferences| {
        preferences
            .tooltip()
            .map(|format| format.render(monday()).unwrap().lines)
    };
    let english = text(&preferences).unwrap();
    assert!(english[0].starts_with("Monday "), "{english:?}");
    let named = preferences.with_names(names(tagged));
    assert_eq!(*named.tooltip().unwrap().names(), names(tagged));
    assert_ne!(text(&named).unwrap(), english);

    let off = Preferences {
        tooltip: false,
        ..Preferences::default()
    };
    assert_eq!(text(&off.validate().unwrap()), None);
    // Checked while off too, so that turning it on cannot fail.
    let broken = Preferences {
        tooltip: false,
        tooltip_format: "%Q".into(),
        ..Preferences::default()
    };
    assert!(matches!(
        broken.validate(),
        Err(clock_core::PreferencesError::TooltipFormat(_))
    ));
}

#[test]
fn a_format_says_whether_it_writes_names() {
    let writes = |format: &str| CompiledFormat::parse(format).unwrap().writes_names();
    for format in ["%a", "%A", "%b", "%B", "%p", "%H:%M\n%-d %b"] {
        assert!(writes(format), "{format}");
    }
    for format in ["%H:%M", "%d/%m/%Y", "%%a %%B", "Week %V.%u"] {
        assert!(!writes(format), "{format}");
    }
}
