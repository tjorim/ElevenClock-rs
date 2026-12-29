//! What to do at launch, given what is already running.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Nothing is running: open the clock and the bar.
    Both,
    /// SlickClock is running: pass it the line and leave.
    HandOver,
    /// One of the separate programs is running and would get in the way.
    Blocked(&'static str),
}

pub fn decide(clock_running: bool, bar_running: bool) -> Start {
    match (clock_running, bar_running) {
        (false, false) => Start::Both,
        (true, true) => Start::HandOver,
        (true, false) => Start::Blocked("ElevenClock-rs"),
        (false, true) => Start::Blocked("Blurt"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launches() {
        assert_eq!(decide(false, false), Start::Both);
        assert_eq!(decide(true, true), Start::HandOver);
        assert_eq!(decide(true, false), Start::Blocked("ElevenClock-rs"));
        assert_eq!(decide(false, true), Start::Blocked("Blurt"));
    }
}
