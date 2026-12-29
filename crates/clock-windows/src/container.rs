//! A program that contains the clock, and what it adds to Settings.
//!
//! The window stays the clock's: it draws, focuses and reads out these pages like
//! its own, from plain values, so the program needs no drawing or accessibility
//! code. Every row acts at once, without Apply, because the clock's draft and its
//! rules know nothing of the program's settings.
use crate::{settings_window::scene::Icon, theme::Rgb};

/// How many text rows a program can have. Each has an edit control of its own, so the
/// `id` of a text row is below this.
pub const TEXT_ROWS: u16 = 16;

/// What every row with a control has.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Setting {
    /// Tells all rows of the program apart, whichever page they are on.
    pub id: u16,
    pub title: String,
    pub hint: String,
    /// The access key: a letter of the title, or of a button's label, and not one of
    /// the footer's (`R`, `C`, `A`, `X`).
    pub key: Option<char>,
    pub enabled: bool,
}

/// One row of a page.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Row {
    Heading(String),
    Switch {
        of: Setting,
        on: bool,
    },
    Choice {
        of: Setting,
        choices: Vec<String>,
        selected: Option<usize>,
    },
    Color {
        of: Setting,
        color: Rgb,
    },
    /// One line of text. Every keystroke is a change, so the program decides when
    /// what was typed is complete.
    Text {
        of: Setting,
        text: String,
        /// Below the title, over the whole width.
        wide: bool,
        /// What is wrong with the text, if anything.
        message: String,
    },
    Button {
        of: Setting,
        label: String,
    },
    /// One entry of a list, over the whole width: the title, and the hint after it in one
    /// line. Choosing it is a [`Change::Press`].
    Item(Setting),
    /// Buttons side by side, each with only its title.
    Buttons(Vec<Setting>),
}
impl Row {
    /// Its settings: none for a heading, several for a line of buttons.
    pub fn settings(&self) -> &[Setting] {
        match self {
            Self::Heading(_) => &[],
            Self::Switch { of, .. }
            | Self::Choice { of, .. }
            | Self::Color { of, .. }
            | Self::Text { of, .. }
            | Self::Item(of)
            | Self::Button { of, .. } => std::slice::from_ref(of),
            Self::Buttons(all) => all,
        }
    }
}

/// A page of the program, after those about the clock in the page list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContainerPage {
    pub title: String,
    pub icon: Icon,
    pub rows: Vec<Row>,
}

/// What the user did on a page of the program.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    Switch { id: u16, on: bool },
    Choice { id: u16, index: usize },
    Color { id: u16, color: Rgb },
    Text { id: u16, text: String },
    Press { id: u16 },
}

/// Called on the clock's thread. Nothing here may run a message loop or call back
/// into the clock.
pub trait Container {
    /// Used in the window's title and for its Exit.
    fn name(&self) -> String;
    /// Used on the Support page and in the report, which also names the clock's version.
    fn version(&self) -> String;
    /// The web page that **Report a problem** opens.
    fn problem_url(&self) -> String;
    /// Whether the program itself opens the clock's calendar (`instance::WM_SHOW_CALENDAR`).
    /// Its settings then apply whatever a click on the clock does.
    fn opens_calendar(&self) -> bool {
        false
    }
    /// The name of the program's own `Run` value, for **Start with Windows**.
    fn startup_value(&self) -> String;
    /// The pages with their values now. Asked for after every message while the
    /// window is open, so it has to be cheap. The number of pages must not change.
    fn pages(&mut self) -> Vec<ContainerPage>;
    /// The switch of the clock itself, first on the Clock page. That page uses
    /// nearly every letter as an access key, so it is best left without one.
    fn clock_switch(&mut self) -> Option<Row>;
    fn changed(&mut self, change: Change);
}
