//! Control rows, their values and the changes reported to the host.

use crate::theme::Rgb;

/// What every row with a control has.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Setting {
    /// Tells all rows of the program apart, whichever page they are on.
    pub id: u16,
    pub title: String,
    pub hint: String,
    /// The access key, a letter of the title or button label.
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
