//! SlickClock's part of the settings window, which is the clock's: the pages for the command bar, words, notes and help,
//! and the switch on top of the Clock page.
//!
//! The pages run on the clock's thread and the rest of SlickClock on the main one, so both share `STATE`. Everything
//! typed is saved a moment later, by a timer on the main thread that calls `flush`. No Windows call that can wait for
//! another thread may be made while `STATE` is locked.
use crate::{
    help::{self, TOPICS},
    model::Place,
    words::{Draft, Library},
};
use blurt::{
    complete::Sources,
    config::{self, Config},
    words::{Show, Word},
};
use clock_windows::{
    container::{Change, Container, ContainerPage, Guide, List, Part, Row, Setting, Step},
    settings_window::{Page, scene::Icon},
    theme::Rgb,
};
use std::{
    collections::BTreeMap,
    io,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime},
};

// Text rows. Their numbers are below `TEXT_ROWS`, the others above it.
const BAR_KEY: u16 = 0;
const IDLE: u16 = 1;
const ENDINGS: u16 = 2;
const NOTES_KEY: u16 = 3;
const NAME: u16 = 4;
const TARGET: u16 = 5;
const PARAMS: u16 = 6;
const DIR: u16 = 7;
const NOTE: u16 = 8;
const FIND: u16 = 9;
const FIND_HELP: u16 = 10;
const CHIME_AHEAD: u16 = 11;

const CLOCK: u16 = 100;
const BAR: u16 = 101;
const STAY: u16 = 102;
const TOP: u16 = 103;
const LOCKED: u16 = 104;
const POINTER: u16 = 105;
const FONT: u16 = 106;
const SIZE: u16 = 107;
const OPACITY: u16 = 108;
const IDLE_OPACITY: u16 = 109;
const BACKGROUND: u16 = 110;
const TEXT: u16 = 111;
const ACCENT: u16 = 112;
const HISTORY: u16 = 113;
const WORDS: u16 = 114;
const COMMANDS: u16 = 115;
const FILES: u16 = 116;
const NOTES: u16 = 117;
const OPEN_NOTES: u16 = 118;
const ALL: u16 = 119;
const WINDOW: u16 = 120;
const ADMIN: u16 = 121;
const DELETE: u16 = 122;
const TRY: u16 = 123;
const NEW: u16 = 124;
const IMPORT: u16 = 125;
const EXPORT: u16 = 126;
const BROWSE: u16 = 127;
const ALL_HELP: u16 = 128;
const TEXT_ONLY: u16 = 129;
const NOTES_FILE: u16 = 130;
const USUAL_FILE: u16 = 131;
const CLONE: u16 = 132;
const CLEAR: u16 = 133;
const FROM: u16 = 134;
const TAKE: u16 = 135;
const CHIME: u16 = 136;
const COPY: u16 = 137;
const GHOST: u16 = 138;
const ALT_TAB: u16 = 139;
const CLOCK_OPENS_BAR: u16 = 140;
/// The first of the help topics.
const TOPIC: u16 = 900;
const LAST_TOPIC: u16 = TOPIC + TOPICS.len() as u16 - 1;
/// The first of the words. The others follow, in the order of the file.
const ITEM: u16 = 1000;
/// More than this is quicker to find by typing, and slow to draw.
const MOST: usize = 1000;

/// Where these pages are among ours.
const BAR_PAGE: u8 = 0;
const WORDS_PAGE: u8 = 1;
const HELP_PAGE: u8 = 3;

/// What a click asks of the main thread.
#[derive(Debug, PartialEq, Eq)]
pub enum Ask {
    Clock(bool),
    Bar(bool),
    ClockOpensBar(bool),
    /// Save the chime's options, and time it by them.
    Chime {
        on: bool,
        ahead: u8,
    },
    /// Call `flush` once nothing has been typed for a moment.
    SaveSoon,
    /// Give this line to the bar.
    Line(String),
    /// Put the keyboard there.
    Go(Place),
    /// Let the person pick what the word opens, and then call `set_target`.
    Browse,
    /// Let the person pick a running program, and then call `set_target`.
    FromProgram,
    /// Ask whether the word with this name may go, and then call `delete`.
    Delete(String),
    /// Ask whether the history may go, and then call `clear_history`.
    ClearHistory,
    /// Have the bar ask where to keep the notes, or without asking put them in the usual place again.
    MoveNotes {
        usual: bool,
    },
    /// Export the words that Find a word is listing.
    ExportListed,
    /// Put this `.qrs` block on the clipboard.
    Copy(String),
    /// Remember that the welcome guide is done.
    Welcomed,
    /// Settings has closed, so the memory it used is free.
    Closed,
}

/// What the first two switches show.
#[derive(Clone, Copy, Default)]
pub struct Shown {
    pub clock: bool,
    pub bar: bool,
}

#[derive(Default)]
struct State {
    on: Shown,
    clock_opens_bar: bool,
    /// The chime: whether it sounds, how many minutes early, and that number as typed if it differs.
    chime: (bool, u8),
    ahead: Option<String>,
    /// The welcome guide has not been finished yet.
    fresh: bool,
    options: Config,
    /// Options as typed or chosen, until the file says the same.
    typed: BTreeMap<&'static str, String>,
    words: Library,
    /// When the words file was last written, as of the last time it was read.
    stamp: Option<SystemTime>,
    draft: Draft,
    /// That word is a new one, which may still be empty.
    new: bool,
    /// Whether that word shows in a window too narrow for the list as well.
    open: bool,
    /// What to look for in the list.
    find: String,
    /// The same three things for the Help page: the topic, whether it shows without the list, and what to look for.
    topic: usize,
    topic_open: bool,
    find_help: String,
    /// Why the last change could not be saved.
    trouble: String,
    read: Option<Instant>,
    fonts: Vec<String>,
    /// Whether there are words of SlickRun to import.
    slickrun: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut state: MutexGuard<'_, Option<State>> = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(state.get_or_insert_default())
}

/// The main thread says what is on.
pub fn show(on: Shown) {
    with(|s| s.on = on);
}

/// The chime's options as saved.
pub fn set_chime(on: bool, ahead: u8) {
    with(|s| s.chime = (on, ahead));
}

pub fn set_clock_opens_bar(on: bool) {
    with(|s| s.clock_opens_bar = on);
}

/// Whether the welcome guide still has to be finished once.
pub fn set_fresh(fresh: bool) {
    with(|s| s.fresh = fresh);
}

/// Save what was typed. False if that failed; the pages then say why.
pub fn flush() -> bool {
    with(State::flush)
}

/// Show the list of words.
pub fn all_words() -> Place {
    with(State::all_words)
}

/// Show the options of the command bar.
pub fn bar_options() -> Place {
    Place {
        page: BAR_PAGE,
        field: BAR,
    }
}

/// Show the help topics.
pub fn help() -> Place {
    with(|s| {
        (s.topic, s.topic_open) = (0, false);
        s.find_help.clear();
        Place {
            page: HELP_PAGE,
            field: FIND_HELP,
        }
    })
}

/// The words that Find a word is listing, for Export these N words.
pub fn listed_words() -> Vec<Word> {
    with(|s| {
        s.need_words();
        s.words
            .matching(&s.find)
            .iter()
            .take(MOST)
            .map(|i| s.words[*i].clone())
            .collect()
    })
}

/// Show a new word, with what is known about it.
pub fn new_word(word: Word) -> Place {
    with(|s| {
        s.flush();
        s.add(Draft::new(word))
    })
}

/// Show a word that is there already, to change it.
pub fn edit_word(word: Word) -> Place {
    with(|s| s.edit(word))
}

/// The program or document that was picked for the word on the Words page.
pub fn set_target(path: &str) {
    with(|s| s.draft.now.target = path.to_owned());
}

/// Forget what was typed in the bar, also while the bar is off.
pub fn clear_history() {
    if let Err(e) = files::clear_history() {
        with(|s| s.trouble = format!("The history could not be cleared. {e}"));
    }
}

/// Remove the word on the Words page.
pub fn delete() {
    with(|s| {
        s.need_words();
        let result = match s.draft.old() {
            Some(old) => files::change_word(Some(old), None),
            None => return,
        };
        match result {
            // Not there any more, which is what was asked for.
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                s.trouble = format!("The word could not be removed. {e}")
            }
            _ => {
                // On to the one after it in the list, or else the one before.
                let listed = s.words.matching(&s.find);
                let at = listed.iter().position(|i| s.selected() == Some(*i));
                let next = at.and_then(|at| {
                    listed
                        .get(at + 1)
                        .or_else(|| listed.get(at.checked_sub(1)?))
                });
                s.draft = next.map_or_else(Draft::default, |i| Draft::of(s.words[*i].clone()));
                (s.new, s.open) = (false, false);
            }
        }
        s.read = None;
    });
}

impl State {
    /// Let go of what `refresh` can read again, which is much with many words. What was typed stays: it may not be saved.
    fn closed(&mut self) {
        (self.words, self.fonts) = Default::default();
        (self.stamp, self.read) = (None, None);
    }

    /// A question from the window can still be waiting for its answer when the words are gone.
    fn need_words(&mut self) {
        if self.words.is_empty()
            && let Ok(words) = files::read_words()
        {
            self.words = Library::new(words);
        }
    }

    fn all_words(&mut self) -> Place {
        self.flush();
        self.open = false;
        self.find.clear();
        Place {
            page: WORDS_PAGE,
            field: FIND,
        }
    }

    /// Where the word being changed is in `words`.
    fn selected(&self) -> Option<usize> {
        let old = self.draft.old()?;
        self.words.iter().position(|w| w == old)
    }

    /// There is no word to show.
    fn blank(&self) -> bool {
        !self.new && self.draft.old().is_none() && self.draft.now == Word::default()
    }

    fn edit(&mut self, word: Word) -> Place {
        self.flush();
        self.find.clear();
        self.draft = Draft::of(word);
        (self.new, self.open, self.read) = (false, true, None);
        Place {
            page: WORDS_PAGE,
            field: NAME,
        }
    }

    fn add(&mut self, draft: Draft) -> Place {
        self.draft = draft;
        self.new = true;
        self.open = true;
        Place {
            page: WORDS_PAGE,
            field: NAME,
        }
    }

    /// The bar can also change the words, by importing. The window asks after every message, so not every time.
    fn refresh(&mut self) {
        if self
            .read
            .is_some_and(|at| at.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.read = Some(Instant::now());
        // Files that cannot be read now keep what was shown.
        if let Ok(options) = files::options() {
            for (key, value) in values(&options) {
                // Someone else changed it, so what was typed here is out of date.
                let before = values(&self.options).into_iter().find(|v| v.0 == key);
                if before.is_some_and(|v| v.1 != value)
                    && self.typed.get(key).is_some_and(|t| t.trim() != value)
                {
                    self.typed.remove(key);
                }
            }
            self.options = options;
        }
        let stamp = files::words_stamp();
        if (stamp.is_none() || stamp != self.stamp || self.words.is_empty())
            && let Ok(words) = files::read_words()
        {
            self.stamp = stamp;
            self.words = Library::new(words);
            self.draft.check(&self.words);
        }
        if self.blank()
            && let Some(first) = self.words.matching("").first()
        {
            self.draft = Draft::of(self.words[*first].clone());
        }
        if self.fonts.is_empty() {
            self.fonts = files::fonts();
        }
        self.slickrun = files::has_slickrun();
    }

    fn flush(&mut self) -> bool {
        let mut trouble = String::new();
        for (key, now) in values(&self.options) {
            let Some(typed) = self.typed.get(key).map(|t| t.trim()) else {
                continue;
            };
            if typed != now && valid(key, typed) {
                if let Err(e) = files::set_option(key, typed) {
                    trouble = format!("The options could not be saved. {e}");
                }
                self.read = None;
            }
        }
        if let Some(new) = self.draft.change() {
            let mut result = files::change_word(self.draft.old(), Some(new.clone()));
            if result
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
            {
                // Changed elsewhere meanwhile: keep both.
                result = files::change_word(None, Some(new.clone()));
            }
            match result {
                Ok(()) => self.draft.saved(new),
                Err(e) => trouble = format!("The word could not be saved. {e}"),
            }
            self.read = None;
        }
        self.trouble = trouble;
        self.trouble.is_empty()
    }

    /// The options with what was typed over them, as far as it makes sense.
    fn wanted(&self) -> Config {
        let mut options = self.options.clone();
        for (key, typed) in self.typed.iter().filter(|(k, t)| valid(k, t.trim())) {
            options.set(key, typed.trim());
        }
        options
    }

    /// The text of a field: as typed, or else as in the file.
    fn text(&self, key: &str, value: &str) -> String {
        self.typed.get(key).map_or(value, String::as_str).to_owned()
    }

    fn pages(&self) -> Vec<ContainerPage> {
        let page = |title: &str, mut rows: Vec<Row>| {
            if !self.trouble.is_empty() {
                rows.insert(0, Row::Heading(self.trouble.clone()));
            }
            ContainerPage {
                title: title.into(),
                icon: Icon::Program,
                list: None,
                rows,
            }
        };
        let words = ContainerPage {
            list: Some(self.list()),
            ..page("Words", self.word_page())
        };
        vec![
            page("Command bar", self.bar_page()),
            words,
            page("Notes", self.notes_page()),
            self.help_page(),
        ]
    }

    fn help_page(&self) -> ContainerPage {
        let found = help::matching(&self.find_help);
        // The chosen topic, or else the first that has what was typed.
        let shown = found
            .iter()
            .find(|(at, _)| *at == self.topic)
            .or(found.first());
        let rows = match shown {
            None => vec![],
            Some((at, facts)) => {
                let facts = facts
                    .iter()
                    .map(|(name, what)| ((*name).into(), (*what).into()))
                    .collect();
                vec![Row::Heading(TOPICS[*at].title.into()), Row::Facts(facts)]
            }
        };
        let note = match found.len() {
            0 => "Nothing in Help matches".into(),
            1 => "1 topic".into(),
            n => format!("{n} topics"),
        };
        let entry = |at: usize| set(TOPIC + at as u16, TOPICS[at].title, "", None);
        let list = List {
            search: set(FIND_HELP, "Find in Help", "", Some('f')),
            text: self.find_help.clone(),
            note,
            entries: found.iter().map(|(at, _)| entry(*at)).collect(),
            selected: shown.map(|(at, _)| TOPIC + *at as u16),
            open: self.topic_open,
            back: set(ALL_HELP, "Back to all topics", "", Some('b')),
            ..List::default()
        };
        ContainerPage {
            title: "Help".into(),
            icon: Icon::Program,
            list: Some(list),
            rows,
        }
    }

    fn bar_page(&self) -> Vec<Row> {
        let o = self.wanted();
        let percent = |id, title: &str, now: u8| {
            let mut all: Vec<u8> = (20..=100).step_by(10).collect();
            choice(
                set(id, title, "", None),
                with_current(&mut all, now),
                &now,
                |p| format!("{p}%"),
            )
        };
        let mut fonts = self.fonts.clone();
        let mut sizes: Vec<i32> = (8..=16)
            .chain([18, 20, 22, 24, 28, 32, 36, 48, 72])
            .collect();
        vec![
            switch(
                set(
                    BAR,
                    "Command bar",
                    "Type a word and press Enter to open a program, file or web page.",
                    Some('b'),
                ),
                self.on.bar,
            ),
            self.hotkey(
                BAR_KEY,
                "Hotkey",
                "Such as Win+Q, Alt+Space or F12.",
                "hotkey",
                &o.hotkey,
                true,
            ),
            switch(
                set(
                    TAKE,
                    "Take this hotkey even if Windows owns it",
                    "Off by default. Uses a keyboard hook that sees key presses, records nothing, and is removed when the bar is off. Antivirus tools may flag it. Win+L cannot be taken.",
                    Some('v'),
                ),
                o.take_hotkey,
            ),
            Row::Heading("Between commands".into()),
            switch(
                set(
                    STAY,
                    "Show the time and CPU",
                    "When off, the bar is hidden until you press its hotkey.",
                    Some('s'),
                ),
                !o.auto_hide,
            ),
            text(
                set(
                    IDLE,
                    "What it shows",
                    "{time} {time:+5:30} {time12} {seconds} {date} {isodate} {week} {dayofyear} {days:MM/DD} {cpu} {mem} {battery} {ip} {disk} {disk:D} {host} {user}",
                    Some('w'),
                ),
                self.text("idle", &o.idle),
                true,
            ),
            switch(
                Setting {
                    enabled: !o.auto_hide,
                    ..set(
                        TEXT_ONLY,
                        "Only the text",
                        "No background until you use the bar. Clicks beside the letters go to what is behind.",
                        Some('n'),
                    )
                },
                o.text_only,
            ),
            switch(
                set(
                    GHOST,
                    "Ghost mode",
                    "While idle, clicks go through the bar to what is behind. The hotkey still opens it.",
                    Some('o'),
                ),
                o.ghost,
            ),
            Row::Heading("Place".into()),
            switch(
                set(TOP, "Stay on top", "Above other windows.", Some('t')),
                o.stay_on_top,
            ),
            switch(
                set(
                    LOCKED,
                    "Keep its place and width",
                    "The mouse cannot move or stretch it.",
                    Some('k'),
                ),
                o.locked,
            ),
            switch(
                set(
                    POINTER,
                    "Open at the pointer",
                    "The hotkey brings the bar to the mouse pointer. It goes back when you leave it.",
                    Some('p'),
                ),
                o.chase_cursor,
            ),
            switch(
                set(
                    ALT_TAB,
                    "Include in Alt-Tab",
                    "When on, Alt-Tab can switch to the command bar. Off by default.",
                    Some('l'),
                ),
                o.allow_alt_tab,
            ),
            Row::Heading("Looks".into()),
            choice(
                set(FONT, "Font", "", Some('f')),
                with_current(&mut fonts, o.font.clone()),
                &o.font,
                String::clone,
            ),
            choice(
                set(SIZE, "Size", "", Some('z')),
                with_current(&mut sizes, o.font_size),
                &o.font_size,
                i32::to_string,
            ),
            color(
                set(BACKGROUND, "Background color", "", Some('g')),
                o.background,
            ),
            color(set(TEXT, "Text color", "", Some('e')), o.text),
            color(set(ACCENT, "Stripe color", "", None), o.accent),
            percent(OPACITY, "Opacity while typing", o.opacity),
            percent(IDLE_OPACITY, "Opacity between commands", o.idle_opacity),
            Row::Heading("Suggest while typing".into()),
            switch(
                set(HISTORY, "What you typed before", "", Some('y')),
                o.suggest.history,
            ),
            Row::Button {
                of: set(
                    CLEAR,
                    "History",
                    "What you typed in the bar. Ctrl+Shift+Delete there does the same.",
                    None,
                ),
                label: "Clear\u{2026}".into(),
            },
            switch(set(WORDS, "Your words", "", Some('u')), o.suggest.words),
            switch(
                set(COMMANDS, "The bar's own commands", "", Some('m')),
                o.suggest.commands,
            ),
            switch(
                set(FILES, "Files and folders", "", Some('d')),
                o.suggest.files,
            ),
            text(
                set(
                    ENDINGS,
                    "Web addresses",
                    "Typing something with one of these endings opens your browser.",
                    None,
                ),
                self.text("web_extensions", &o.web_extensions.join(",")),
                true,
            ),
        ]
    }

    fn list(&self) -> List {
        let bar = self.on.bar;
        let found = self.words.matching(&self.find);
        let (n, all) = (found.len(), self.words.len());
        let note = match n {
            // A narrow window has no other place for it.
            _ if !self.trouble.is_empty() => self.trouble.clone(),
            0 if all == 0 => "No words yet".into(),
            0 => "No word matches".into(),
            _ if n > MOST => format!("The first {MOST} of {n} words"),
            _ if n < all => format!("{n} of {all} words"),
            1 => "1 word".into(),
            _ => match self.words.marks().iter().filter(|m| !m.is_empty()).count() {
                0 => format!("{all} words"),
                same => format!("{all} words, {same} share a name"),
            },
        };
        let export = if self.find.trim().is_empty() {
            "Export\u{2026}".to_owned()
        } else {
            format!("Export these {} words", n.min(MOST))
        };
        let entry = |at: usize| {
            let w = &self.words[at];
            // Notes say what a web address with codes in it is for.
            let about = if w.notes.is_empty() {
                &w.target
            } else {
                &w.notes
            };
            let hint = match &self.words.marks()[at] {
                mark if mark.is_empty() => about.clone(),
                mark => format!("{mark} \u{b7} {about}"),
            };
            Some(set(number(at)?, &w.name, &hint, None))
        };
        List {
            search: set(FIND, "Find a word", "", Some('f')),
            text: self.find.clone(),
            buttons: vec![
                set(NEW, "New word", "", Some('n')),
                Setting {
                    enabled: bar,
                    ..set(IMPORT, "Import\u{2026}", "", Some('i'))
                },
                Setting {
                    enabled: bar && (self.find.trim().is_empty() || n > 0),
                    ..set(EXPORT, &export, "", Some('e'))
                },
            ],
            note,
            entries: found.iter().copied().take(MOST).filter_map(entry).collect(),
            selected: self.selected().and_then(number),
            open: self.open,
            back: set(ALL, "Back to all words", "", Some('w')),
        }
    }

    fn word_page(&self) -> Vec<Row> {
        if self.blank() {
            return vec![Row::Heading(
                "Choose New word to make your first one.".into(),
            )];
        }
        let w = &self.draft.now;
        let saved = self.draft.old().is_some();
        let problem = self.draft.problem();
        let this = self.selected();
        let unfinished = w.target.trim().is_empty();
        let field = |id, title: &str, hint: &str, key, now: &str| {
            text(set(id, title, hint, key), now.into(), true)
        };
        let mut rows = vec![
            Row::Text {
                of: set(
                    NAME,
                    "Name",
                    "What you type in the bar. Put commas between several names. Changes are saved as you type.",
                    Some('m'),
                ),
                text: w.name.clone(),
                wide: true,
                message: if unfinished {
                    String::new()
                } else {
                    problem.clone()
                },
            },
            Row::Text {
                of: set(
                    TARGET,
                    "Opens",
                    "A program, file, folder or web address, or a @macro@.",
                    Some('o'),
                ),
                text: w.target.clone(),
                wide: true,
                // Not below the name, where it would push this field away just before it is clicked.
                message: if unfinished { problem } else { String::new() },
            },
            Row::Buttons(vec![
                set(BROWSE, "Browse\u{2026}", "", Some('b')),
                set(FROM, "From a running program", "", Some('g')),
            ]),
            field(
                PARAMS,
                "Parameters",
                "$W$ and $I$ ask for input. $W$ suits web addresses.",
                Some('p'),
                &w.params,
            ),
            field(DIR, "Start in folder", "", Some('t'), &w.dir),
            field(
                NOTE,
                "Notes",
                "Shown in the list, and when the word asks for input.",
                Some('s'),
                &w.notes,
            ),
            choice(
                set(WINDOW, "Window", "", Some('d')),
                &[Show::Normal, Show::Minimized, Show::Maximized],
                &w.show,
                |s| format!("{s:?}"),
            ),
            choice(
                set(
                    ADMIN,
                    "Run as",
                    "Windows asks for an account when this is Another user.",
                    Some('u'),
                ),
                &["Current user", "Administrator", "Another user"],
                &run_as(w),
                |s| (*s).to_owned(),
            ),
            Row::Buttons(vec![
                Setting {
                    enabled: saved && self.on.bar,
                    ..set(TRY, "Try it", "", Some('y'))
                },
                Setting {
                    enabled: saved,
                    ..set(CLONE, "Clone word", "", None)
                },
                Setting {
                    enabled: saved,
                    ..set(COPY, "Copy as text", "", None)
                },
                Setting {
                    enabled: saved,
                    ..set(DELETE, "Delete word\u{2026}", "", Some('l'))
                },
            ]),
        ];
        let taken = self.words.taken(w, this);
        if !taken.is_empty() {
            // Below the name, and not as its message: that is for what is wrong, and this is allowed.
            rows.insert(1, Row::Facts(vec![(String::new(), taken)]));
        }
        rows
    }

    fn notes_page(&self) -> Vec<Row> {
        let o = self.wanted();
        let bar = self.on.bar;
        let hint = if bar {
            "A notepad that saves as you type. Turning it off keeps your notes."
        } else {
            "A notepad that saves as you type. It needs the command bar, which is off."
        };
        let on = bar && o.notes;
        let usual = o.notes_file.is_empty();
        let place = if usual {
            "On this computer. Choose a file in a synced folder to have them on your other computers too."
        } else {
            &o.notes_file
        };
        let mut rows = vec![
            switch(
                Setting {
                    enabled: bar,
                    ..set(NOTES, "Notes", hint, Some('n'))
                },
                o.notes,
            ),
            self.hotkey(
                NOTES_KEY,
                "Hotkey",
                "Such as Win+J or Ctrl+Alt+N.",
                "jot_hotkey",
                &o.notes_hotkey,
                on,
            ),
            Row::Button {
                of: Setting {
                    enabled: on,
                    ..set(OPEN_NOTES, "Your notes", "", Some('o'))
                },
                label: "Open\u{2026}".into(),
            },
            Row::Button {
                of: Setting {
                    enabled: on,
                    ..set(NOTES_FILE, "Where they are kept", place, Some('s'))
                },
                label: "Choose\u{2026}".into(),
            },
        ];
        if !usual {
            rows.push(Row::Button {
                of: Setting {
                    enabled: on,
                    ..set(
                        USUAL_FILE,
                        "Only on this computer",
                        "Bring your notes back to this computer. The file above stays.",
                        Some('m'),
                    )
                },
                label: "Move back".into(),
            });
        }
        rows
    }

    /// The welcome guide. Its rows are those of the pages, with fewer words.
    fn guide(&self) -> Guide {
        let o = self.wanted();
        let Shown { clock, bar } = self.on;
        let mut steps = Vec::new();
        let mut step = |number, title: &str, text: &str, parts| {
            steps.push(Step {
                number,
                title: title.into(),
                text: text.into(),
                parts,
            });
        };
        let text = |name: &str, what: &str| Part::Text(name.into(), what.into());
        let note = |what: &str| Part::Note(what.into());
        let picture = |line: &str| Part::Bar {
            text: line.into(),
            background: rgb(o.background),
            color: rgb(o.text),
            stripe: rgb(o.accent),
        };

        step(
            1,
            "Welcome to SlickClock",
            "It adds two things to Windows. The next pages set them up, and you can turn either one off.",
            vec![
                Part::Clock,
                text(
                    "A clock that shows the week",
                    "It takes the place of the Windows clock on your taskbar, with the time and date the way you like them.",
                ),
                picture("mail"),
                text(
                    "A bar that opens things",
                    &format!(
                        "Press {}, type a short word such as mail, and press Enter. It opens the program, folder or website that you gave that word.",
                        o.hotkey
                    ),
                ),
            ],
        );
        step(
            2,
            "Your clock",
            "It shows the week, which the Windows clock cannot. Turn it off, and the Windows clock is back.",
            vec![
                Part::Clock,
                Part::Row(switch(set(CLOCK, "Taskbar clock", "", None), clock)),
                Part::Questions,
                note("Later, in Settings: font, colors and position."),
            ],
        );
        if clock {
            step(
                2,
                "When you click the clock",
                "A calendar with week numbers can pop up above it, like this. Select a day and press Ctrl+C to copy its date, or click elsewhere to close it.",
                vec![
                    Part::Calendar,
                    note("Later, in Settings: spacing and colors."),
                ],
            );
        }
        let mut parts = vec![
            picture(if o.auto_hide {
                "mail"
            } else {
                "21:05   Tue 13 Oct   cpu 2%"
            }),
            Part::Row(switch(set(BAR, "Command bar", "", Some('c')), bar)),
            Part::Row(self.hotkey(BAR_KEY, "Hotkey", "", "hotkey", &o.hotkey, bar)),
            Part::Row(switch(
                Setting {
                    enabled: bar,
                    ..set(
                        STAY,
                        "Show the time and CPU",
                        "When off, the bar is hidden until you press its hotkey.",
                        Some('s'),
                    )
                },
                !o.auto_hide,
            )),
        ];
        if self.slickrun {
            parts.push(Part::Row(Row::Button {
                of: Setting {
                    enabled: bar,
                    ..set(
                        IMPORT,
                        "Words from SlickRun",
                        "Bring your own words over.",
                        Some('i'),
                    )
                },
                label: "Import\u{2026}".into(),
            }));
        }
        parts.push(note(
            "Later, in Settings: your words, and how the bar looks.",
        ));
        step(
            3,
            "The command bar",
            "Give a program, folder or website a short word. Type it in the bar and press Enter.",
            parts,
        );

        let tips = [
            (
                clock,
                "A second time zone",
                "Show the time somewhere else beside your own: 21:05 / NYC 15:05.",
            ),
            (clock, "The full date", "Point at the clock to see it."),
            (
                bar,
                "Copy a date",
                "Type cal in the bar, select a day and press Ctrl+C.",
            ),
            (
                bar,
                "Calculator",
                "Type =12*34 in the bar. Ctrl+C copies the answer.",
            ),
            (
                bar,
                "Drop to add",
                "Drop a file or link on the bar to make a word for it.",
            ),
            (bar, "Countdown", "The bar can count the days to a date."),
            (
                bar,
                "More than opening",
                "A word can also put the computer to sleep, or run other words.",
            ),
        ];
        let tips: Vec<_> = tips
            .into_iter()
            .filter(|t| t.0)
            .map(|t| (t.1.into(), t.2.into()))
            .collect();
        let about = if tips.is_empty() {
            "Turn on the clock or the command bar to use SlickClock."
        } else {
            "A few things you may like later. Help in Settings explains them all."
        };
        let mut parts = vec![Part::Tips(tips)];
        if bar {
            let hint = format!(
                "A notepad that saves as you type. Press {} to open it.",
                o.notes_hotkey
            );
            parts.push(Part::Row(switch(
                set(NOTES, "Notes", &hint, Some('o')),
                o.notes,
            )));
        }
        step(4, "Also nice to know", about, parts);

        let click = if bar {
            "Click it for the command bar, or right-click it for Settings."
        } else {
            "Right-click it for Settings."
        };
        let links = [
            (
                clock,
                "Clock",
                "Font, colors, tooltip and a second time zone",
                Page::Clock,
            ),
            (
                clock,
                "Position",
                "Other displays, the left side, or a second clock",
                Page::Position,
            ),
            (
                bar,
                "Words",
                "Add your own words for the command bar",
                Page::Container(WORDS_PAGE),
            ),
            (
                true,
                "Help",
                "Format codes, commands and keys",
                Page::Container(HELP_PAGE),
            ),
        ];
        let mut parts = vec![Part::Startup, text("There is more in Settings", "")];
        parts.extend(
            links
                .into_iter()
                .filter(|l| l.0)
                .map(|(_, title, hint, to)| Part::Link {
                    title: title.into(),
                    hint: hint.into(),
                    to,
                }),
        );
        parts.push(note("You can open this guide again from the General page."));
        step(
            5,
            "Ready",
            &format!(
                "SlickClock's icon is at the right of the taskbar, maybe behind the small arrow there. {click}"
            ),
            parts,
        );
        Guide {
            steps,
            of: 5,
            fresh: self.fresh,
        }
    }

    /// SlickClock's rows on the Clock page, below the clock's own.
    fn clock_rows(&self) -> Vec<Row> {
        let (on, ahead) = self.chime;
        let text = self.ahead.clone().unwrap_or_else(|| ahead.to_string());
        let message = if minutes(&text).is_some() {
            String::new()
        } else {
            "Not saved. Use a number from 0 to 59.".into()
        };
        vec![
            switch(
                set(
                    CLOCK_OPENS_BAR,
                    "Open the command bar when I click the clock",
                    "When the command bar is off, the clock uses the click action on the Calendar page.",
                    None,
                ),
                self.clock_opens_bar,
            ),
            Row::Heading("Chime".into()),
            switch(
                set(
                    CHIME,
                    "Hourly chime",
                    "A short sound every hour, also with the taskbar clock off.",
                    None,
                ),
                on,
            ),
            Row::Text {
                of: Setting {
                    enabled: on,
                    ..set(
                        CHIME_AHEAD,
                        "Minutes early",
                        "0 sounds on the hour, 5 sounds at five to.",
                        None,
                    )
                },
                text,
                wide: false,
                message,
            },
        ]
    }

    fn hotkey(
        &self,
        id: u16,
        title: &str,
        hint: &str,
        key: &'static str,
        value: &str,
        enabled: bool,
    ) -> Row {
        let text = self.text(key, value);
        let message = if valid(key, text.trim()) {
            String::new()
        } else {
            "Not saved yet. Use a function key, or a letter, digit or other key with Win, Ctrl or Alt.".into()
        };
        Row::Text {
            of: Setting {
                enabled,
                ..set(id, title, hint, Some('h'))
            },
            text,
            wide: false,
            message,
        }
    }

    fn changed(&mut self, change: Change) -> Option<Ask> {
        // What was typed belongs to the word that was on the page then.
        if !matches!(change, Change::Text { .. }) {
            self.flush();
        }
        let o = self.wanted();
        let flag = |on: bool| if on { "1" } else { "0" }.to_owned();
        let option = match change {
            Change::Switch { id: CLOCK, on } => {
                // Show it at once. The main thread corrects it if it turns out otherwise.
                self.on.clock = on;
                return Some(Ask::Clock(on));
            }
            Change::Switch { id: BAR, on } => {
                self.on.bar = on;
                return Some(Ask::Bar(on));
            }
            Change::Switch {
                id: CLOCK_OPENS_BAR,
                on,
            } => {
                self.clock_opens_bar = on;
                return Some(Ask::ClockOpensBar(on));
            }
            Change::Switch { id: CHIME, on } => {
                self.chime.0 = on;
                return Some(Ask::Chime {
                    on,
                    ahead: self.chime.1,
                });
            }
            Change::Switch { id, on } => match id {
                STAY => ("auto_hide", flag(!on)),
                TOP => ("stay_on_top", flag(on)),
                LOCKED => ("locked", flag(on)),
                TEXT_ONLY => ("text_only", flag(on)),
                GHOST => ("ghost", flag(on)),
                POINTER => ("chase_cursor", flag(on)),
                ALT_TAB => ("allow_alt_tab", flag(on)),
                TAKE => ("take_hotkey", flag(on)),
                NOTES => ("jot", flag(on)),
                HISTORY => (
                    "suggest",
                    sources(Sources {
                        history: on,
                        ..o.suggest
                    }),
                ),
                WORDS => (
                    "suggest",
                    sources(Sources {
                        words: on,
                        ..o.suggest
                    }),
                ),
                COMMANDS => (
                    "suggest",
                    sources(Sources {
                        commands: on,
                        ..o.suggest
                    }),
                ),
                FILES => (
                    "suggest",
                    sources(Sources {
                        files: on,
                        ..o.suggest
                    }),
                ),
                _ => return None,
            },
            Change::Choice { id: WINDOW, index } => {
                self.draft.now.show = [Show::Normal, Show::Minimized, Show::Maximized]
                    .get(index)
                    .copied()?;
                return Some(Ask::SaveSoon);
            }
            Change::Choice { id: ADMIN, index } => {
                self.draft.now.set_run_as(index == 1, index == 2);
                return Some(Ask::SaveSoon);
            }
            Change::Choice { id, index } => {
                // The entries are what the option holds, a percentage without its sign.
                let choices = self.bar_page().into_iter().find_map(|row| match row {
                    Row::Choice { of, choices, .. } if of.id == id => Some(choices),
                    _ => None,
                })?;
                let value = choices.get(index)?.trim_end_matches('%').to_owned();
                match id {
                    FONT => ("font", value),
                    SIZE => ("font_size", value),
                    OPACITY => ("opacity", value),
                    IDLE_OPACITY => ("idle_opacity", value),
                    _ => return None,
                }
            }
            Change::Color { id, color: c } => {
                let value = format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b);
                match id {
                    BACKGROUND => ("background", value),
                    TEXT => ("text", value),
                    ACCENT => ("accent", value),
                    _ => return None,
                }
            }
            Change::Text {
                id: CHIME_AHEAD,
                text,
            } => {
                let ahead = minutes(&text);
                // Kept as typed, so that the field is not rewritten under the person's hands.
                self.ahead = Some(text);
                self.chime.1 = ahead?;
                return Some(Ask::Chime {
                    on: self.chime.0,
                    ahead: self.chime.1,
                });
            }
            Change::Text { id, text } => match id {
                BAR_KEY => ("hotkey", text),
                NOTES_KEY => ("jot_hotkey", text),
                IDLE => ("idle", text),
                ENDINGS => ("web_extensions", text),
                FIND => {
                    self.find = text;
                    return None;
                }
                FIND_HELP => {
                    self.find_help = text;
                    return None;
                }
                _ => {
                    let w = &mut self.draft.now;
                    *match id {
                        NAME => &mut w.name,
                        TARGET => &mut w.target,
                        PARAMS => &mut w.params,
                        DIR => &mut w.dir,
                        NOTE => &mut w.notes,
                        _ => return None,
                    } = text;
                    return Some(Ask::SaveSoon);
                }
            },
            Change::Press { id } => {
                let name = self
                    .draft
                    .old()
                    .and_then(|w| w.aliases().next().map(str::to_owned));
                return Some(match id {
                    ALL => {
                        self.open = false;
                        return None;
                    }
                    ALL_HELP => {
                        self.topic_open = false;
                        return None;
                    }
                    TOPIC..=LAST_TOPIC => {
                        self.topic = usize::from(id - TOPIC);
                        self.topic_open = true;
                        return None;
                    }
                    NEW => Ask::Go(self.add(Draft::default())),
                    ITEM.. => {
                        self.draft = Draft::of(self.words.get(usize::from(id - ITEM))?.clone());
                        self.new = false;
                        self.open = true;
                        return None;
                    }
                    BROWSE => Ask::Browse,
                    FROM => Ask::FromProgram,
                    TRY => Ask::Line(name?),
                    CLONE => {
                        let mut copy = self.draft.now.clone();
                        copy.name.clear();
                        // Two words with one ID would confuse the next import.
                        copy.extra.retain(|(k, _)| !k.eq_ignore_ascii_case("guid"));
                        Ask::Go(self.add(Draft::new(copy)))
                    }
                    COPY => Ask::Copy(blurt::words::serialize(std::slice::from_ref(
                        self.draft.old()?,
                    ))),
                    DELETE => Ask::Delete(name?),
                    CLEAR => Ask::ClearHistory,
                    OPEN_NOTES => Ask::Line("jot".into()),
                    NOTES_FILE => Ask::MoveNotes { usual: false },
                    USUAL_FILE => Ask::MoveNotes { usual: true },
                    IMPORT => Ask::Line("import".into()),
                    EXPORT if self.find.trim().is_empty() => Ask::Line("export".into()),
                    EXPORT => Ask::ExportListed,
                    _ => return None,
                });
            }
        };
        self.typed.insert(option.0, option.1);
        Some(Ask::SaveSoon)
    }
}

/// Every option with a row here, as `Config::set` takes it.
fn values(o: &Config) -> Vec<(&'static str, String)> {
    let flag = |on: bool| if on { "1" } else { "0" }.to_owned();
    let color = |c: u32| format!("#{c:06X}");
    vec![
        ("hotkey", o.hotkey.clone()),
        ("jot", flag(o.notes)),
        ("jot_hotkey", o.notes_hotkey.clone()),
        ("font", o.font.clone()),
        ("font_size", o.font_size.to_string()),
        ("background", color(o.background)),
        ("text", color(o.text)),
        ("accent", color(o.accent)),
        ("opacity", o.opacity.to_string()),
        ("idle_opacity", o.idle_opacity.to_string()),
        ("idle", o.idle.clone()),
        ("text_only", flag(o.text_only)),
        ("ghost", flag(o.ghost)),
        ("auto_hide", flag(o.auto_hide)),
        ("stay_on_top", flag(o.stay_on_top)),
        ("locked", flag(o.locked)),
        ("chase_cursor", flag(o.chase_cursor)),
        ("allow_alt_tab", flag(o.allow_alt_tab)),
        ("take_hotkey", flag(o.take_hotkey)),
        ("suggest", sources(o.suggest)),
        ("web_extensions", o.web_extensions.join(",")),
    ]
}

/// Whether the option can be saved like this.
fn valid(key: &str, value: &str) -> bool {
    !matches!(key, "hotkey" | "jot_hotkey") || config::hotkey(value).is_some()
}

/// Minutes before the hour, if that is what was typed.
fn minutes(text: &str) -> Option<u8> {
    text.trim().parse().ok().filter(|&m| m < 60)
}

fn run_as(w: &Word) -> &'static str {
    if w.admin {
        "Administrator"
    } else if w.other_user {
        "Another user"
    } else {
        "Current user"
    }
}

fn sources(s: Sources) -> String {
    let all = [
        (s.history, "history"),
        (s.words, "words"),
        (s.commands, "commands"),
        (s.files, "files"),
    ];
    all.iter()
        .filter(|s| s.0)
        .map(|s| s.1)
        .collect::<Vec<_>>()
        .join(", ")
}

// ---- rows ----

/// The row of the word at `at`.
fn number(at: usize) -> Option<u16> {
    u16::try_from(at).ok()?.checked_add(ITEM)
}

fn set(id: u16, title: &str, hint: &str, key: Option<char>) -> Setting {
    Setting {
        id,
        title: title.into(),
        hint: hint.into(),
        key,
        enabled: true,
    }
}
fn switch(of: Setting, on: bool) -> Row {
    Row::Switch { of, on }
}
fn text(of: Setting, text: String, wide: bool) -> Row {
    Row::Text {
        of,
        text,
        wide,
        message: String::new(),
    }
}
fn color(of: Setting, c: u32) -> Row {
    Row::Color { of, color: rgb(c) }
}
fn rgb(c: u32) -> Rgb {
    let [_, r, g, b] = c.to_be_bytes();
    Rgb::new(r, g, b)
}
fn choice<T: PartialEq>(of: Setting, all: &[T], now: &T, name: impl Fn(&T) -> String) -> Row {
    Row::Choice {
        of,
        choices: all.iter().map(name).collect(),
        selected: all.iter().position(|x| x == now),
    }
}
/// The file can hold a value that is not one of the usual ones.
fn with_current<T: Ord>(all: &mut Vec<T>, now: T) -> &[T] {
    if !all.contains(&now) {
        all.push(now);
        all.sort();
    }
    all
}

// ---- the window's side ----

pub struct Pages<F> {
    /// Hands a question to the main thread.
    pub ask: F,
}

impl<F: Fn(Ask)> Container for Pages<F> {
    fn name(&self) -> String {
        "SlickClock".into()
    }

    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }

    fn problem_url(&self) -> String {
        "https://github.com/tjorim/ElevenClock-rs/issues/new?template=command-bar.yml".into()
    }

    /// For `cal` in the command bar.
    fn opens_calendar(&self) -> bool {
        true
    }

    fn startup_value(&self) -> String {
        "SlickClock".into()
    }

    fn pages(&mut self) -> Vec<ContainerPage> {
        with(|s| {
            s.refresh();
            s.pages()
        })
    }

    fn clock_switch(&mut self) -> Option<Row> {
        Some(switch(
            set(
                CLOCK,
                "Taskbar clock",
                "When off, the Windows clock is back.",
                None,
            ),
            with(|s| s.on.clock),
        ))
    }

    fn clock_rows(&mut self) -> Vec<Row> {
        with(|s| s.clock_rows())
    }

    fn guide(&mut self) -> Option<Guide> {
        Some(with(|s| {
            s.refresh();
            s.guide()
        }))
    }

    fn guide_ended(&mut self, done: bool) {
        if done && with(|s| std::mem::take(&mut s.fresh)) {
            (self.ask)(Ask::Welcomed);
        }
    }

    fn settings_closed(&mut self) {
        with(State::closed);
        (self.ask)(Ask::Closed);
    }

    fn changed(&mut self, change: Change) {
        if let Some(ask) = with(|s| s.changed(change)) {
            (self.ask)(ask);
        }
    }
}

/// The real files.
#[cfg(all(windows, not(test)))]
mod files {
    use super::*;
    pub use blurt::win::{change_word, options, set_option};

    pub fn read_words() -> io::Result<Vec<Word>> {
        blurt::win::store().words()
    }
    pub fn words_stamp() -> Option<SystemTime> {
        blurt::win::store().words_stamp()
    }
    pub fn has_slickrun() -> bool {
        std::env::var_os("APPDATA")
            .is_some_and(|p| std::path::Path::new(&p).join("SlickRun").exists())
    }
    pub fn fonts() -> Vec<String> {
        clock_windows::render::font_families()
    }
    pub fn clear_history() -> io::Result<()> {
        blurt::win::clear_history()
    }
}

/// Files that only exist while a test runs, one set for each thread.
#[cfg(any(not(windows), test))]
mod files {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        pub static OPTIONS: RefCell<Config> = RefCell::default();
        pub static LIST: RefCell<Vec<Word>> = RefCell::default();
        /// Changes with every write, once it is there.
        pub static STAMP: RefCell<Option<SystemTime>> = RefCell::default();
        pub static BROKEN: RefCell<bool> = RefCell::default();
        pub static HISTORY: RefCell<String> = RefCell::new("np".into());
    }
    fn write() -> io::Result<()> {
        if BROKEN.with_borrow(|b| *b) {
            Err(io::Error::other("Disk full."))
        } else {
            Ok(())
        }
    }
    pub fn options() -> io::Result<Config> {
        Ok(OPTIONS.with_borrow(Config::clone))
    }
    pub fn set_option(key: &str, value: &str) -> io::Result<()> {
        write()?;
        OPTIONS.with_borrow_mut(|o| o.set(key, value));
        Ok(())
    }
    pub fn read_words() -> io::Result<Vec<Word>> {
        Ok(LIST.with_borrow(Vec::clone))
    }
    pub fn change_word(old: Option<&Word>, new: Option<Word>) -> io::Result<()> {
        write()?;
        let list = blurt::words::change(read_words()?, old, new).ok_or(io::ErrorKind::NotFound)?;
        set_words(list);
        Ok(())
    }
    pub fn set_words(list: Vec<Word>) {
        LIST.set(list);
        STAMP.with_borrow_mut(|s| *s = s.map(|s| s + Duration::from_secs(1)));
    }
    pub fn words_stamp() -> Option<SystemTime> {
        STAMP.with_borrow(|s| *s)
    }
    pub fn has_slickrun() -> bool {
        true
    }
    pub fn fonts() -> Vec<String> {
        vec!["Arial".into(), "Segoe UI".into()]
    }
    pub fn clear_history() -> io::Result<()> {
        write()?;
        HISTORY.set(String::new());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files::{BROKEN, LIST as FILE, OPTIONS};

    fn state(ini: &str, words: &str) -> State {
        OPTIONS.set(Config::parse(ini));
        FILE.set(blurt::words::parse(words));
        BROKEN.set(false);
        let mut s = State {
            on: Shown {
                clock: true,
                bar: true,
            },
            ..State::default()
        };
        s.refresh();
        s
    }
    fn again(s: &mut State) {
        s.read = None;
        s.refresh();
    }
    fn typed(s: &mut State, id: u16, text: &str) {
        assert_eq!(
            s.changed(Change::Text {
                id,
                text: text.into()
            }),
            Some(Ask::SaveSoon)
        );
    }
    fn find(s: &State, id: u16) -> Row {
        let all = s.pages().into_iter().flat_map(|p| p.rows);
        all.into_iter()
            .find(|r| r.settings().iter().any(|of| of.id == id))
            .unwrap()
    }
    fn field(s: &State, id: u16) -> (String, String) {
        match find(s, id) {
            Row::Text { text, message, .. } => (text, message),
            other => panic!("{other:?}"),
        }
    }
    /// Do this with `s` as the state that the threads share.
    fn shared_state<R>(s: State, f: impl FnOnce() -> R) -> (State, R) {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        *STATE.lock().unwrap() = Some(s);
        let r = f();
        (STATE.lock().unwrap().take().unwrap(), r)
    }
    const TWO: &str = "[np]\nFilename=notepad.exe\n[calc]\nFilename=calc.exe";

    #[test]
    fn rows_have_their_own_numbers_and_letters() {
        let pages = state("", TWO).pages();
        let mut ids = vec![CLOCK];
        for page in pages {
            // The window's own: Reset, Cancel, Apply and Exit.
            let mut keys = vec!['r', 'c', 'a', 'x'];
            for of in page.list.iter().flat_map(|l| {
                [&l.search, &l.back]
                    .into_iter()
                    .chain(&l.buttons)
                    .chain(&l.entries)
            }) {
                assert!(!ids.contains(&of.id), "{}", of.id);
                ids.push(of.id);
                let Some(key) = of.key else { continue };
                assert!(
                    !keys.contains(&key) && of.title.to_lowercase().contains(key),
                    "{key} in {}",
                    of.title
                );
                keys.push(key);
            }
            for row in &page.rows {
                for of in row.settings() {
                    assert!(!ids.contains(&of.id), "{}", of.id);
                    ids.push(of.id);
                    assert_eq!(
                        of.id < clock_windows::container::TEXT_ROWS,
                        matches!(row, Row::Text { .. })
                    );
                    let Some(key) = of.key else { continue };
                    assert!(!keys.contains(&key), "{}: {key} twice", page.title);
                    keys.push(key);
                    let shown = if let Row::Button { label, .. } = row {
                        label
                    } else {
                        &of.title
                    };
                    assert!(shown.to_lowercase().contains(key), "{key} in {shown}");
                }
            }
        }
    }

    #[test]
    fn the_guide_is_about_the_parts_that_are_on() {
        let mut s = state("auto_hide=1\njot=0\n", TWO);
        let titles = |s: &State| {
            s.guide()
                .steps
                .iter()
                .map(|s| (s.number, s.title.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            titles(&s).iter().map(|t| t.0).collect::<Vec<_>>(),
            [1, 2, 2, 3, 4, 5]
        );
        let links = |s: &State| {
            let parts = s.guide().steps.into_iter().flat_map(|s| s.parts);
            parts
                .filter_map(|p| {
                    if let Part::Link { to, .. } = p {
                        Some(to)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            links(&s),
            [
                Page::Clock,
                Page::Position,
                Page::Container(1),
                Page::Container(3)
            ]
        );
        let pages = s.pages();
        assert_eq!(
            (pages[1].title.as_str(), pages[3].title.as_str()),
            ("Words", "Help")
        );
        // Its rows are the ones of the pages, and each letter is used once on a page: Back and Next have two.
        for step in s.guide().steps {
            let mut keys = vec!['b', 'n'];
            for part in &step.parts {
                match part {
                    Part::Row(row) => {
                        let of = &row.settings()[0];
                        assert!(
                            [CLOCK, IMPORT].contains(&of.id)
                                || std::mem::discriminant(&find(&s, of.id))
                                    == std::mem::discriminant(row)
                        );
                        let Some(key) = of.key else { continue };
                        let shown = if let Row::Button { label, .. } = row {
                            label
                        } else {
                            &of.title
                        };
                        assert!(
                            !keys.contains(&key) && shown.to_lowercase().contains(key),
                            "{key} in {shown}"
                        );
                        keys.push(key);
                    }
                    Part::Questions => keys.extend(['t', 'o', 'w', 'd', 'e', 'i', 'f']),
                    _ => {}
                }
            }
        }
        let import = |s: &State| {
            s.guide()
                .steps
                .iter()
                .flat_map(|s| &s.parts)
                .any(|p| matches!(p, Part::Row(row) if row.settings()[0].id == IMPORT))
        };
        assert!(import(&s));
        s.slickrun = false;
        assert!(!import(&s));
        assert_eq!(
            s.changed(Change::Switch {
                id: NOTES,
                on: true
            }),
            Some(Ask::SaveSoon)
        );
        assert!(s.wanted().notes);
        s.on = Shown {
            clock: false,
            bar: false,
        };
        assert_eq!(titles(&s).len(), 5);
        assert_eq!(links(&s), [Page::Container(3)]);
        assert!(s.guide().steps[3].text.starts_with("Turn on"));
    }

    #[test]
    fn options_are_saved_when_typing_stops() {
        let mut s = state("font=Odd One\n", "");
        typed(&mut s, BAR_KEY, "Alt+");
        // Not a hotkey yet: say so, keep the text, save nothing.
        assert!(s.flush());
        assert_eq!(field(&s, BAR_KEY).0, "Alt+");
        assert!(!field(&s, BAR_KEY).1.is_empty());
        assert_eq!(files::options().unwrap().hotkey, "Win+Q");
        typed(&mut s, BAR_KEY, "Alt+K ");
        assert!(s.flush());
        assert_eq!(files::options().unwrap().hotkey, "Alt+K");
        again(&mut s);
        // The space stays in the field while it is there.
        assert_eq!(field(&s, BAR_KEY), ("Alt+K ".into(), String::new()));
        assert_eq!(files::options().unwrap().font, "Odd One");
        // From elsewhere, meanwhile.
        files::set_option("hotkey", "F12").unwrap();
        again(&mut s);
        assert_eq!(field(&s, BAR_KEY).0, "F12");
    }

    #[test]
    fn every_switch_choice_and_color_reaches_the_file_and_shows_at_once() {
        let mut s = state("font=Odd One\nopacity=55\n", "");
        let before = files::options().unwrap();
        for page in s.pages() {
            for row in page.rows {
                let change = match &row {
                    Row::Switch { of, on } if of.id != BAR => Change::Switch { id: of.id, on: !on },
                    Row::Choice { of, selected, .. } if ![WINDOW, ADMIN].contains(&of.id) => {
                        assert!(selected.is_some(), "{}", of.title);
                        Change::Choice {
                            id: of.id,
                            index: usize::from(*selected == Some(0)),
                        }
                    }
                    Row::Color { of, .. } => Change::Color {
                        id: of.id,
                        color: Rgb::new(1, 2, 3),
                    },
                    _ => continue,
                };
                let id = row.settings()[0].id;
                let was = files::options().unwrap();
                assert_eq!(s.changed(change), Some(Ask::SaveSoon));
                assert_ne!(find(&s, id), row, "{id} shows at once");
                assert!(s.flush());
                assert_ne!(files::options().unwrap(), was, "{id} is saved");
                again(&mut s);
                assert_ne!(find(&s, id), row, "{id} after reading it back");
            }
        }
        let after = files::options().unwrap();
        assert!(after.auto_hide && !after.notes && after.background == 0x010203);
        assert!(after.allow_alt_tab);
        assert_eq!((after.hotkey, after.idle), (before.hotkey, before.idle));
    }

    #[test]
    fn alt_tab_is_off_until_the_switch_is_turned_on() {
        let mut s = state("", "");
        assert!(!files::options().unwrap().allow_alt_tab);
        assert!(matches!(find(&s, ALT_TAB), Row::Switch { on: false, .. }));
        assert_eq!(
            s.changed(Change::Switch {
                id: ALT_TAB,
                on: true
            }),
            Some(Ask::SaveSoon)
        );
        assert!(matches!(find(&s, ALT_TAB), Row::Switch { on: true, .. }));
        assert!(s.flush());
        assert!(files::options().unwrap().allow_alt_tab);
        again(&mut s);
        assert!(matches!(find(&s, ALT_TAB), Row::Switch { on: true, .. }));
    }

    #[test]
    fn turning_administrator_off_drops_slickruns_key() {
        let mut s = state("", "[np]\nFilename=notepad.exe\nUseRunAs=-1");
        s.changed(Change::Press { id: ITEM });
        assert!(matches!(
            find(&s, ADMIN),
            Row::Choice {
                selected: Some(1),
                ..
            }
        ));
        assert_eq!(
            s.changed(Change::Choice {
                id: ADMIN,
                index: 0
            }),
            Some(Ask::SaveSoon)
        );
        assert!(s.flush());
        FILE.with_borrow(|w| {
            assert!(!w[0].admin);
            assert!(
                w[0].extra
                    .iter()
                    .all(|(k, _)| !k.eq_ignore_ascii_case("UseRunAs"))
            );
        });
        let pack = blurt::words::serialize(&FILE.with_borrow(Vec::clone));
        assert!(!blurt::words::parse(&pack)[0].admin);
    }

    #[test]
    fn another_user_survives_export_and_import() {
        let mut s = state("", "[np]\nFilename=notepad.exe\nRunAsAny=-1");
        s.changed(Change::Press { id: ITEM });
        assert!(matches!(
            find(&s, ADMIN),
            Row::Choice {
                selected: Some(2),
                ..
            }
        ));
        assert!(s.flush());
        let pack = blurt::words::serialize(&FILE.with_borrow(Vec::clone));
        let again = blurt::words::parse(&pack);
        assert!(again[0].other_user && !again[0].admin);
        assert_eq!(
            s.changed(Change::Choice {
                id: ADMIN,
                index: 1
            }),
            Some(Ask::SaveSoon)
        );
        assert!(s.flush());
        FILE.with_borrow(|w| assert!(w[0].admin && !w[0].other_user));
    }

    #[test]
    fn a_saved_word_can_be_copied_as_qrs_text() {
        let mut s = state("", "[np]\nFilename=notepad.exe\nNotes=Editor\nGUID={1}");
        s.changed(Change::Press { id: ITEM });
        let button = |s: &State, id| {
            s.word_page()
                .into_iter()
                .find_map(|row| match row {
                    Row::Buttons(all) => all.into_iter().find(|of| of.id == id),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(
            [CLONE, COPY, DELETE].map(|id| (button(&s, id).title, button(&s, id).enabled)),
            [
                ("Clone word".into(), true),
                ("Copy as text".into(), true),
                ("Delete word\u{2026}".into(), true)
            ]
        );
        let word = s.draft.old().unwrap().clone();
        let pack = blurt::words::serialize(std::slice::from_ref(&word));
        assert_eq!(
            s.changed(Change::Press { id: COPY }),
            Some(Ask::Copy(pack.clone()))
        );
        assert_eq!(blurt::words::parse(&pack), vec![word]);
        typed(&mut s, NOTE, "Plain text");
        let Some(Ask::Copy(pack)) = s.changed(Change::Press { id: COPY }) else {
            panic!("copy")
        };
        assert!(pack.contains("Notes=\"Plain text\""));
        assert_eq!(blurt::words::parse(&pack)[0].notes, "Plain text");
        s.changed(Change::Press { id: NEW });
        assert!(!button(&s, COPY).enabled);
        assert_eq!(s.changed(Change::Press { id: COPY }), None);
    }

    #[test]
    fn a_clone_is_a_new_word_without_the_name_or_id() {
        let mut s = state(
            "",
            "[g]\nFilename=https://x/?q=$W$\nGUID={1}\nNotes=Search\nBlurtAdmin=1",
        );
        s.changed(Change::Press { id: ITEM });
        assert_eq!(
            s.changed(Change::Press { id: CLONE }),
            Some(Ask::Go(Place {
                page: WORDS_PAGE,
                field: NAME
            }))
        );
        again(&mut s);
        assert_eq!(
            (
                field(&s, NAME).0.as_str(),
                field(&s, TARGET).0.as_str(),
                field(&s, NOTE).0.as_str()
            ),
            ("", "https://x/?q=$W$", "Search")
        );
        assert!(matches!(
            find(&s, ADMIN),
            Row::Choice {
                selected: Some(1),
                ..
            }
        ));
        typed(&mut s, NAME, "web");
        typed(&mut s, NOTE, "Look up");
        assert!(s.flush());
        FILE.with_borrow(|w| {
            assert_eq!(w.len(), 2);
            assert_eq!(
                (w[0].name.as_str(), w[0].notes.as_str(), w[0].guid()),
                ("g", "Search", Some("{1}"))
            );
            assert_eq!(
                (
                    w[1].name.as_str(),
                    w[1].notes.as_str(),
                    w[1].guid(),
                    w[1].admin
                ),
                ("web", "Look up", None, true)
            );
        });
    }

    #[test]
    fn a_word_can_be_shown_to_change_it() {
        let mut s = state("", TWO);
        s.find = "calc".into();
        let word = FILE
            .with_borrow(|w| w.iter().find(|w| w.name == "np").cloned())
            .unwrap();
        assert_eq!(
            s.edit(word),
            Place {
                page: WORDS_PAGE,
                field: NAME
            }
        );
        again(&mut s);
        assert!(s.list().open && s.list().text.is_empty());
        assert_eq!(field(&s, NAME).0, "np");
    }

    #[test]
    fn what_is_kept_of_the_words_is_never_out_of_date() {
        // As with real files: only read again after a change.
        files::STAMP.set(Some(SystemTime::UNIX_EPOCH));
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut any = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 20) as usize % n
        };
        const TEXTS: [&str; 10] = ["", "a", "A", "b", "ab", "a,b", "B, c", " c", "same", "zz"];
        let mut s = state("", TWO);
        let (mut shared, mut narrowed) = (0, 0);
        for _ in 0..5000 {
            let text = TEXTS[any(TEXTS.len())].to_owned();
            let word = Word {
                name: text.clone(),
                target: "x".into(),
                notes: TEXTS[any(TEXTS.len())].into(),
                ..Word::default()
            };
            match any(16) {
                0..=2 => drop(s.changed(Change::Text { id: FIND, text })),
                3..=5 => drop(s.changed(Change::Text {
                    id: [NAME, TARGET, NOTE][any(3)],
                    text,
                })),
                6..=7 => drop(s.changed(Change::Press {
                    id: ITEM + any(6) as u16,
                })),
                8 => drop(s.changed(Change::Press {
                    id: [NEW, CLONE, ALL][any(3)],
                })),
                9 => drop(s.add(Draft::new(word))),
                10 => {
                    let at = any(s.words.len().max(1));
                    if let Some(w) = s.words.get(at).cloned() {
                        s.edit(w);
                    }
                }
                11 => {
                    s = shared_state(s, delete).0;
                }
                // The file is changed elsewhere: one word more, or all others.
                12 => files::change_word(None, Some(word)).unwrap(),
                13 => files::set_words(
                    (0..any(8))
                        .map(|i| Word {
                            name: TEXTS[any(TEXTS.len())].into(),
                            target: format!("{i}"),
                            ..Word::default()
                        })
                        .collect(),
                ),
                14 => s.on.bar = !s.on.bar,
                _ => drop(s.all_words()),
            }
            // The pages are also asked for before the file is read again.
            if any(2) == 0 {
                again(&mut s);
                assert_eq!(s.words[..], FILE.with_borrow(Vec::clone));
            }
            let pages = s.pages();
            let listed = s.words.matching(&s.find);
            let fresh = Library::new(s.words.to_vec());
            let kept = std::mem::replace(&mut s.words, fresh);
            assert_eq!((pages, listed), (s.pages(), s.words.matching(&s.find)));
            s.words = kept;
            shared += usize::from(!s.words.taken(&s.draft.now, s.selected()).is_empty());
            narrowed += usize::from((1..s.words.len()).contains(&s.words.matching(&s.find).len()));
        }
        assert!(shared > 500 && narrowed > 500, "{shared} {narrowed}");
    }

    #[test]
    fn a_word_that_could_not_be_saved_outlives_the_window() {
        files::STAMP.set(Some(SystemTime::UNIX_EPOCH));
        let mut s = state("", TWO);
        for new in [false, true] {
            s.changed(Change::Press {
                id: if new { NEW } else { ITEM },
            });
            typed(&mut s, NAME, "mine");
            typed(&mut s, TARGET, if new { "new.exe" } else { "changed.exe" });
            BROKEN.set(true);
            assert!(!s.flush());
            s.closed();
            assert!(s.words.is_empty() && s.fonts.is_empty());
            // Also when nobody opens the window again.
            assert!(!s.flush());
            s.refresh();
            assert_eq!(
                (field(&s, NAME).0.as_str(), s.new, s.trouble.is_empty()),
                ("mine", new, false)
            );
            s.closed();
            BROKEN.set(false);
            assert!(s.flush());
        }
        let all = FILE.with_borrow(|w| {
            w.iter()
                .map(|w| format!("{}={}", w.name, w.target))
                .collect::<Vec<_>>()
        });
        assert_eq!(all, ["mine=changed.exe", "calc=calc.exe", "mine=new.exe"]);
    }

    #[test]
    fn every_close_of_the_window_is_told_once() {
        let asks = std::cell::RefCell::new(Vec::new());
        let mut pages = Pages {
            ask: |ask| asks.borrow_mut().push(ask),
        };
        let (s, ()) = shared_state(state("", TWO), || {
            for _ in 0..2 {
                pages.settings_closed();
                assert_eq!(asks.take(), [Ask::Closed]);
                assert!(!pages.pages().is_empty() && asks.take().is_empty());
            }
            pages.settings_closed();
        });
        assert!(s.words.is_empty());
    }

    #[test]
    fn closing_the_window_changes_nothing_that_shows_or_is_saved() {
        const TEXTS: [&str; 6] = ["", "a", "B,a", "b", "same", "zz"];
        let run = |seed: u64, closing: bool| {
            files::STAMP.set(Some(SystemTime::UNIX_EPOCH));
            let mut s = state("", TWO);
            let mut random = seed * 2 + 1;
            let mut any = move |n: usize| {
                random = random
                    .wrapping_mul(0x5851_F42D_4C95_7F2D)
                    .wrapping_add(0x1405_7B7E_F767_814F);
                (random >> 40) as usize % n
            };
            let mut seen = Vec::new();
            for _ in 0..60 {
                let text = TEXTS[any(TEXTS.len())].to_owned();
                let op = any(10);
                // Someone clicks what they see, so the window has read the words. It can be gone before the answer.
                if (4..8).contains(&op) {
                    again(&mut s);
                }
                if any(3) == 0 && closing && op != 4 {
                    s.closed();
                }
                match op {
                    0 => drop(s.changed(Change::Text { id: FIND, text })),
                    1..=3 => drop(s.changed(Change::Text {
                        id: [NAME, TARGET, NOTE][any(3)],
                        text,
                    })),
                    4 => drop(s.changed(Change::Press {
                        id: ITEM + any(4) as u16,
                    })),
                    5 => drop(s.changed(Change::Press {
                        id: [NEW, CLONE, ALL][any(3)],
                    })),
                    6 => s = shared_state(s, delete).0,
                    7 => {
                        let (back, words) = shared_state(s, listed_words);
                        s = back;
                        seen.push(format!("{words:?}"));
                    }
                    8 => files::change_word(
                        None,
                        Some(Word {
                            name: text,
                            target: "x".into(),
                            ..Word::default()
                        }),
                    )
                    .unwrap_or_default(),
                    _ => {
                        BROKEN.set(any(2) == 0);
                        s.flush();
                    }
                }
                if any(2) == 0 {
                    again(&mut s);
                    seen.push(format!(
                        "{:?} {:?}",
                        s.pages(),
                        FILE.with_borrow(Vec::clone)
                    ));
                }
            }
            seen
        };
        for seed in 0..100 {
            assert_eq!(run(seed, true), run(seed, false), "{seed}");
        }
    }

    #[test]
    fn a_word_is_picked_changed_added_and_removed() {
        let mut s = state("", TWO);
        let names = || {
            FILE.with_borrow(|w| {
                w.iter()
                    .map(|w| format!("{}={}", w.name, w.target))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        };
        let name = Some(Ask::Go(Place {
            page: WORDS_PAGE,
            field: NAME,
        }));
        // The first by name shows from the start.
        let selected = |s: &State| (s.list().selected, field(s, NAME).0);
        assert_eq!(selected(&s), (Some(ITEM + 1), "calc".into()));
        assert_eq!(s.changed(Change::Press { id: ITEM }), None);
        assert!(s.list().open);
        assert_eq!(field(&s, TARGET).0, "notepad.exe");
        typed(&mut s, NAME, "np,pad");
        // Leaving the word saves it first.
        assert_eq!(s.changed(Change::Press { id: ALL }), None);
        assert!(!s.list().open);
        assert_eq!(names(), "np,pad=notepad.exe calc=calc.exe");
        again(&mut s);
        assert_eq!(selected(&s), (Some(ITEM), "np,pad".into()));
        let list = s.list().entries;
        assert_eq!(
            (list[1].title.as_str(), list[1].hint.as_str()),
            ("np,pad", "notepad.exe")
        );
        assert_eq!(s.changed(Change::Press { id: NEW }), name);
        again(&mut s);
        assert_eq!(field(&s, NAME), (String::new(), String::new()));
        assert_eq!(s.list().selected, None);
        typed(&mut s, NAME, "w");
        assert!(s.flush() && !field(&s, TARGET).1.is_empty() && field(&s, NAME).1.is_empty());
        typed(&mut s, TARGET, "wordpad");
        assert_eq!(field(&s, TARGET).1, "");
        assert!(s.flush());
        again(&mut s);
        assert_eq!(names(), "np,pad=notepad.exe calc=calc.exe w=wordpad");
        assert_eq!(
            s.changed(Change::Press { id: TRY }),
            Some(Ask::Line("w".into()))
        );
        assert_eq!(
            s.changed(Change::Press { id: DELETE }),
            Some(Ask::Delete("w".into()))
        );
        // Changed elsewhere while it is being changed here: neither is lost.
        FILE.with_borrow_mut(|w| w[2].notes = "theirs".into());
        typed(&mut s, TARGET, "write");
        assert!(s.flush());
        assert_eq!(
            names(),
            "np,pad=notepad.exe calc=calc.exe w=wordpad w=write"
        );
    }

    #[test]
    fn words_that_share_a_name_are_marked() {
        let mut s = state("", TWO);
        let said = |s: &State| {
            if let Row::Facts(f) = &s.word_page()[1] {
                f[0].1.clone()
            } else {
                String::new()
            }
        };
        assert_eq!((s.list().note.as_str(), said(&s).as_str()), ("2 words", ""));
        s.changed(Change::Press { id: NEW });
        typed(&mut s, NAME, "Calc");
        // Said while there is still a choice, and it does not stop anyone.
        assert!(said(&s).starts_with("Another word is called"));
        typed(&mut s, TARGET, "sums");
        assert!(s.flush());
        again(&mut s);
        assert!(said(&s).contains("opens calc.exe"));
        assert_eq!(field(&s, NAME).1, "");
        let list = s.list();
        assert_eq!(list.note, "3 words, 2 share a name");
        assert_eq!(
            list.entries
                .iter()
                .filter(|e| e.hint.starts_with("Same name: calc \u{b7} "))
                .count(),
            2
        );
        typed(&mut s, NAME, "sums");
        assert_eq!(said(&s), "");
        assert!(s.flush());
        again(&mut s);
        assert_eq!(s.list().note, "3 words");
    }

    #[test]
    fn the_chime_saves_only_a_number_of_minutes_that_fits() {
        let mut s = state("", "");
        let ahead = |s: &State| {
            s.clock_rows()
                .into_iter()
                .find_map(|row| match row {
                    Row::Text {
                        of, text, message, ..
                    } if of.id == CHIME_AHEAD => Some((of.enabled, text, message.is_empty())),
                    _ => None,
                })
                .expect("minutes early row")
        };
        assert_eq!(ahead(&s), (false, "0".into(), true));
        assert_eq!(
            s.changed(Change::Switch {
                id: CHIME,
                on: true
            }),
            Some(Ask::Chime { on: true, ahead: 0 })
        );
        assert_eq!(
            s.changed(Change::Text {
                id: CHIME_AHEAD,
                text: "5".into()
            }),
            Some(Ask::Chime { on: true, ahead: 5 })
        );
        for bad in ["", "60", "-1", "five"] {
            assert_eq!(
                s.changed(Change::Text {
                    id: CHIME_AHEAD,
                    text: bad.into()
                }),
                None
            );
            assert_eq!(ahead(&s), (true, bad.into(), false));
        }
        assert_eq!(
            s.changed(Change::Switch {
                id: CHIME,
                on: false
            }),
            Some(Ask::Chime {
                on: false,
                ahead: 5
            })
        );
    }

    #[test]
    fn history_can_be_cleared_from_settings() {
        let mut s = state("", "");
        files::HISTORY.with_borrow(|h| assert_eq!(h, "np"));
        assert_eq!(
            s.changed(Change::Press { id: CLEAR }),
            Some(Ask::ClearHistory)
        );
        // The button also works while the bar is off.
        s.on.bar = false;
        assert_eq!(
            s.changed(Change::Press { id: CLEAR }),
            Some(Ask::ClearHistory)
        );
        clear_history();
        files::HISTORY.with_borrow(|h| assert!(h.is_empty()));
    }

    #[test]
    fn notes_can_be_kept_elsewhere() {
        let mut s = state("", "");
        let buttons = |s: &State| {
            s.notes_page()
                .iter()
                .filter_map(|r| {
                    if let Row::Button { of, .. } = r {
                        Some((of.id, of.hint.clone()))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(buttons(&s).len(), 2);
        assert_eq!(
            s.changed(Change::Press { id: NOTES_FILE }),
            Some(Ask::MoveNotes { usual: false })
        );
        files::set_option("notes_file", "D:\\Sync\\notes.txt").unwrap();
        again(&mut s);
        assert_eq!(buttons(&s)[1], (NOTES_FILE, "D:\\Sync\\notes.txt".into()));
        assert_eq!(buttons(&s)[2].0, USUAL_FILE);
        assert_eq!(
            s.changed(Change::Press { id: USUAL_FILE }),
            Some(Ask::MoveNotes { usual: true })
        );
    }

    #[test]
    fn typing_narrows_the_list_and_a_long_one_is_cut_short() {
        let many: String = (0..MOST + 100)
            .map(|i| format!("[w{i:04}]\nFilename=x{i}\n"))
            .collect();
        let mut s = state("", &many);
        assert_eq!(
            (s.list().entries.len(), s.list().note.as_str()),
            (MOST, "The first 1000 of 1100 words")
        );
        assert_eq!(
            s.changed(Change::Text {
                id: FIND,
                text: "W109".into()
            }),
            None
        );
        assert_eq!(
            (s.list().entries.len(), s.list().note.as_str()),
            (10, "10 of 1100 words")
        );
        assert_eq!(
            s.list()
                .buttons
                .iter()
                .find(|b| b.id == EXPORT)
                .unwrap()
                .title,
            "Export these 10 words"
        );
        assert_eq!(
            s.changed(Change::Press { id: EXPORT }),
            Some(Ask::ExportListed)
        );
        assert_eq!(s.words.matching(&s.find).len(), 10);
        // What is chosen is what is shown, and stays when the list no longer has it.
        s.changed(Change::Press {
            id: s.list().entries[3].id,
        });
        assert_eq!(field(&s, NAME).0, "w1093");
        s.changed(Change::Text {
            id: FIND,
            text: "zz".into(),
        });
        assert_eq!(
            (field(&s, NAME).0.as_str(), s.list().note.as_str()),
            ("w1093", "No word matches")
        );
        s.all_words();
        assert_eq!((s.list().entries.len(), s.list().text.as_str()), (MOST, ""));
    }

    #[test]
    fn help_shows_the_chosen_topic_or_what_was_looked_for() {
        let mut s = state("", "");
        let shown = |s: &State| {
            let page = s.help_page();
            let title = page.rows.first().map(|r| {
                if let Row::Heading(t) = r {
                    t.clone()
                } else {
                    panic!("{r:?}")
                }
            });
            (page.list.unwrap().selected, title.unwrap_or_default())
        };
        assert_eq!(shown(&s), (Some(TOPIC), "Start here".into()));
        let row =
            |title: &str| TOPIC + TOPICS.iter().position(|t| t.title == title).unwrap() as u16;
        assert_eq!(s.changed(Change::Press { id: row("Keys") }), None);
        assert_eq!(shown(&s), (Some(row("Keys")), "Keys".into()));
        assert!(s.help_page().list.unwrap().open);
        assert_eq!(
            s.changed(Change::Text {
                id: FIND_HELP,
                text: "@copy@".into()
            }),
            None
        );
        assert_eq!(shown(&s), (Some(row("Macros")), "Macros".into()));
        assert!(matches!(&s.help_page().rows[1], Row::Facts(f) if f.len() == 1));
        s.changed(Change::Text {
            id: FIND_HELP,
            text: "zzz".into(),
        });
        assert_eq!(shown(&s), (None, String::new()));
        // Back to what was chosen.
        s.changed(Change::Text {
            id: FIND_HELP,
            text: String::new(),
        });
        assert_eq!(shown(&s).1, "Keys");
    }

    #[test]
    fn no_words_and_the_first_one() {
        let mut s = state("", "");
        assert!(matches!(s.word_page().as_slice(), [Row::Heading(_)]));
        s.changed(Change::Press { id: NEW });
        again(&mut s);
        assert_eq!(field(&s, NAME).0, "");
        assert_eq!(
            s.changed(Change::Press { id: FROM }),
            Some(Ask::FromProgram)
        );
    }

    #[test]
    fn a_failure_is_shown_and_tried_again() {
        let mut s = state("", TWO);
        BROKEN.set(true);
        s.changed(Change::Press { id: ITEM + 1 });
        typed(&mut s, NAME, "sum");
        s.changed(Change::Switch { id: TOP, on: false });
        assert!(!s.flush());
        assert!(matches!(&s.pages()[1].rows[0], Row::Heading(t) if t.contains("Disk full")));
        assert!(s.list().note.contains("Disk full"));
        BROKEN.set(false);
        assert!(s.flush());
        assert!(!files::options().unwrap().stay_on_top);
        assert!(FILE.with_borrow(|w| w.iter().any(|w| w.name == "sum")));
        assert!(!matches!(&s.pages()[1].rows[0], Row::Heading(_)));
    }
}
