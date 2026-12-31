//! When the hourly chime is due. No Windows calls, so it can be tested anywhere.

/// Looks at the time, which the caller does often, and says whether to sound now.
///
/// It sounds in the minute that is `ahead` minutes before the hour, once. `minute` is that of the local hour,
/// and `now` counts minutes without ever going back for summer time. Only the present minute matters, so hours
/// that passed while the computer slept are not made up for.
#[derive(Default)]
pub struct Chime {
    last: Option<u64>,
}

impl Chime {
    pub fn due(&mut self, now: u64, minute: u32, ahead: u8) -> bool {
        let due = minute == (60 - u32::from(ahead) % 60) % 60 && self.last != Some(now);
        if due {
            self.last = Some(now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The minutes at which it sounds while every second of `minutes` is looked at.
    fn sounds(chime: &mut Chime, minutes: impl IntoIterator<Item = u64>, ahead: u8) -> Vec<u64> {
        minutes
            .into_iter()
            .flat_map(|m| [m; 60])
            .filter(|&m| chime.due(m, (m % 60) as u32, ahead))
            .collect()
    }

    #[test]
    fn once_on_the_hour_or_ahead_of_it() {
        assert_eq!(sounds(&mut Chime::default(), 0..180, 0), [0, 60, 120]);
        assert_eq!(sounds(&mut Chime::default(), 0..180, 5), [55, 115, 175]);
        assert_eq!(sounds(&mut Chime::default(), 0..120, 59), [1, 61]);
    }

    #[test]
    fn nothing_is_made_up_for_after_sleep() {
        let mut chime = Chime::default();
        assert_eq!(
            sounds(&mut chime, (30..31).chain(330..331), 0),
            Vec::<u64>::new()
        );
        assert_eq!(sounds(&mut chime, 360..361, 0), [360]);
    }

    #[test]
    fn once_when_the_local_clock_shows_an_hour_again() {
        // The same local minutes come back an hour later, when the clocks go back. That is another hour, with its
        // own chime; the change itself adds none.
        let mut chime = Chime::default();
        let heard = (0..180u64)
            .filter(|&now| chime.due(now, (now % 60) as u32, 0))
            .count();
        assert_eq!(heard, 3);
        assert!(
            !chime.due(120, 0, 0),
            "a clock set back by hand to the same minute stays quiet"
        );
    }
}
