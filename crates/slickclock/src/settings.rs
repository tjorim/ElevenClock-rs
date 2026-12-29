//! SlickClock's page in the settings window, which is the clock's. This runs on the clock's thread, so what
//! is on comes in through `SHOWN`, and what people click goes out as `News` for the main thread.
use crate::app::{News, tell};
use blurt::win as bar;
use clock_windows::{
    container::{Change, Container, ContainerPage, Row},
    settings_window::scene::Icon,
};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

const CLOCK: u16 = 1;
const BAR: u16 = 2;
const NOTES: u16 = 3;
const STAY: u16 = 4;
const WORDS: u16 = 5;

/// What the first two switches show.
#[derive(Clone, Copy)]
pub struct Shown {
    pub clock: bool,
    pub bar: bool,
}
static SHOWN: Mutex<Shown> = Mutex::new(Shown { clock: false, bar: false });

pub fn show(what: Shown) {
    *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = what;
}
fn shown() -> Shown {
    *SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// The options of the command bar that have a switch here.
#[derive(Clone, Copy)]
struct Options {
    notes: bool,
    stay: bool,
}

pub struct Pages {
    host: usize,
    options: Options,
    /// When `options` was last read. People can also edit the file by hand while the window is open.
    read: Option<Instant>,
}

impl Pages {
    pub fn new(host: usize) -> Self {
        Self { host, options: Options { notes: true, stay: true }, read: None }
    }

    fn options(&mut self) -> Options {
        // The window asks after every message.
        if self.read.is_none_or(|at| at.elapsed() > Duration::from_secs(1)) {
            self.read = Some(Instant::now());
            // A file that cannot be read now keeps what was shown.
            if let Ok(c) = bar::options() {
                self.options = Options { notes: c.jot, stay: !c.auto_hide };
            }
        }
        self.options
    }
}

impl Container for Pages {
    fn name(&self) -> String {
        "SlickClock".into()
    }

    fn startup_value(&self) -> String {
        "SlickClock".into()
    }

    fn pages(&mut self) -> Vec<ContainerPage> {
        let (on, options) = (shown(), self.options());
        let switch = |id, title: &str, hint: &str, key, on, enabled| Row::Switch {
            id,
            title: title.into(),
            hint: hint.into(),
            key,
            on,
            enabled,
        };
        let rows = vec![
            Row::Heading("Features".into()),
            switch(CLOCK, "Taskbar clock", "Takes the place of the Windows clock. The pages below set it up.", 't', on.clock, true),
            switch(BAR, "Command bar", "Type a word and press Enter to open a program, file or web page.", 'b', on.bar, true),
            Row::Heading("Command bar".into()),
            switch(NOTES, "Notes", "Jot, a notepad that saves as you type. Turning it off keeps your notes.", 'n', options.notes, on.bar),
            switch(
                STAY,
                "Show the time and CPU between commands",
                "When off, the bar is hidden until you press its hotkey.",
                's',
                options.stay,
                on.bar,
            ),
            Row::Button {
                id: WORDS,
                title: "Words and options".into(),
                hint: "The words you can type, and the file with the bar's other options.".into(),
                label: "Open\u{2026}".into(),
                key: 'o',
                enabled: on.bar,
            },
        ];
        vec![ContainerPage { title: "SlickClock".into(), icon: Icon::Program, rows }]
    }

    fn changed(&mut self, _page: usize, change: Change) {
        // Show the new state at once. The main thread corrects it if it turns out otherwise.
        let mut now = shown();
        let news = match change {
            Change::Switch { id: CLOCK, on } => {
                now.clock = on;
                News::Clock(on)
            }
            Change::Switch { id: BAR, on } => {
                now.bar = on;
                News::Bar(on)
            }
            Change::Switch { id: NOTES, on } => {
                self.options.notes = on;
                News::Option("jot", on)
            }
            Change::Switch { id: STAY, on } => {
                self.options.stay = on;
                News::Option("auto_hide", !on)
            }
            Change::Press { id: WORDS } => News::Launched("setup".into()),
            _ => return,
        };
        show(now);
        // Give the main thread time to write the file before it is read again.
        self.read = Some(Instant::now());
        tell(self.host, news);
    }
}
