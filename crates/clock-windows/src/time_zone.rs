//! The second time zone: the zones Windows knows, and their time at an instant.
//! The rules stay with Windows, which has the ones of each year; nothing here
//! knows a rule of its own.
#[cfg(windows)]
pub(crate) mod native;
#[cfg(windows)]
pub use native::{list, time_in};

/// A zone as Windows lists it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Zone {
    /// The registry key name. It is the same in every display language, so it is
    /// what gets saved.
    pub key: String,
    /// The display name, such as `(UTC+05:30) Chennai, Kolkata, Mumbai, New Delhi`.
    pub name: String,
    /// The standard offset in minutes east of UTC, for the order.
    pub offset: i32,
}

/// The order of the list in Windows' own settings: west to east by standard
/// offset, then by name.
pub fn sort(zones: &mut [Zone]) {
    zones.sort_by(|a, b| a.offset.cmp(&b.offset).then_with(|| a.name.cmp(&b.name)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_go_west_to_east_and_then_by_name() {
        let zone = |name: &str, offset| Zone {
            key: name.into(),
            name: name.into(),
            offset,
        };
        let mut zones = vec![
            zone("(UTC+00:00) Dublin", 0),
            zone("(UTC+05:30) Chennai", 330),
            zone("(UTC-10:00) Hawaii", -600),
            zone("(UTC) Coordinated Universal Time", 0),
            zone("(UTC-10:00) Aleutian Islands", -600),
        ];
        sort(&mut zones);
        let names: Vec<_> = zones.iter().map(|zone| zone.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "(UTC-10:00) Aleutian Islands",
                "(UTC-10:00) Hawaii",
                "(UTC) Coordinated Universal Time",
                "(UTC+00:00) Dublin",
                "(UTC+05:30) Chennai",
            ]
        );
    }
}
