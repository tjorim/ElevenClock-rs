//! A program that contains the clock, and what it adds to Settings.
//!
//! The window stays the clock's: it draws, focuses and reads out these pages like
//! its own, from plain values, so the program needs no drawing or accessibility
//! code. Every row acts at once, without Apply, because the clock's draft and its
//! rules know nothing of the program's settings.
use crate::settings_window::scene::Icon;

/// One row of a page. `id` tells the rows of a page apart; `key` is its access key:
/// a letter of the title, or of a button's label, and not one of the footer's (`R`,
/// `C`, `A`, `X`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Row {
    Heading(String),
    Switch {
        id: u16,
        title: String,
        hint: String,
        key: char,
        on: bool,
        enabled: bool,
    },
    Choice {
        id: u16,
        title: String,
        hint: String,
        key: char,
        choices: Vec<String>,
        selected: Option<usize>,
        enabled: bool,
    },
    Button {
        id: u16,
        title: String,
        hint: String,
        label: String,
        key: char,
        enabled: bool,
    },
}

/// A page of the program, above the clock's in the page list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContainerPage {
    pub title: String,
    pub icon: Icon,
    pub rows: Vec<Row>,
}

/// What the user did on a page of the program.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Switch { id: u16, on: bool },
    Choice { id: u16, index: usize },
    Press { id: u16 },
}

/// Called on the clock's thread. Nothing here may run a message loop or call back
/// into the clock.
pub trait Container {
    /// Used in the window's title and for its Exit.
    fn name(&self) -> String;
    /// The name of the program's own `Run` value, for **Start with Windows**.
    fn startup_value(&self) -> String;
    /// The pages with their values now. Asked for after every message while the
    /// window is open, so it has to be cheap. The number of pages must not change.
    fn pages(&mut self) -> Vec<ContainerPage>;
    fn changed(&mut self, page: usize, change: Change);
}
