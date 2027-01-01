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
        Self {
            clock: true,
            bar: true,
        }
    }
}

/// A page of ours in Settings, counted from 0, and the field on it that gets the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub page: u8,
    pub field: u16,
}

/// How a feature's thread came to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// It was closed, by us or from its own menu.
    Quit,
    /// The clock was off and its thread only showed Settings or the calendar, which has been closed.
    Idle,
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
    /// Show or hide the clock, whose thread keeps running because Settings may be open on it.
    ShowClock(bool),
    /// Show Settings, at this place if there is one.
    ShowSettings(Option<Place>),
    ShowClockSettings,
    /// Show the welcome guide.
    ShowGuide,
    /// Start the clock's thread for its calendar only.
    StartCalendar,
    ShowCalendar,
    Tell(String),
    Exit,
}

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    Off,
    On,
    /// Asked to close. It may refuse, for example over notes that cannot be saved.
    Stopping,
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum ComponentStatus<'a> {
    Disabled,
    Enabled,
    Failed(&'a str),
}

#[derive(Debug)]
pub struct Model {
    switches: Switches,
    /// Of the clock's thread, which also runs Settings and so may be on while the clock is off.
    clock: Phase,
    bar: Phase,
    quitting: bool,
}

impl Model {
    pub fn new(switches: Switches) -> Self {
        Self {
            switches,
            clock: Phase::Off,
            bar: Phase::Off,
            quitting: false,
        }
    }

    fn phase(&mut self, f: Feature) -> &mut Phase {
        match f {
            Feature::Clock => &mut self.clock,
            Feature::Bar => &mut self.bar,
        }
    }

    fn now(&self, f: Feature) -> &Phase {
        match f {
            Feature::Clock => &self.clock,
            Feature::Bar => &self.bar,
        }
    }

    /// Whether its thread is there.
    pub fn is_running(&self, f: Feature) -> bool {
        matches!(self.now(f), Phase::On | Phase::Stopping)
    }

    /// Whether people can use it.
    pub fn is_on(&self, f: Feature) -> bool {
        self.is_running(f) && (f == Feature::Bar || self.switches.clock)
    }

    /// Whether it has been asked to stop and is still there.
    pub fn is_stopping(&self, f: Feature) -> bool {
        matches!(self.now(f), Phase::Stopping)
    }

    pub fn status(&self, f: Feature) -> ComponentStatus<'_> {
        match self.now(f) {
            Phase::Failed(why) => ComponentStatus::Failed(why),
            _ if self.is_on(f) => ComponentStatus::Enabled,
            _ => ComponentStatus::Disabled,
        }
    }

    pub fn launch(&mut self) -> Vec<Do> {
        let mut steps = Vec::new();
        for (f, on) in [
            (Feature::Clock, self.switches.clock),
            (Feature::Bar, self.switches.bar),
        ] {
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
        let on = !self.is_on(f);
        match f {
            Feature::Clock => self.switches.clock = on,
            Feature::Bar => self.switches.bar = on,
        }
        let step = match f {
            Feature::Clock if self.is_running(f) => Do::ShowClock(on),
            _ if on => {
                *self.phase(f) = Phase::On;
                Do::Start(f)
            }
            _ => {
                *self.phase(f) = Phase::Stopping;
                Do::Stop(f)
            }
        };
        vec![Do::Save(self.switches), step]
    }

    /// The clock's thread runs Settings, also while the clock is off.
    pub fn settings(&mut self, at: Option<Place>) -> Vec<Do> {
        self.window(Do::ShowSettings(at))
    }

    pub fn clock_settings(&mut self) -> Vec<Do> {
        self.window(Do::ShowClockSettings)
    }

    /// The welcome guide is in the same window.
    pub fn guide(&mut self) -> Vec<Do> {
        self.window(Do::ShowGuide)
    }

    fn window(&mut self, show: Do) -> Vec<Do> {
        self.quitting = false;
        let mut steps = Vec::new();
        if !self.is_running(Feature::Clock) {
            self.clock = Phase::On;
            steps.push(Do::Start(Feature::Clock));
        }
        steps.push(show);
        steps
    }

    /// The clock's thread also draws the calendar, which can be opened while the clock is off.
    pub fn calendar(&mut self) -> Vec<Do> {
        if self.is_running(Feature::Clock) {
            return vec![Do::ShowCalendar];
        }
        self.clock = Phase::On;
        vec![Do::StartCalendar]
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
            // The clock was turned on while its thread was already leaving, or a quit was dropped too late.
            End::Idle | End::Quit
                if f == Feature::Clock
                    && self.switches.clock
                    && (how == End::Idle || was == Phase::Stopping) =>
            {
                self.clock = Phase::On;
                vec![Do::Start(f)]
            }
            End::Restart if was == Phase::On => {
                *self.phase(f) = Phase::On;
                vec![Do::Start(f)]
            }
            // Its own Exit or `quit`, which people expect to close the whole program.
            End::Quit if was == Phase::On => self.quit(),
            // Remember a failure of an enabled component for the tray. The
            // saved switch stays on so a future launch can try again.
            End::Failed(why) => {
                let enabled = match f {
                    Feature::Clock => self.switches.clock,
                    Feature::Bar => self.switches.bar,
                };
                if enabled {
                    *self.phase(f) = Phase::Failed(why.clone());
                }
                if why.is_empty() {
                    Vec::new()
                } else {
                    vec![Do::Tell(why)]
                }
            }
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
    fn launch_starts_only_the_saved_components() {
        for (clock, bar, expected) in [
            (true, true, &[Do::Start(Clock), Do::Start(Bar)][..]),
            (true, false, &[Do::Start(Clock)]),
            (false, true, &[Do::Start(Bar)]),
            (false, false, &[]),
        ] {
            let mut m = Model::new(Switches { clock, bar });
            assert_eq!(m.launch(), expected);
            assert_eq!(m.is_on(Clock), clock);
            assert_eq!(m.is_on(Bar), bar);
        }
    }

    #[test]
    fn a_switch_stops_and_starts_one_feature() {
        let mut m = both();
        let off = Switches {
            clock: true,
            bar: false,
        };
        assert_eq!(m.toggle(Bar), [Do::Save(off), Do::Stop(Bar)]);
        assert!(m.is_running(Bar), "until it has really ended");
        assert_eq!(m.ended(Bar, End::Quit), []);
        assert!(m.is_running(Clock));
        assert_eq!(
            m.toggle(Bar),
            [Do::Save(Switches::default()), Do::Start(Bar)]
        );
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
        assert_eq!(m.ended(Clock, End::Idle), []);
        assert!(m.is_running(Bar));
    }

    #[test]
    fn the_clocks_thread_outlives_its_switch() {
        let mut m = both();
        let off = Switches {
            clock: false,
            bar: true,
        };
        assert_eq!(m.toggle(Clock), [Do::Save(off), Do::ShowClock(false)]);
        assert!(m.is_running(Clock) && !m.is_on(Clock));
        // Settings is open, so turning it on again needs no new thread.
        assert_eq!(
            m.toggle(Clock),
            [Do::Save(Switches::default()), Do::ShowClock(true)]
        );
        assert!(m.is_on(Clock));
        m.toggle(Clock);
        assert_eq!(m.ended(Clock, End::Idle), []);
        assert!(!m.is_running(Clock));
        assert_eq!(
            m.toggle(Clock),
            [Do::Save(Switches::default()), Do::Start(Clock)]
        );
        // Turned off, and on again before the thread was gone.
        m.toggle(Clock);
        m.toggle(Clock);
        assert_eq!(m.ended(Clock, End::Idle), [Do::Start(Clock)]);
        assert!(m.is_on(Clock));
    }

    #[test]
    fn settings_opens_with_the_clock_on_or_off() {
        let mut m = both();
        assert_eq!(m.settings(None), [Do::ShowSettings(None)]);
        assert_eq!(m.guide(), [Do::ShowGuide]);
        let mut m = Model::new(Switches {
            clock: false,
            bar: false,
        });
        m.launch();
        assert_eq!(m.settings(None), [Do::Start(Clock), Do::ShowSettings(None)]);
        assert!(m.is_running(Clock) && !m.is_on(Clock));
        assert!(!m.is_running(Bar));
        assert_eq!(m.ended(Clock, End::Idle), []);
        assert!(!m.is_running(Clock));
        // Its Exit closes the program, and so does the menu's Quit while it is open.
        m.settings(None);
        assert_eq!(m.quit(), [Do::Stop(Clock)]);
        assert_eq!(m.ended(Clock, End::Quit), [Do::Exit]);
    }

    #[test]
    fn a_failure_is_reported_and_leaves_the_rest_running() {
        let mut m = both();
        assert_eq!(
            m.ended(Clock, End::Failed("why".into())),
            [Do::Tell("why".into())]
        );
        assert_eq!(m.status(Clock), ComponentStatus::Failed("why"));
        assert_eq!(m.status(Bar), ComponentStatus::Enabled);
        assert!(m.is_running(Bar) && !m.is_running(Clock));
        assert_eq!(
            m.toggle(Clock),
            [Do::Save(Switches::default()), Do::Start(Clock)]
        );
        assert_eq!(m.status(Clock), ComponentStatus::Enabled);
        assert_eq!(m.ended(Bar, End::Failed(String::new())), []);
        assert_eq!(m.status(Bar), ComponentStatus::Failed(""));
        assert_eq!(m.status(Clock), ComponentStatus::Enabled);
        assert_eq!(
            m.toggle(Bar),
            [Do::Save(Switches::default()), Do::Start(Bar)]
        );
        assert_eq!(m.status(Bar), ComponentStatus::Enabled);
        m.toggle(Bar);
        m.ended(Bar, End::Quit);
        assert_eq!(m.status(Bar), ComponentStatus::Disabled);
        assert_eq!(m.status(Clock), ComponentStatus::Enabled);
    }

    #[test]
    fn a_feature_can_ask_for_a_fresh_start() {
        let mut m = both();
        assert_eq!(m.ended(Clock, End::Restart), [Do::Start(Clock)]);
        assert!(m.is_running(Clock));
    }

    #[test]
    fn the_calendar_opens_with_and_without_the_clock() {
        assert_eq!(both().calendar(), [Do::ShowCalendar]);
        let mut m = Model::new(Switches {
            clock: false,
            bar: true,
        });
        m.launch();
        assert_eq!(m.calendar(), [Do::StartCalendar]);
        assert!(!m.is_on(Clock));
        // Asked for again while it is open, and then closed.
        assert_eq!(m.calendar(), [Do::ShowCalendar]);
        assert_eq!(m.ended(Clock, End::Idle), []);
        assert_eq!(m.calendar(), [Do::StartCalendar]);
    }
}
