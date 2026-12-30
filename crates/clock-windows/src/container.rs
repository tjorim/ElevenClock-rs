//! A program that contains the clock, and what it adds to Settings.
//!
//! The window stays the clock's: it draws, focuses and reads out these pages like
//! its own, from plain values, so the program needs no drawing or accessibility
//! code. Every row acts at once, without Apply, because the clock's draft and its
//! rules know nothing of the program's settings.
use crate::{
    settings_window::{Page, scene::Icon},
    theme::Rgb,
};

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
    /// Buttons side by side, each with only its title.
    Buttons(Vec<Setting>),
    /// Text to read, together on one card: names, and what each of them is or does. One
    /// without a name is a paragraph.
    Facts(Vec<(String, String)>),
}
impl Row {
    /// Its settings: none for a heading or facts, several for a line of buttons.
    pub fn settings(&self) -> &[Setting] {
        match self {
            Self::Heading(_) | Self::Facts(_) => &[],
            Self::Switch { of, .. }
            | Self::Choice { of, .. }
            | Self::Color { of, .. }
            | Self::Text { of, .. }
            | Self::Button { of, .. } => std::slice::from_ref(of),
            Self::Buttons(all) => all,
        }
    }
}

/// A page of the program, after those about the clock in the page list.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ContainerPage {
    pub title: String,
    pub icon: Icon,
    /// What the rows are about, when that is one of several things.
    pub list: Option<List>,
    pub rows: Vec<Row>,
}

/// A list beside the rows of a page, which are about the entry that is selected. A window
/// too narrow for both shows one of them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct List {
    /// A line of text above the entries; its `id` is that of a text row. It has no hint.
    pub search: Setting,
    pub text: String,
    pub buttons: Vec<Setting>,
    /// Between the buttons and the entries, such as how many there are.
    pub note: String,
    /// One line each: the title, and the hint after it. Going to one is a
    /// [`Change::Press`].
    pub entries: Vec<Setting>,
    /// The `id` of an entry.
    pub selected: Option<u16>,
    /// A narrow window shows the rows, and not the list.
    pub open: bool,
    /// The button that goes back to the list there. It is not shown otherwise.
    pub back: Setting,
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

/// The pages that set the program up for someone who is new to it. They show one at a time
/// instead of the page list, with Back and Next below them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Guide {
    pub steps: Vec<Step>,
    /// How many steps are counted. Pages can share a number, so that the count stays the
    /// same when one of them is left out.
    pub of: u8,
    /// This person has not finished it before: a clock that was never set up starts with
    /// the answers' defaults, and **Start with Windows** is suggested.
    pub fresh: bool,
}

/// One page of the guide.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Step {
    pub number: u8,
    pub title: String,
    pub text: String,
    pub parts: Vec<Part>,
}

/// What a page of the guide is made of. Only what can be pressed or changed has a border.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Part {
    /// One of the program's own rows, which acts at once.
    Row(Row),
    /// The clock on a taskbar, as in the preview.
    Clock,
    /// The questions that make the clock's format, or the format itself.
    Questions,
    /// The clock's own calendar above a taskbar, whether a click opens it, and its view.
    Calendar,
    /// **Start with Windows**. It is done at the end.
    Startup,
    /// A line of text on a bar of these colors, over a wallpaper.
    Bar {
        text: String,
        background: Rgb,
        color: Rgb,
        stripe: Rgb,
    },
    /// Something with an explanation.
    Text(String, String),
    /// Several of those, side by side where there is room.
    Tips(Vec<(String, String)>),
    /// A small line below the rest.
    Note(String),
    /// Ends the guide and opens a page of Settings.
    Link {
        title: String,
        hint: String,
        to: Page,
    },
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
    /// Settings of the program that belong with the clock, below the clock's own on
    /// the Clock page. Begin with a [`Row::Heading`] to say whose they are. Like the
    /// program's other rows, they act at once, not with Apply or OK, and that page
    /// has no letters left for access keys.
    fn clock_rows(&mut self) -> Vec<Row> {
        Vec::new()
    }
    fn changed(&mut self, change: Change);
    /// The guide for someone new, with its values now; `None` without one. A step may only
    /// come or go after the page whose rows decide about it.
    fn guide(&mut self) -> Option<Guide> {
        None
    }
    /// The guide has closed: `done` at its end, and not when it was left before that.
    fn guide_ended(&mut self, _done: bool) {}
    /// The window has closed, so what is only there for its pages can go. Also called when it
    /// could not open, and when another page needs a new window, which then asks for the pages
    /// again.
    fn settings_closed(&mut self) {}
}
