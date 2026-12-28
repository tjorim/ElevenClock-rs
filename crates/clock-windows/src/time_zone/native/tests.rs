//! Windows' own data, so only zones whose rules are settled, at past instants.
use super::*;
use time::format_description::well_known::Rfc3339;

fn at(value: &str) -> OffsetDateTime {
    OffsetDateTime::parse(value, &Rfc3339).unwrap()
}
/// Year, month, day, hour, minute and the offset in minutes.
fn civil(zone: &str, utc: &str) -> (i32, u8, u8, u8, u8, i32) {
    let then = rules(zone)
        .unwrap_or_else(|| panic!("{zone} is missing"))
        .at(at(utc))
        .unwrap();
    assert_eq!(then, at(utc), "the same instant");
    (
        then.year(),
        u8::from(then.month()),
        then.day(),
        then.hour(),
        then.minute(),
        then.offset().whole_seconds() / 60,
    )
}

#[test]
fn the_list_is_complete_named_and_in_windows_order() {
    let zones = list();
    assert!(zones.len() > 100, "{}", zones.len());
    let find = |key: &str| zones.iter().position(|zone| zone.key == key).unwrap();
    let india = &zones[find("India Standard Time")];
    assert_eq!(india.offset, 330);
    assert!(india.name.starts_with("(UTC+05:30) "), "{}", india.name);
    assert!(find("Eastern Standard Time") < find("UTC"));
    assert!(find("UTC") < find("India Standard Time"));
    assert!(find("India Standard Time") < find("Nepal Standard Time"));
    assert!(zones.iter().all(|zone| !zone.name.is_empty()));
}

#[test]
fn offsets_of_half_and_three_quarter_hours() {
    assert_eq!(
        civil("India Standard Time", "2025-12-31T20:00:00Z"),
        (2026, 1, 1, 1, 30, 330)
    );
    assert_eq!(
        civil("Nepal Standard Time", "2025-06-01T00:00:00Z"),
        (2025, 6, 1, 5, 45, 345)
    );
    assert_eq!(
        civil("UTC", "2025-06-01T12:34:00Z"),
        (2025, 6, 1, 12, 34, 0)
    );
}

#[test]
fn daylight_saving_follows_the_rules_of_the_instant_and_its_year() {
    let new_york = |utc| civil("Eastern Standard Time", utc);
    assert_eq!(new_york("2025-03-09T06:59:00Z"), (2025, 3, 9, 1, 59, -300));
    assert_eq!(new_york("2025-03-09T07:00:00Z"), (2025, 3, 9, 3, 0, -240));
    // Before 2007 the United States changed in April.
    assert_eq!(new_york("2006-03-20T12:00:00Z").5, -300);
    assert_eq!(new_york("2007-03-20T12:00:00Z").5, -240);
    // Europe changes on another date, and the south the other way round.
    assert_eq!(
        civil("W. Europe Standard Time", "2025-03-20T12:00:00Z").5,
        60
    );
    assert_eq!(
        civil("AUS Eastern Standard Time", "2025-01-15T12:00:00Z").5,
        660
    );
}

#[test]
fn an_unknown_zone_has_no_rules() {
    assert!(rules("No Such Standard Time").is_none());
    assert!(rules("").is_none());
}
