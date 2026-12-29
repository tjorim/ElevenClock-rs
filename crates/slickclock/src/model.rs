//! Which features are on, and what to do when that changes. No Windows calls, so it can be tested anywhere.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Clock,
    Bar,
}

/// The saved choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    pub clock: bool,
    pub bar: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Self { clock: true, bar: true }
    }
}

impl Switches {
    /// Anything missing or unreadable is on, so a damaged file never hides a feature.
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for (key, value) in text.trim_start_matches('\u{feff}').lines().filter_map(|l| l.split_once('=')) {
            let on = !value.trim().eq_ignore_ascii_case("off");
            match key.trim() {
                "clock" => s.clock = on,
                "command_bar" => s.bar = on,
                _ => {}
            }
        }
        s
    }

    pub fn text(self) -> String {
        let word = |on| if on { "on" } else { "off" };
        format!("clock={}\r\ncommand_bar={}\r\n", word(self.clock), word(self.bar))
    }
}

/// How a feature's thread came to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// It was closed, by us or from its own menu.
    Quit,
    /// It asked to be started afresh.
    Restart,
    /// It could not run. Empty if the person has already been told why.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    Save(Switches),
    Start(Feature),
    Stop(Feature),
    Tell(String),
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Off,
    On,
    /// Asked to close. It may refuse, for example over notes that cannot be saved.
    Stopping,
}

#[derive(Debug)]
pub struct Model {
    switches: Switches,
    clock: Phase,
    bar: Phase,
    quitting: bool,
}

impl Model {
    pub fn new(switches: Switches) -> Self {
        Self { switches, clock: Phase::Off, bar: Phase::Off, quitting: false }
    }

    fn phase(&mut self, f: Feature) -> &mut Phase {
        match f {
            Feature::Clock => &mut self.clock,
            Feature::Bar => &mut self.bar,
        }
    }

    pub fn is_running(&self, f: Feature) -> bool {
        Phase::Off
            != match f {
                Feature::Clock => self.clock,
                Feature::Bar => self.bar,
            }
    }

    pub fn launch(&mut self) -> Vec<Do> {
        let mut steps = Vec::new();
        for (f, on) in [(Feature::Clock, self.switches.clock), (Feature::Bar, self.switches.bar)] {
            if on {
                *self.phase(f) = Phase::On;
                steps.push(Do::Start(f));
            }
        }
        steps
    }

    pub fn toggle(&mut self, f: Feature) -> Vec<Do> {
        // Someone who is still flipping switches has changed their mind about quitting.
        self.quitting = false;
        let start = !self.is_running(f);
        match f {
            Feature::Clock => self.switches.clock = start,
            Feature::Bar => self.switches.bar = start,
        }
        *self.phase(f) = if start { Phase::On } else { Phase::Stopping };
        vec![Do::Save(self.switches), if start { Do::Start(f) } else { Do::Stop(f) }]
    }

    /// The bar goes first: it is the one that can refuse, and then the clock should still be there.
    pub fn quit(&mut self) -> Vec<Do> {
        self.quitting = true;
        for f in [Feature::Bar, Feature::Clock] {
            if self.is_running(f) {
                *self.phase(f) = Phase::Stopping;
                return vec![Do::Stop(f)];
            }
        }
        vec![Do::Exit]
    }

    pub fn ended(&mut self, f: Feature, how: End) -> Vec<Do> {
        let was = std::mem::replace(self.phase(f), Phase::Off);
        if self.quitting {
            return self.quit();
        }
        match how {
            End::Restart if was == Phase::On => {
                *self.phase(f) = Phase::On;
                vec![Do::Start(f)]
            }
            // Its own Exit or `quit`, which people expect to close the whole program.
            End::Quit if was == Phase::On => self.quit(),
            // The switch stays as saved, so the next launch tries again.
            End::Failed(why) if !why.is_empty() => vec![Do::Tell(why)],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Feature::*;

    fn both() -> Model {
        let mut m = Model::new(Switches::default());
        assert_eq!(m.launch(), [Do::Start(Clock), Do::Start(Bar)]);
        m
    }

    #[test]
    fn choices_survive_saving_and_damage() {
        for clock in [true, false] {
            for bar in [true, false] {
                let s = Switches { clock, bar };
                assert_eq!(Switches::parse(&s.text()), s);
            }
        }
        assert_eq!(Switches::parse(""), Switches::default());
        assert_eq!(Switches::parse("\u{feff}clock = OFF\nnonsense\ncommand_bar=?"), Switches { clock: false, bar: true });
    }

    #[test]
    fn only_what_is_on_starts() {
        let mut m = Model::new(Switches { clock: false, bar: true });
        assert_eq!(m.launch(), [Do::Start(Bar)]);
        assert!(!m.is_running(Clock));
        assert_eq!(Model::new(Switches { clock: false, bar: false }).launch(), []);
    }

    #[test]
    fn a_switch_stops_and_starts_one_feature() {
        let mut m = both();
        let off = Switches { clock: true, bar: false };
        assert_eq!(m.toggle(Bar), [Do::Save(off), Do::Stop(Bar)]);
        assert!(m.is_running(Bar), "until it has really ended");
        assert_eq!(m.ended(Bar, End::Quit), []);
        assert!(m.is_running(Clock));
        assert_eq!(m.toggle(Bar), [Do::Save(Switches::default()), Do::Start(Bar)]);
    }

    #[test]
    fn quitting_closes_the_bar_then_the_clock() {
        let mut m = both();
        assert_eq!(m.quit(), [Do::Stop(Bar)]);
        assert_eq!(m.ended(Bar, End::Quit), [Do::Stop(Clock)]);
        assert_eq!(m.ended(Clock, End::Quit), [Do::Exit]);
        assert_eq!(Model::new(Switches::default()).quit(), [Do::Exit]);
    }

    #[test]
    fn quitting_from_inside_a_feature_quits_everything() {
        let mut m = both();
        assert_eq!(m.ended(Clock, End::Quit), [Do::Stop(Bar)]);
        assert_eq!(m.ended(Bar, End::Quit), [Do::Exit]);
    }

    #[test]
    fn a_refused_quit_can_be_dropped_by_using_a_switch() {
        let mut m = both();
        m.quit();
        // The bar stayed open over unsaved notes. Turning the clock off must not quit the program.
        m.toggle(Clock);
        assert_eq!(m.ended(Clock, End::Quit), []);
        assert!(m.is_running(Bar));
    }

    #[test]
    fn a_failure_is_reported_and_leaves_the_rest_running() {
        let mut m = both();
        assert_eq!(m.ended(Clock, End::Failed("why".into())), [Do::Tell("why".into())]);
        assert!(m.is_running(Bar) && !m.is_running(Clock));
        assert_eq!(m.ended(Bar, End::Failed(String::new())), []);
    }

    #[test]
    fn a_feature_can_ask_for_a_fresh_start() {
        let mut m = both();
        assert_eq!(m.ended(Clock, End::Restart), [Do::Start(Clock)]);
        assert!(m.is_running(Clock));
    }
}
