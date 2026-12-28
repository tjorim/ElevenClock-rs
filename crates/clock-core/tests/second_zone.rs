//! Parts of a format that are written from a second zone's snapshot.
use clock_core::{
    Cadence, CompiledFormat, DateName, DateNames, FormatErrorKind, Preferences, PreferencesError,
    Times, design::SharedDesign, next_delay, template::ClockTemplate,
};
use std::time::Duration;
use time::{Month, OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

fn at(value: &str) -> OffsetDateTime {
    OffsetDateTime::parse(value, &Rfc3339).unwrap()
}
/// The instant of `local`, also read `minutes` east of UTC, as the platform
/// hands both over.
fn times(local: &str, minutes: i32) -> Times {
    let local = at(local);
    Times {
        local,
        second: Some(local.to_offset(UtcOffset::from_whole_seconds(minutes * 60).unwrap())),
    }
}
fn render(format: &str, now: impl Into<Times>) -> Vec<String> {
    CompiledFormat::parse(format)
        .unwrap()
        .render(now)
        .unwrap()
        .lines
}

#[test]
fn a_part_is_written_from_the_second_snapshot() {
    let now = times("2026-10-13T09:05:07+02:00", -240);
    assert_eq!(render("%H:%M / NYC %{%H:%M%}", now), ["09:05 / NYC 03:05"]);
    // Several parts, one over two lines, and every kind of token.
    assert_eq!(
        render("%{%S%} %S %{%-I %p\n%a%} %%{", now),
        ["07 07 3 AM", "Tue %{"]
    );
    assert_eq!(render("%{NYC%}", now), ["NYC"]);
}

#[test]
fn the_second_zone_can_be_on_another_date_year_and_iso_week() {
    // Already 2027 in India while it is Sunday of 2026 in UTC.
    let format = "%Y %d %b %G-W%V %a %j %{%Y %d %b %G-W%V %a %j%}";
    assert_eq!(
        render(format, times("2026-12-31T20:00:00Z", 330)),
        ["2026 31 Dec 2026-W53 Thu 365 2027 01 Jan 2026-W53 Fri 001"]
    );
    assert_eq!(
        render("%G-W%V / %{%G-W%V%}", times("2027-01-03T20:00:00Z", 330)),
        ["2026-W53 / 2027-W01"]
    );
}

#[test]
fn offsets_of_half_and_three_quarter_hours() {
    for (minutes, expected) in [(330, "17:30"), (345, "17:45"), (-570, "02:30")] {
        assert_eq!(
            render("%{%H:%M%}", times("2026-05-01T12:00:00Z", minutes)),
            [expected]
        );
    }
}

/// Amsterdam changes on 29 March and 25 October 2026, New York on 8 March and
/// 1 November; the platform passes the offsets of the instant.
#[test]
fn daylight_saving_in_either_zone_and_in_both_on_different_dates() {
    for (local, minutes, expected) in [
        // Only the second zone has changed.
        ("2026-03-08T07:59:00+01:00", -300, "07:59 / 01:59"),
        ("2026-03-08T08:00:00+01:00", -240, "08:00 / 03:00"),
        // Only local time has.
        ("2026-03-29T03:00:00+02:00", -240, "03:00 / 21:00"),
        // Both, one at a time, in the autumn.
        ("2026-10-25T02:00:00+01:00", -240, "02:00 / 21:00"),
        ("2026-11-01T07:00:00+01:00", -300, "07:00 / 01:00"),
    ] {
        assert_eq!(
            render("%H:%M / %{%H:%M%}", times(local, minutes)),
            [expected],
            "{local}"
        );
    }
}

#[test]
fn without_a_second_snapshot_no_time_is_shown() {
    let now = at("2026-10-13T09:05:07+02:00");
    assert_eq!(
        render("%H:%M NYC %{%H:%M %A %Y %%%}", now),
        ["09:05 NYC --:-- -- -- %"]
    );
}

#[test]
fn marks_that_do_not_pair_are_errors_at_the_mark() {
    use FormatErrorKind::*;
    for (format, kind, span) in [
        ("a %{%H", UnclosedPart, 2..4),
        ("%H%}", UnopenedPart, 2..4),
        ("%{%H%}%}", UnopenedPart, 6..8),
        ("%{a%{b%}%}", NestedPart, 3..5),
        ("x%{%}", EmptyPart, 1..5),
        ("a%{\n%}b", EmptyPart, 1..6),
        ("%-{%H%}", UnsupportedDirective, 0..3),
        // The marks write nothing, so they do not fill a line.
        ("%{\n%H%}", EmptyLine, 0..2),
    ] {
        let error = CompiledFormat::parse(format).unwrap_err();
        assert_eq!((error.kind, error.span), (kind, span), "{format:?}");
    }
}

#[test]
fn a_day_without_a_time_is_the_same_day_in_both_zones() {
    let format = CompiledFormat::parse("%H:%M %{%H:%M%}\n%d %b / NYC %{%d %b%}").unwrap();
    let date = time::Date::from_calendar_date(2026, Month::October, 13).unwrap();
    assert_eq!(format.render_day(date).lines, ["13 Oct / NYC 13 Oct"]);
}

#[test]
fn cadence_names_and_the_split_by_zone() {
    let format = CompiledFormat::parse("%H:%M %{%S%}").unwrap();
    assert_eq!(format.cadence(), Cadence::Second);
    assert!(format.uses_second_zone());
    assert!(!CompiledFormat::parse("%%{ %H").unwrap().uses_second_zone());

    let names = DateNames::from_source(|name| {
        Some(match name {
            DateName::Weekday(_) => "maandag".into(),
            _ => "x".into(),
        })
    })
    .unwrap();
    let format = CompiledFormat::parse("%A %{%A%}")
        .unwrap()
        .with_names(names.into());
    let now = at("2026-10-13T09:05:07+02:00");
    assert_eq!(
        format.render_by_zone(now).unwrap(),
        [["maandag ".to_owned(), "maandag".to_owned()]]
    );
}

#[test]
fn the_next_wake_is_the_first_boundary_of_either_zone() {
    // Windows zones are whole minutes apart, so the boundaries coincide.
    let now = times("2026-05-01T12:00:40+02:00", 345);
    assert_eq!(next_delay(now, Cadence::Minute), Duration::from_secs(20));
    // Were they not, the second zone's would count too.
    let local = at("2026-05-01T12:00:40+02:00");
    let odd = local.to_offset(UtcOffset::from_whole_seconds(10).unwrap());
    let now = Times {
        local,
        second: Some(odd),
    };
    assert_eq!(next_delay(now, Cadence::Minute), Duration::from_secs(10));
}

#[test]
fn a_share_link_carries_the_part_and_no_zone() {
    let format = "%H:%M / NYC %{%H:%M%}";
    let template = ClockTemplate::new(format, 11).unwrap();
    for link in [template.app_link(), template.share_link()] {
        assert_eq!(ClockTemplate::from_link(&link).unwrap().format(), format);
        assert_eq!(
            SharedDesign::from_link(&link).unwrap().share_link(),
            template.share_link()
        );
    }
    assert!(ClockTemplate::new("%{%H", 11).is_err());
}

#[test]
fn a_saved_zone_is_a_plain_key_name_and_in_use_only_while_shown() {
    let with = |zone: &str, format: &str, tooltip: &str| {
        Preferences {
            format: format.into(),
            tooltip_format: tooltip.into(),
            second_zone: Some(zone.into()),
            ..Preferences::default()
        }
        .validate()
    };
    for zone in ["", "a\nb", &"z".repeat(128)] {
        assert_eq!(
            with(zone, "%H", "%A"),
            Err(PreferencesError::InvalidSecondZone)
        );
    }
    let zone = "India Standard Time";
    for (format, tooltip, used) in [
        ("%H", "%A", false),
        ("%{%H%}", "%A", true),
        ("%H", "%{%A%}", true),
    ] {
        let preferences = with(zone, format, tooltip).unwrap();
        assert_eq!(preferences.second_zone(), Some(zone));
        assert_eq!(preferences.zone_in_use(), used.then_some(zone), "{format}");
    }
}
