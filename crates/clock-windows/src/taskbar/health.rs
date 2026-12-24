//! What the discovery helpers of this run did: enough to tell from a report or the
//! log *why* one had to be stopped, how far it had got and whether Windows was slow
//! to remove it. Only counts, times, fixed words and an OS error number: never a
//! path, a name or anything read from the shell.
use std::{fmt, time::Duration};
use time::OffsetDateTime;

/// How many stopped helpers are remembered. Older ones are still in the log.
pub const MAX_STOPS: usize = 4;

/// How far a helper had got, from the output it had written. The helper starts its
/// output with one newline per stage reached; JSON ignores leading whitespace, so
/// the report itself is unaffected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    /// Nothing written: the process was still loading or waiting for the handshake.
    Starting,
    /// Reading taskbar windows with ordinary Win32 calls.
    Windows,
    /// Asking Explorer through UI Automation.
    UiAutomation,
    /// The report was being written, or the process was exiting.
    Reporting,
    /// The output could not be read.
    Unknown,
}
impl Stage {
    pub fn from_output(head: &[u8]) -> Self {
        if head.iter().any(|byte| *byte != b'\n') {
            return Self::Reporting;
        }
        match head.len() {
            0 => Self::Starting,
            1 => Self::Windows,
            _ => Self::UiAutomation,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Starting => "while starting",
            Self::Windows => "while reading taskbar windows",
            Self::UiAutomation => "during UI Automation",
            Self::Reporting => "while writing its result or exiting",
            Self::Unknown => "at an unknown stage",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StopReason {
    /// The result deadline passed.
    Deadline,
    /// A newer request replaced it, or the app was shutting down.
    Cancelled,
    /// It could not be placed in its job.
    Isolation,
    /// Its state could not be read.
    Wait,
}
impl StopReason {
    fn label(self) -> &'static str {
        match self {
            Self::Deadline => "timed out",
            Self::Cancelled => "was replaced by a newer request or shutdown",
            Self::Isolation => "could not be isolated",
            Self::Wait => "could not be watched",
        }
    }
}

/// One helper the app had to terminate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Stop {
    pub at: OffsetDateTime,
    pub reason: StopReason,
    pub stage: Stage,
    /// From process start to the decision to stop it.
    pub ran: Duration,
    /// OS error of the first termination attempt; `None` means it was accepted.
    pub terminate_error: Option<i32>,
    /// From that attempt to observed exit; `None` while exit is still awaited.
    pub exited_after: Option<Duration>,
}
impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "helper {} after {} {}; termination ",
            self.reason.label(),
            seconds(self.ran),
            self.stage.label()
        )?;
        match self.terminate_error {
            None => f.write_str("accepted")?,
            Some(code) => write!(f, "failed (OS error {code})")?,
        }
        match self.exited_after {
            Some(after) => write!(f, "; exited {} later", seconds(after)),
            None => f.write_str("; has not exited"),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Health {
    pub started: u64,
    /// Helpers that finished by themselves and reported success.
    pub finished: u64,
    pub last: Option<Duration>,
    pub slowest: Option<Duration>,
    /// Newest last. Prompt cancellations are routine and not kept.
    pub stops: Vec<Stop>,
}
impl Health {
    pub fn record_finished(&mut self, took: Duration) {
        self.finished += 1;
        self.last = Some(took);
        self.slowest = self.slowest.max(Some(took));
    }
    pub fn record_stop(&mut self, stop: Stop) {
        if self.stops.len() >= MAX_STOPS {
            self.stops.remove(0);
        }
        self.stops.push(stop);
    }
    /// The newest stopped helper, whose exit was still awaited, is now gone.
    pub fn record_late_exit(&mut self, after: Duration) {
        if let Some(stop) = self.stops.last_mut() {
            stop.exited_after = Some(after);
        }
    }
    /// One line of counts and timings.
    pub fn summary(&self) -> String {
        let mut text = format!("{} started, {} finished", self.started, self.finished);
        if let (Some(last), Some(slowest)) = (self.last, self.slowest) {
            text.push_str(&format!(
                " (last {}, slowest {})",
                seconds(last),
                seconds(slowest)
            ));
        }
        text
    }
}

fn seconds(duration: Duration) -> String {
    format!("{:.2} s", duration.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stage_is_read_from_leading_newlines() {
        for (head, stage) in [
            (&b""[..], Stage::Starting),
            (b"\n", Stage::Windows),
            (b"\n\n", Stage::UiAutomation),
            (b"\n\n{\"sch", Stage::Reporting),
            (b"{", Stage::Reporting),
        ] {
            assert_eq!(Stage::from_output(head), stage, "{head:?}");
        }
    }

    #[test]
    fn stops_are_bounded_and_a_late_exit_completes_the_newest() {
        let mut health = Health::default();
        for n in 0..10 {
            health.record_stop(Stop {
                at: OffsetDateTime::UNIX_EPOCH,
                reason: StopReason::Deadline,
                stage: Stage::Starting,
                ran: Duration::from_secs(n),
                terminate_error: Some(5),
                exited_after: None,
            });
        }
        assert_eq!(health.stops.len(), MAX_STOPS);
        assert_eq!(
            health.stops[MAX_STOPS - 1].to_string(),
            "helper timed out after 9.00 s while starting; termination failed (OS error 5); has not exited"
        );
        health.record_late_exit(Duration::from_millis(2500));
        assert!(
            health.stops[MAX_STOPS - 1]
                .to_string()
                .ends_with("; exited 2.50 s later")
        );
        assert_eq!(health.stops[0].exited_after, None);
    }
}
