//! The day, month and AM/PM names of a Windows regional format. Read at the
//! start and when the format changes, never on a timer.
use crate::bindings::*;
use clock_core::{DateName, DateNames};
use windows_core::{PCWSTR, PWSTR};

/// `None` reads the user's regional format, with the user's own changes to it
/// (`LOCALE_NAME_USER_DEFAULT`); otherwise a locale name such as `pl-PL`.
/// `None` back if Windows does not give every name.
pub fn read(locale: Option<&str>) -> Option<DateNames> {
    let locale: Option<Vec<u16>> = locale.map(|name| name.encode_utf16().chain(Some(0)).collect());
    DateNames::from_source(|name| info(locale.as_deref(), lctype(name)))
}

fn info(locale: Option<&[u16]>, lctype: u32) -> Option<String> {
    // Windows allows 80 units for a day or month name.
    let mut buffer = [0u16; 128];
    let locale = locale.map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr()));
    // SAFETY: a NUL-terminated or null locale name, and a writable buffer of the
    // length given.
    let written = unsafe {
        GetLocaleInfoEx(
            locale,
            lctype,
            Some(PWSTR(buffer.as_mut_ptr())),
            buffer.len() as i32,
        )
    };
    // The count includes the terminator; zero is failure.
    let length = usize::try_from(written).ok()?.checked_sub(1)?;
    String::from_utf16(buffer.get(..length)?).ok()
}

/// Windows counts weekdays from Monday, as [`DateNames`] does.
fn lctype(name: DateName) -> u32 {
    const DAYS: [i32; 7] = [
        LOCALE_SDAYNAME1,
        LOCALE_SDAYNAME2,
        LOCALE_SDAYNAME3,
        LOCALE_SDAYNAME4,
        LOCALE_SDAYNAME5,
        LOCALE_SDAYNAME6,
        LOCALE_SDAYNAME7,
    ];
    const SHORT_DAYS: [i32; 7] = [
        LOCALE_SABBREVDAYNAME1,
        LOCALE_SABBREVDAYNAME2,
        LOCALE_SABBREVDAYNAME3,
        LOCALE_SABBREVDAYNAME4,
        LOCALE_SABBREVDAYNAME5,
        LOCALE_SABBREVDAYNAME6,
        LOCALE_SABBREVDAYNAME7,
    ];
    const SHORTEST_DAYS: [i32; 7] = [
        LOCALE_SSHORTESTDAYNAME1,
        LOCALE_SSHORTESTDAYNAME2,
        LOCALE_SSHORTESTDAYNAME3,
        LOCALE_SSHORTESTDAYNAME4,
        LOCALE_SSHORTESTDAYNAME5,
        LOCALE_SSHORTESTDAYNAME6,
        LOCALE_SSHORTESTDAYNAME7,
    ];
    const MONTHS: [i32; 12] = [
        LOCALE_SMONTHNAME1,
        LOCALE_SMONTHNAME2,
        LOCALE_SMONTHNAME3,
        LOCALE_SMONTHNAME4,
        LOCALE_SMONTHNAME5,
        LOCALE_SMONTHNAME6,
        LOCALE_SMONTHNAME7,
        LOCALE_SMONTHNAME8,
        LOCALE_SMONTHNAME9,
        LOCALE_SMONTHNAME10,
        LOCALE_SMONTHNAME11,
        LOCALE_SMONTHNAME12,
    ];
    const SHORT_MONTHS: [i32; 12] = [
        LOCALE_SABBREVMONTHNAME1,
        LOCALE_SABBREVMONTHNAME2,
        LOCALE_SABBREVMONTHNAME3,
        LOCALE_SABBREVMONTHNAME4,
        LOCALE_SABBREVMONTHNAME5,
        LOCALE_SABBREVMONTHNAME6,
        LOCALE_SABBREVMONTHNAME7,
        LOCALE_SABBREVMONTHNAME8,
        LOCALE_SABBREVMONTHNAME9,
        LOCALE_SABBREVMONTHNAME10,
        LOCALE_SABBREVMONTHNAME11,
        LOCALE_SABBREVMONTHNAME12,
    ];
    let day = |day: time::Weekday| usize::from(day.number_days_from_monday());
    let month = |month: time::Month| month as usize - 1;
    let value = match name {
        DateName::Weekday(d) => DAYS[day(d)],
        DateName::WeekdayShort(d) => SHORT_DAYS[day(d)],
        DateName::WeekdayShortest(d) => SHORTEST_DAYS[day(d)],
        DateName::Month(m) => MONTHS[month(m)],
        DateName::MonthShort(m) => SHORT_MONTHS[month(m)],
        DateName::MonthGenitive(m) => MONTHS[month(m)] | LOCALE_RETURN_GENITIVE_NAMES,
        DateName::MonthShortGenitive(m) => SHORT_MONTHS[month(m)] | LOCALE_RETURN_GENITIVE_NAMES,
        DateName::Am => LOCALE_S1159,
        DateName::Pm => LOCALE_S2359,
    };
    value as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::{Month, Weekday};

    fn names(locale: &str) -> DateNames {
        read(Some(locale)).unwrap_or_else(|| panic!("{locale} has no names"))
    }

    /// Windows' own data, so only what is unlikely to change.
    #[test]
    fn dutch_names_start_on_monday() {
        let nl = names("nl-NL");
        assert_eq!(nl.weekday(Weekday::Monday), "maandag");
        assert_eq!(nl.weekday(Weekday::Sunday), "zondag");
        assert_eq!(nl.weekday_shortest(Weekday::Monday), "ma");
        assert_eq!(nl.month(Month::March, false), "maart");
        assert_eq!(nl.month(Month::March, true), "maart");
    }

    #[test]
    fn polish_months_have_a_genitive_form() {
        let pl = names("pl-PL");
        assert_eq!(pl.month(Month::December, false), "grudzie\u{144}");
        assert_eq!(pl.month(Month::December, true), "grudnia");
        assert_eq!(pl.weekday(Weekday::Monday), "poniedzia\u{142}ek");
    }

    #[test]
    fn arabic_and_japanese_names_are_read_in_their_own_scripts() {
        for (locale, script) in [
            ("ar-SA", '\u{600}'..='\u{6ff}'),
            ("ja-JP", '\u{3000}'..='\u{9fff}'),
        ] {
            let names = names(locale);
            for name in [
                names.weekday(Weekday::Monday),
                names.weekday_short(Weekday::Monday),
                names.weekday_shortest(Weekday::Monday),
            ] {
                assert!(name.chars().any(|c| script.contains(&c)), "{locale} {name}");
            }
            assert!(!names.month(Month::January, false).is_ascii(), "{locale}");
        }
    }

    #[test]
    fn english_and_the_users_own_format_can_be_read() {
        let us = names("en-US");
        assert_eq!(us.weekday(Weekday::Monday), "Monday");
        assert_eq!(us.month(Month::May, false), "May");
        assert_eq!((us.am_pm(0), us.am_pm(12)), ("AM", "PM"));
        assert!(read(None).is_some());
        assert_eq!(read(Some("not a locale")), None);
    }
}
