//! Convert civil fields supplied by the platform into time snapshots.

use time::{Date, Month, OffsetDateTime, Time, UtcOffset};

/// Calendar and wall-clock fields, without an offset or time-zone rules.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Civil {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Civil {
    /// Interpret these civil fields as UTC.
    pub fn as_utc(self) -> Option<OffsetDateTime> {
        let date = Date::from_calendar_date(
            self.year,
            Month::try_from(u8::try_from(self.month).ok()?).ok()?,
            u8::try_from(self.day).ok()?,
        )
        .ok()?;
        let time = Time::from_hms(
            u8::try_from(self.hour).ok()?,
            u8::try_from(self.minute).ok()?,
            u8::try_from(self.second.min(59)).ok()?,
        )
        .ok()?;
        Some(date.with_time(time).assume_utc())
    }
}

/// The instant `at` with the offset of the zone that reads `civil` there.
/// The platform supplies the civil fields after applying the zone's rules.
pub fn in_zone(at: OffsetDateTime, civil: Civil) -> Option<OffsetDateTime> {
    let offset = civil.as_utc()?.unix_timestamp() - at.unix_timestamp();
    // Real zones stay strictly within a day of UTC.
    if offset.abs() >= 86_400 {
        return None;
    }
    at.checked_to_offset(UtcOffset::from_whole_seconds(offset as i32).ok()?)
}
