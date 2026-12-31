//! The sound events SlickClock registers with Windows. No Windows calls, so this can be tested anywhere.

/// One event in the Sounds control panel: the registry name, and the name people see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub name: &'static str,
    pub label: &'static str,
}

pub const COMMAND_SUCCESS: Event = Event {
    name: "CommandSuccess",
    label: "Command success",
};
pub const COMMAND_FAILURE: Event = Event {
    name: "CommandFailure",
    label: "Command failure",
};
pub const NOTES_DROP: Event = Event {
    name: "NotesDrop",
    label: "Notes drop",
};
pub const HOURLY_CHIME: Event = Event {
    name: "HourlyChime",
    label: "Hourly chime",
};

pub const EVENTS: [Event; 4] = [COMMAND_SUCCESS, COMMAND_FAILURE, NOTES_DROP, HOURLY_CHIME];

/// The group name in the Sounds control panel, and the key under `AppEvents\Schemes\Apps`.
pub const APP: &str = "SlickClock";

/// What to play for the sound currently chosen for an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    /// Nothing is set, so command and drop events stay quiet.
    Silent,
    /// A file, which may still hold `%NAME%` from Windows.
    File(String),
    /// Another sound event, such as `SystemAsterisk`.
    Alias(String),
}

/// The sound Windows stored in `.Current`, or silent if that is empty.
pub fn chosen(current: &str) -> Chosen {
    let current = current.trim();
    if current.is_empty() {
        Chosen::Silent
    } else if file(current) {
        Chosen::File(current.to_owned())
    } else {
        Chosen::Alias(current.to_owned())
    }
}

fn file(s: &str) -> bool {
    s.contains(['\\', '/', ':'])
        || s.rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("wav"))
}

/// Write `.Current` only when it is not there yet, so a sound the person chose is kept.
pub fn write_current(already_there: bool) -> bool {
    !already_there
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_event_has_a_name_and_a_label() {
        let mut names: Vec<_> = EVENTS.iter().map(|e| e.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), EVENTS.len());
        for e in EVENTS {
            assert!(!e.name.is_empty() && !e.label.is_empty());
            assert!(e.name.chars().all(|c| c.is_ascii_alphanumeric()));
        }
        assert_eq!(APP, "SlickClock");
    }

    #[test]
    fn empty_current_is_silent_and_a_path_is_a_file() {
        assert_eq!(chosen(""), Chosen::Silent);
        assert_eq!(chosen("  "), Chosen::Silent);
        assert_eq!(
            chosen(r"C:\Windows\Media\Windows Notify.wav"),
            Chosen::File(r"C:\Windows\Media\Windows Notify.wav".into())
        );
        assert_eq!(
            chosen("%SystemRoot%\\media\\Windows Notify.wav"),
            Chosen::File("%SystemRoot%\\media\\Windows Notify.wav".into())
        );
        assert_eq!(chosen("chord.wav"), Chosen::File("chord.wav".into()));
        assert_eq!(
            chosen("SystemAsterisk"),
            Chosen::Alias("SystemAsterisk".into())
        );
    }

    #[test]
    fn a_chosen_sound_is_left_alone() {
        assert!(write_current(false));
        assert!(!write_current(true));
    }
}
