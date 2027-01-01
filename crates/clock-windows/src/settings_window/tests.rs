use super::{
    paint::{Align, Cmd, list_metrics, paint, paint_popup},
    scene::{
        Area, Banner, CalendarData, ClockData, Content, ControlScene, Icon, Kind, MINIMUM_SIZE,
        Measure, PREFERRED_CONTAINED_SIZE, PREFERRED_SIZE, PageData, PositionData, Scene, Scroll,
        layout,
    },
    session::{Effect, Host, Open, PreviewTaskbar, Session},
    theme::{Appearance, Chrome, SystemColors},
    view::{Act, Key, Modifiers, View, place_list},
    *,
};
use crate::{
    calendar::{
        CalendarLayout,
        themes::{self, SavedTheme, Scan, ThemeError},
    },
    container::{
        Change, Container, ContainerPage, Guide, List, Part, Row, Setting, Step, TEXT_ROWS,
    },
    preferences_store::{MemoryPreferencesStore, PreferenceSession},
    render::scale_dip,
    runtime::Diagnostics,
    settings_model::{
        ApplyHost, ApplyOutcome, ClickChoice, DATE_PART, FORMAT_PARTS, FitProblem, FitQuery,
        LayoutCheck, SettingsController, StartupAction, UNKNOWN_ZONE_MESSAGE,
    },
    startup::{Stale, StartupError, StartupState},
    support::{ClipboardError, Environment},
    template_protocol::Links,
    templates::SavedTemplate,
    theme::{Rgb, SystemAppearance},
    time_zone::Zone,
    ui::ClientRect,
};
use clock_core::Names;
use clock_core::{
    BuiltInTheme, CalendarOptions, CalendarTheme, CalendarView, CompiledFormat, FontColor,
    ShellGeneration, TextStyle, ThemeFileName, Times, ValidatedPreferences,
    design::{SharedCalendar, SharedDesign, SharedTheme},
    template::ClockTemplate,
    theme::CustomTheme,
};
use std::fmt::Write as _;
use time::OffsetDateTime;

/// Advance widths close to Segoe UI's, per font size.
struct Approximate {
    dpi: u32,
}
impl Approximate {
    fn size(&self, font: Font) -> i32 {
        scale_dip(font.size_dip(), self.dpi)
    }
    fn advance(c: char, font: Font) -> f64 {
        if font == Font::Mono {
            return 0.55;
        }
        let wide = match c {
            ' ' | '.' | ',' | ':' | ';' | '\'' | 'i' | 'l' | 'j' | 'I' => 0.26,
            'f' | 't' | 'r' | '(' | ')' | '-' => 0.35,
            'm' | 'M' | 'W' => 0.88,
            'w' => 0.72,
            '0'..='9' => 0.55,
            'A'..='Z' => 0.66,
            _ => 0.52,
        };
        if font.bold() { wide * 1.06 } else { wide }
    }
    fn wrap(&self, text: &str, font: Font, width: i32) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = String::new();
            for word in paragraph.split(' ') {
                let next = if line.is_empty() {
                    word.to_owned()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && self.width(&next, font) > width {
                    lines.push(std::mem::replace(&mut line, word.to_owned()));
                } else {
                    line = next;
                }
            }
            lines.push(line);
        }
        lines
    }
}
impl Measure for Approximate {
    fn width(&self, text: &str, font: Font) -> i32 {
        let ems: f64 = text.chars().map(|c| Self::advance(c, font)).sum();
        (ems * f64::from(self.size(font))).ceil() as i32
    }
    fn line(&self, font: Font) -> i32 {
        (self.size(font) * 4 + 2) / 3
    }
    fn block(&self, text: &str, font: Font, width: i32) -> i32 {
        self.wrap(text, font, width).len() as i32 * self.line(font)
    }
}

struct FakeHost {
    now: OffsetDateTime,
    system: SystemAppearance,
    fit: Vec<FitProblem>,
    saved: Option<Vec<SavedTemplate>>,
    applied: Vec<ValidatedPreferences>,
    exited: bool,
    checks: u32,
    startup: Option<StartupState>,
    links: Links,
    environment: Environment,
    diagnostics: Diagnostics,
    checking: bool,
    /// What the window asked for, in order.
    asked: Vec<String>,
    /// What Windows refuses to open.
    refuse: bool,
    /// The themes folder, made when first needed.
    themes: Option<tempfile::TempDir>,
    /// Stands for a themes folder that cannot be written to.
    theme_error: bool,
    /// Windows' names.
    date_names: Names,
    /// The zones of this PC, with a fixed offset in minutes each.
    zones: Vec<Zone>,
    /// The program that contains the clock.
    container: Option<FakeContainer>,
}
impl FakeHost {
    fn theme_folder(&mut self) -> &std::path::Path {
        self.themes
            .get_or_insert_with(|| tempfile::tempdir().unwrap())
            .path()
    }
    /// The files in the themes folder, by name.
    fn theme_files(&mut self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.theme_folder())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}
impl ApplyHost for FakeHost {
    fn save_theme(&mut self, theme: &CustomTheme) -> Result<SavedTheme, ThemeError> {
        if self.theme_error {
            return Err(ThemeError::NotAFile);
        }
        themes::save(self.theme_folder(), theme)
    }
    fn remove_theme(&mut self, file: &ThemeFileName) {
        std::fs::remove_file(self.theme_folder().join(file.as_str())).unwrap();
    }
}
impl Default for FakeHost {
    fn default() -> Self {
        Self {
            now: OffsetDateTime::parse(
                "2026-12-27T16:42:00+01:00",
                &time::format_description::well_known::Rfc3339,
            )
            .unwrap(),
            system: SystemAppearance::Light,
            fit: Vec::new(),
            saved: Some(vec![SavedTemplate {
                name: "Work".into(),
                link: ClockTemplate::new("%A %d", 12).unwrap().share_link(),
            }]),
            applied: Vec::new(),
            exited: false,
            checks: 0,
            startup: Some(StartupState::Off),
            links: Links::Off,
            environment: Environment::unknown(),
            diagnostics: Diagnostics {
                generation: ShellGeneration(1),
                paused: false,
                taskbars: Vec::new(),
                last_seen: Vec::new(),
                last_discovery_failure: None,
                consecutive_failures: 0,
                discovery_disabled: false,
                discovery_health: Default::default(),
                shell_running: true,
                discovery_pending: false,
                second_zone: Default::default(),
                discovery_completed: 1,
            },
            checking: false,
            asked: Vec::new(),
            refuse: false,
            themes: None,
            theme_error: false,
            date_names: crate::test_names::dutch(),
            container: None,
            zones: [
                ("UTC", "(UTC) Coordinated Universal Time", 0),
                (
                    "W. Europe Standard Time",
                    "(UTC+01:00) Amsterdam, Berlin, Bern, Rome, Stockholm, Vienna",
                    60,
                ),
                (
                    "India Standard Time",
                    "(UTC+05:30) Chennai, Kolkata, Mumbai, New Delhi",
                    330,
                ),
                ("Nepal Standard Time", "(UTC+05:45) Kathmandu", 345),
            ]
            .map(|(key, name, offset)| Zone {
                key: key.into(),
                name: name.into(),
                offset,
            })
            .into(),
        }
    }
}
impl LayoutCheck for FakeHost {
    fn date_names(&mut self) -> Names {
        self.date_names.clone()
    }
    fn check(
        &mut self,
        _: &CompiledFormat,
        _: u8,
        _: TextStyle,
        _: Option<&str>,
        _: FitQuery,
        _: Times,
    ) -> Vec<FitProblem> {
        self.checks += 1;
        self.fit.clone()
    }
    fn has_font(&mut self, family: &str) -> bool {
        family != "Missing Sans"
    }
    fn second_time(&mut self, zone: &str, at: OffsetDateTime) -> Option<OffsetDateTime> {
        let zone = self.zones.iter().find(|known| known.key == zone)?;
        Some(at.to_offset(time::UtcOffset::from_whole_seconds(zone.offset * 60).unwrap()))
    }
}
impl Host for FakeHost {
    fn time_zones(&mut self) -> Vec<Zone> {
        self.asked.push("time zones".into());
        self.zones.clone()
    }
    fn now(&mut self) -> OffsetDateTime {
        self.now
    }
    fn font_families(&mut self) -> Vec<String> {
        [
            "Arial",
            "Bahnschrift",
            "Calibri",
            "Cambria",
            "Consolas",
            "Segoe UI",
        ]
        .map(str::to_owned)
        .into()
    }
    fn preview_taskbar(&mut self) -> PreviewTaskbar {
        PreviewTaskbar {
            system: self.system,
            colors: None,
            slot: (80, 48),
        }
    }
    fn saved_clocks(&mut self) -> Option<Vec<SavedTemplate>> {
        self.saved.clone()
    }
    fn save_clock(&mut self, name: &str, clock: &ClockTemplate) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter a name.".into());
        }
        let saved = self.saved.as_mut().ok_or("unreadable")?;
        saved.retain(|s| !s.name.eq_ignore_ascii_case(name));
        saved.push(SavedTemplate {
            name: name.into(),
            link: clock.share_link(),
        });
        Ok(())
    }
    fn delete_clock(&mut self, name: &str) -> Result<(), String> {
        let saved = self.saved.as_mut().ok_or("unreadable")?;
        saved.retain(|s| s.name != name);
        Ok(())
    }
    fn themes(&mut self) -> Scan {
        self.asked.push("themes".into());
        themes::scan(self.theme_folder())
    }
    fn startup_state(&mut self) -> Option<Result<StartupState, StartupError>> {
        self.asked.push("startup state".into());
        self.startup.clone().map(Ok)
    }
    fn change_startup(&mut self, action: StartupAction) -> Result<(), StartupError> {
        self.asked.push(format!("startup {action:?}"));
        self.startup = Some(match action {
            StartupAction::Disable => StartupState::Off,
            _ => StartupState::On,
        });
        Ok(())
    }
    fn template_links(&mut self) -> Option<Links> {
        Some(self.links)
    }
    fn set_template_links(&mut self, enabled: bool) -> Option<bool> {
        self.links = if enabled { Links::On } else { Links::Off };
        Some(true)
    }
    fn environment(&mut self) -> Environment {
        self.environment.clone()
    }
    fn diagnostics(&mut self) -> Diagnostics {
        self.diagnostics.clone()
    }
    fn recent_log(&mut self) -> Vec<String> {
        self.asked.push("log".into());
        Vec::new()
    }
    fn refresh_status(&mut self) {
        self.asked.push("refresh".into());
    }
    fn restart(&mut self) {
        self.asked.push("restart".into());
    }
    fn copy(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.asked.push(format!("copy {text}"));
        Ok(())
    }
    fn open(&mut self, what: Open) -> bool {
        self.asked.push(format!("open {what:?}"));
        !self.refuse
    }
    fn check_for_updates(&mut self) -> bool {
        self.asked.push("check".into());
        self.checking = true;
        true
    }
    fn checking_for_updates(&mut self) -> bool {
        self.checking
    }
    fn applied(&mut self, preferences: ValidatedPreferences) {
        self.applied.push(preferences);
    }
    fn announcement_ended(&mut self) {
        self.asked.push("announcement ended".into());
    }
    fn exit(&mut self) {
        self.exited = true;
    }
    fn container(&mut self) -> Option<&mut dyn Container> {
        match &mut self.container {
            Some(container) => Some(container),
            None => None,
        }
    }
}

/// A program with two pages, that does what it is told unless it refuses.
struct FakeContainer {
    hotkey: String,
    tint: Rgb,
    bar: bool,
    clock: bool,
    refuse: bool,
    corner: usize,
    /// The words on the list: how many, what to look for, and which one shows.
    many: u16,
    find: String,
    chosen: Option<u16>,
    open: bool,
    asked: Vec<Change>,
    /// Nobody used the program before.
    fresh: bool,
    /// How each guide ended.
    ended: Vec<bool>,
    /// It has rows of its own on the Clock page.
    extra_rows: bool,
    chime: bool,
    ahead: String,
}
impl Default for FakeContainer {
    fn default() -> Self {
        Self {
            hotkey: "Win+Q".into(),
            tint: Rgb::new(1, 2, 3),
            bar: false,
            clock: false,
            refuse: false,
            corner: 0,
            many: 40,
            find: String::new(),
            chosen: Some(100),
            open: false,
            fresh: true,
            ended: Vec::new(),
            extra_rows: false,
            chime: false,
            ahead: "0".into(),
            asked: Vec::new(),
        }
    }
}
fn of(id: u16, title: &str, key: Option<char>, enabled: bool) -> Setting {
    Setting {
        id,
        title: title.into(),
        hint: String::new(),
        key,
        enabled,
    }
}
impl FakeContainer {
    fn words(&self) -> List {
        let entries: Vec<_> = (0..self.many)
            .map(|at| Setting {
                hint: format!("program number {at}.exe"),
                ..of(100 + at, &format!("word{at}"), None, true)
            })
            .filter(|word| word.title.contains(&self.find))
            .collect();
        List {
            search: of(TEXT_ROWS - 2, "Find a word", Some('f'), true),
            text: self.find.clone(),
            buttons: vec![
                of(8, "New word", Some('n'), true),
                of(9, "Import\u{2026}", Some('i'), true),
            ],
            note: format!("{} words", entries.len()),
            entries,
            selected: self.chosen,
            open: self.open,
            back: of(11, "Back to all words", Some('b'), true),
        }
    }
}
impl Container for FakeContainer {
    fn name(&self) -> String {
        "Desk".into()
    }
    fn version(&self) -> String {
        "7.8.9".into()
    }
    fn problem_url(&self) -> String {
        "https://example.org/desk".into()
    }
    fn opens_calendar(&self) -> bool {
        true
    }
    fn startup_value(&self) -> String {
        "Desk".into()
    }
    fn pages(&mut self) -> Vec<ContainerPage> {
        let page = |title: &str, rows| ContainerPage {
            title: title.into(),
            icon: Icon::Program,
            rows,
            list: None,
        };
        vec![
            page(
                "Features",
                vec![
                    Row::Heading("Parts".into()),
                    Row::Switch {
                        of: of(1, "Command bar", Some('b'), true),
                        on: self.bar,
                    },
                    Row::Choice {
                        of: of(2, "Corner", Some('n'), self.bar),
                        choices: vec!["Left".into(), "Right".into()],
                        selected: Some(self.corner),
                    },
                    Row::Button {
                        of: of(3, "Your words", Some('d'), true),
                        label: "Edit\u{2026}".into(),
                    },
                    Row::Text {
                        of: of(0, "Hotkey", Some('h'), true),
                        text: self.hotkey.clone(),
                        wide: false,
                        message: if self.hotkey.is_empty() {
                            "Type a hotkey.".into()
                        } else {
                            String::new()
                        },
                    },
                    Row::Text {
                        of: of(TEXT_ROWS - 1, "Greeting", Some('g'), self.bar),
                        text: "Hello".into(),
                        wide: true,
                        message: String::new(),
                    },
                    Row::Color {
                        of: of(5, "Tint", Some('t'), true),
                        color: self.tint,
                    },
                    Row::Buttons(vec![
                        of(6, "Import\u{2026}", Some('m'), true),
                        of(7, "Export\u{2026}", Some('e'), false),
                    ]),
                ],
            ),
            page("Notes", Vec::new()),
            ContainerPage {
                list: Some(self.words()),
                ..page(
                    "Words",
                    vec![
                        Row::Text {
                            of: of(TEXT_ROWS - 3, "Opens", Some('o'), true),
                            text: format!("{:?}", self.chosen),
                            wide: true,
                            message: String::new(),
                        },
                        Row::Buttons(vec![of(10, "Delete", Some('d'), true)]),
                        Row::Facts(vec![
                            (String::new(), "What a word can hold.".into()),
                            ("$W$".into(), "What was typed after it.".into()),
                            ("$C$".into(), "The clipboard.".into()),
                        ]),
                    ],
                )
            },
        ]
    }
    fn clock_switch(&mut self) -> Option<Row> {
        Some(Row::Switch {
            of: of(4, "Taskbar clock", None, true),
            on: self.clock,
        })
    }
    fn clock_rows(&mut self) -> Vec<Row> {
        if !self.extra_rows {
            return Vec::new();
        }
        vec![
            Row::Heading("Desk".into()),
            Row::Switch {
                of: of(8, "Chime", None, true),
                on: self.chime,
            },
            Row::Text {
                of: of(TEXT_ROWS - 4, "Minutes ahead", None, self.chime),
                text: self.ahead.clone(),
                message: String::new(),
                wide: false,
            },
        ]
    }
    fn guide(&mut self) -> Option<Guide> {
        let step = |number, title: &str, parts| Step {
            number,
            title: title.into(),
            text: "What this page is about.".into(),
            parts,
        };
        let link = |title: &str, to| Part::Link {
            title: title.into(),
            hint: "What is there".into(),
            to,
        };
        let mut steps = vec![step(
            1,
            "Welcome to Desk",
            vec![
                Part::Clock,
                Part::Text("A clock".into(), "It takes the place of another.".into()),
                Part::Bar {
                    text: "mail".into(),
                    background: Rgb::new(0, 0, 128),
                    color: Rgb::new(255, 255, 255),
                    stripe: Rgb::new(255, 0, 0),
                },
                Part::Text("A bar".into(), "It opens things.".into()),
            ],
        )];
        let switch = self.clock_switch().unwrap();
        steps.push(step(
            2,
            "Your clock",
            vec![
                Part::Clock,
                Part::Row(switch),
                Part::Questions,
                Part::Note("Later, in Settings: the rest.".into()),
            ],
        ));
        if self.clock {
            steps.push(step(2, "When you click the clock", vec![Part::Calendar]));
        }
        let bar = Row::Switch {
            of: of(1, "Command bar", Some('c'), true),
            on: self.bar,
        };
        let key = Row::Text {
            of: of(TEXT_ROWS - 3, "Hotkey", Some('h'), self.bar),
            text: self.hotkey.clone(),
            message: String::new(),
            wide: false,
        };
        steps.push(step(3, "The bar", vec![Part::Row(bar), Part::Row(key)]));
        let tip = |name: &str| (name.to_owned(), "Something nice to know.".to_owned());
        let tips = vec![tip("One"), tip("Two"), tip("Three")];
        steps.push(step(4, "Also nice to know", vec![Part::Tips(tips)]));
        steps.push(step(
            5,
            "Ready",
            vec![
                Part::Startup,
                link("Clock", Page::Clock),
                link("Features", Page::Container(0)),
            ],
        ));
        Some(Guide {
            steps,
            of: 5,
            fresh: self.fresh,
        })
    }
    fn guide_ended(&mut self, done: bool) {
        self.ended.push(done);
    }
    fn changed(&mut self, change: Change) {
        self.asked.push(change.clone());
        match change {
            _ if self.refuse => {}
            Change::Switch { id: 4, on } => self.clock = on,
            Change::Switch { id: 8, on } => self.chime = on,
            Change::Text { id, text } if id == TEXT_ROWS - 4 => self.ahead = text,
            Change::Switch { on, .. } => self.bar = on,
            Change::Choice { index, .. } => self.corner = index,
            Change::Color { color, .. } => self.tint = color,
            Change::Text { id, text } if id == TEXT_ROWS - 2 => self.find = text,
            Change::Text { text, .. } => self.hotkey = text,
            Change::Press { id: 11 } => self.open = false,
            Change::Press { id: 10 } => {
                self.chosen = None;
                self.open = false;
            }
            Change::Press { id: 100.. } => {
                let Change::Press { id } = change else {
                    unreachable!()
                };
                self.chosen = Some(id);
                self.open = true;
            }
            Change::Press { .. } => {}
        }
    }
}

type TestSession = Session<MemoryPreferencesStore>;

/// An ordinary start: neither the first one nor the first after an update.
fn controller() -> SettingsController<MemoryPreferencesStore> {
    let store = MemoryPreferencesStore::default();
    let mut controller = SettingsController::new(PreferenceSession::open(store));
    controller.finish_first_run();
    controller.release_notes_seen();
    controller
}

fn px((width, height): (i32, i32), dpi: u32) -> (i32, i32) {
    (scale_dip(width, dpi), scale_dip(height, dpi))
}

fn scene_of(data: &PageData, size: (i32, i32), dpi: u32, scroll: Scroll) -> Scene {
    layout(data, px(size, dpi), dpi, scroll, &Approximate { dpi })
}

struct Window {
    host: FakeHost,
    session: TestSession,
    view: View,
    size: (i32, i32),
    dpi: u32,
}
impl Window {
    fn new() -> Self {
        Self::with(FakeHost::default(), controller())
    }
    fn with(mut host: FakeHost, controller: SettingsController<MemoryPreferencesStore>) -> Self {
        let session = Session::new(controller, &mut host);
        Self {
            host,
            view: View::at(session.page()),
            session,
            size: PREFERRED_SIZE,
            dpi: 96,
        }
    }
    /// Open `page`, as the page list does.
    fn at(page: Page) -> Self {
        let mut w = Self::new();
        w.show(page);
        w
    }
    fn show(&mut self, page: Page) {
        self.view.page = page;
        self.view.scroll = Scroll::default();
        self.view.focus = Id::Nav(page);
        self.session.enter(&mut self.host, page);
    }
    fn data(&mut self) -> PageData {
        self.session.data(&mut self.host, self.dpi)
    }
    fn clock(&mut self) -> ClockData {
        match self.data().content {
            Content::Clock(clock) => *clock,
            other => panic!("not the Clock page: {other:?}"),
        }
    }
    fn position(&mut self) -> PositionData {
        match self.data().content {
            Content::Position(position) => position,
            other => panic!("not the Position page: {other:?}"),
        }
    }
    fn calendar(&mut self) -> CalendarData {
        match self.data().content {
            Content::Calendar(calendar) => calendar,
            other => panic!("not the Calendar page: {other:?}"),
        }
    }
    fn set(&mut self, id: Id, text: &str) {
        self.session.set_field(&mut self.host, id, text);
    }
    /// Press Next so many times.
    fn next(&mut self, times: usize) {
        for _ in 0..times {
            self.click(Id::Ok);
        }
    }
    fn scene(&mut self) -> Scene {
        let data = self.data();
        scene_of(&data, self.size, self.dpi, self.view.scroll)
    }
    fn controls(&mut self) -> ControlScene {
        self.scene().controls
    }
    fn perform(&mut self, acts: Vec<Act>) -> Vec<Effect> {
        let mut effects = Vec::new();
        for act in acts {
            effects.extend(self.session.perform(&mut self.host, &self.view, act));
        }
        for effect in effects.clone() {
            match effect {
                Effect::OpenList {
                    owner,
                    items,
                    selected,
                } => self.view.open(owner, items, selected, 8),
                Effect::Focus { page, id, .. } => {
                    self.view.page = page;
                    let scene = self.controls();
                    self.view.set_focus(&scene, id);
                }
                _ => {}
            }
        }
        effects
    }
    fn key(&mut self, key: Key) -> Vec<Effect> {
        self.key_with(key, Modifiers::default())
    }
    /// Choose entry `index` of the drop-down `id`.
    fn choose(&mut self, id: Id, index: usize) -> Vec<Effect> {
        self.click(id);
        let acts = self.view.popup_select(index);
        self.perform(acts)
    }
    fn key_with(&mut self, key: Key, modifiers: Modifiers) -> Vec<Effect> {
        let scene = self.controls();
        let (acts, _) = self.view.key(&scene, key, modifiers, 0);
        let effects = self.perform(acts);
        let scene = self.controls();
        self.view.settle(&scene);
        effects
    }
    fn click(&mut self, id: Id) -> Vec<Effect> {
        let scene = self.controls();
        self.view.reveal(&scene, id);
        let scene = self.controls();
        let rect = scene
            .visible(scene.widget(id).expect("widget"))
            .expect("shown");
        let (x, y) = ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
        self.view.pointer_down(&scene, x, y);
        let acts = self.view.pointer_up(&scene, x, y);
        self.perform(acts)
    }
}

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
};
const CTRL: Modifiers = Modifiers {
    shift: false,
    ctrl: true,
    alt: false,
};
const ALT: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: true,
};

#[test]
fn tab_goes_through_every_control_once_and_comes_back() {
    let mut w = Window::new();
    let start = w.view.focus;
    let mut seen = vec![start];
    for _ in 0..60 {
        w.key(Key::Tab);
        if w.view.focus == start {
            break;
        }
        seen.push(w.view.focus);
    }
    use Id::*;
    assert_eq!(
        seen,
        [
            Nav(Page::Clock),
            Format,
            WindowsNames,
            StartFrom,
            Insert(0),
            Tooltip,
            TooltipFormat,
            Font,
            Size,
            Bold,
            Italic,
            Align(clock_core::TextAlignment::Center),
            TextColorSwitch,
            BackgroundSwitch,
            SaveName,
            Save,
            SavedList,
            Delete,
            IncludeCalendar,
            Share,
            Website,
            Link,
            Review,
            Reset,
            Ok,
            Cancel,
            Exit,
        ],
        "Apply is disabled until something changes"
    );
    w.view.focus = start;
    w.key_with(Key::Tab, SHIFT);
    assert_eq!(w.view.focus, Exit, "Shift+Tab goes back");
}

#[test]
fn arrows_walk_pages_parts_and_choices_and_change_closed_lists() {
    let mut w = Window::new();
    w.key(Key::Down);
    assert_eq!(
        (w.view.focus, w.view.page),
        (Id::Nav(Page::Position), Page::Position)
    );
    let scene = w.controls();
    assert!(scene.widget(Id::Format).is_none(), "another page");
    w.key(Key::Up);
    assert_eq!(w.view.page, Page::Clock);

    let scene = w.scene();
    w.view.set_focus(&scene.controls, Id::Insert(0));
    w.key(Key::Right);
    w.key(Key::End);
    assert_eq!(w.view.focus, Id::More);
    w.key(Key::Tab);
    assert_eq!(w.view.focus, Id::Tooltip, "the parts are one stop");
    w.key_with(Key::Tab, SHIFT);
    assert_eq!(w.view.focus, Id::More, "which Tab comes back to");
    // Forward as well, and from the last button as from "More…".
    let last = Id::Insert(u8::try_from(FORMAT_PARTS.len() - 1).unwrap());
    for left in [Id::More, last] {
        let scene = w.controls();
        w.view.set_focus(&scene, left);
        w.key_with(Key::Tab, SHIFT);
        w.key(Key::Tab);
        assert_eq!(w.view.focus, left);
        let scene = w.controls();
        let stops = w.view.tab_stops(&scene);
        let parts = stops
            .iter()
            .filter(|id| matches!(id, Id::Insert(_) | Id::More));
        assert_eq!(parts.count(), 1, "one stop after {left:?}");
    }

    let scene = w.controls();
    w.view
        .set_focus(&scene, Id::Align(clock_core::TextAlignment::Center));
    w.key(Key::Right);
    assert_eq!(w.clock().alignment, clock_core::TextAlignment::Right);

    let scene = w.controls();
    w.view.set_focus(&scene, Id::StartFrom);
    assert_eq!(w.clock().start, "Time + ISO week date");
    assert_eq!(w.key(Key::Down), [Effect::Reload]);
    assert_eq!(w.clock().start, "Time + ISO week date + date");
    assert_eq!(w.key(Key::Down), [Effect::Reload]);
    assert_eq!(w.clock().start, "Work");
    assert_eq!(
        (w.clock().format.as_str(), w.clock().size.as_str()),
        ("%A %d", "12")
    );
}

#[test]
fn ctrl_tab_and_access_keys_work_from_anywhere() {
    let mut w = Window::new();
    w.key_with(Key::Tab, CTRL);
    assert_eq!(w.view.page, Page::Position);
    w.key_with(Key::PageUp, CTRL);
    assert_eq!(w.view.page, Page::Clock);
    w.key_with(Key::Char('F'), ALT);
    assert_eq!(w.view.focus, Id::Format);
    w.key_with(Key::Char('B'), ALT);
    assert!(w.clock().bold);
    w.key_with(Key::Char('G'), ALT);
    assert!(matches!(w.view.focus, Id::Align(_)));
    w.key_with(Key::Char('X'), ALT);
    assert!(w.host.exited);
}

/// Every page, in each state that shows other controls.
fn states() -> Vec<(&'static str, Window)> {
    let mut all = vec![("clock", Window::new())];
    let mut w = Window::new();
    w.session
        .set_color(&mut w.host, Id::TextColor, FontColor::new(200, 0, 0));
    w.session
        .set_color(&mut w.host, Id::Background, FontColor::new(20, 0, 0));
    all.push(("clock colors", w));
    let mut w = Window::new();
    w.set(Id::Link, &design(colors_called("Ocean")).share_link());
    all.push(("clock link", w));
    let mut w = Window::new();
    w.click(Id::Tooltip);
    all.push(("clock without a tooltip", w));
    let mut w = Window::new();
    w.set(
        Id::TooltipFormat,
        "%A %-d %B %Y\n%H:%M:%S\nWeek %V of the year %G, and a line that is longer than the preview is wide in any window",
    );
    w.view.focus = Id::TooltipFormat;
    all.push(("clock tooltip", w));
    let mut w = Window::new();
    w.set(Id::Format, "%A %{%A%}");
    all.push(("clock with a second zone", w));
    all.push(("position", Window::at(Page::Position)));
    let mut w = Window::at(Page::Position);
    w.click(Id::SecondClock);
    w.set(Id::VerticalOffset, "-60");
    all.push(("position two", w));
    all.push(("calendar", Window::at(Page::Calendar)));
    let mut w = Window::at(Page::Calendar);
    w.choose(Id::Click, 1);
    all.push(("calendar own", w));
    let mut w = Window::at(Page::Calendar);
    w.choose(Id::Click, 2);
    all.push(("calendar program", w));
    all.push(("general", Window::at(Page::General)));
    let mut host = FakeHost {
        startup: Some(StartupState::Stale(Stale::Unrecognised)),
        ..FakeHost::default()
    };
    host.environment.update_policy = true;
    let mut w = Window::with(host, controller());
    w.show(Page::General);
    all.push(("general repair policy", w));
    all.push(("support", Window::at(Page::Support)));
    let mut host = FakeHost::default();
    host.environment.managed = true;
    host.diagnostics.discovery_disabled = true;
    let mut w = Window::with(host, controller());
    w.show(Page::Support);
    all.push(("support managed restart", w));
    // The first start.
    let store = MemoryPreferencesStore::default();
    let first = SettingsController::new(PreferenceSession::open(store));
    all.push(("welcome", Window::with(FakeHost::default(), first)));
    // Part of another program.
    all.push(("contained", contained()));
    let mut w = contained();
    w.show(Page::Container(0));
    all.push(("contained page", w));
    let mut w = contained();
    w.show(Page::Container(1));
    all.push(("contained empty", w));
    let mut w = contained();
    w.show(Page::Container(2));
    all.push(("contained list", w));
    let mut w = contained();
    w.show(Page::Container(2));
    w.host.container.as_mut().unwrap().open = true;
    w.session.runtime_changed(&mut w.host);
    all.push(("contained list open", w));
    let mut w = contained();
    w.show(Page::General);
    all.push(("contained general", w));
    // Each page of the guide.
    for (at, state) in ["guide", "guide clock", "guide calendar", "guide bar"]
        .into_iter()
        .chain(["guide tips", "guide end"])
        .enumerate()
    {
        let mut w = guide(true);
        w.next(at);
        all.push((state, w));
    }
    let mut w = guide(true);
    w.next(1);
    w.click(Id::GuideWrite);
    all.push(("guide format", w));
    let mut w = guide(false);
    w.next(1);
    all.push(("guide without the clock", w));
    all
}

/// The guide at a first start, with the clock on or off.
fn guide(clock: bool) -> Window {
    let host = FakeHost {
        container: Some(FakeContainer {
            clock,
            ..FakeContainer::default()
        }),
        ..FakeHost::default()
    };
    let store = MemoryPreferencesStore::default();
    let first = SettingsController::new(PreferenceSession::open(store));
    let mut w = Window::with(host, first);
    w.show(Page::Guide);
    w.view.focus = Id::Ok;
    w.size = super::scene::PREFERRED_GUIDE_SIZE;
    w
}

const PRESET: &str = "%H:%M\n%g%V.%u\n%d/%m/%Y";

#[test]
fn the_guide_goes_forward_and_back_and_ends_once() {
    let mut w = guide(true);
    let scene = w.controls();
    assert_eq!(
        scene.widget(Id::GuideTitle).unwrap().text,
        "Welcome to Desk"
    );
    assert_eq!(scene.widget(Id::GuideStep).unwrap().text, "Step 1 of 5");
    // Neither the page list nor the footer of Settings.
    for id in [Id::Nav(Page::Clock), Id::Reset, Id::Exit, Id::Apply] {
        assert!(scene.widget(id).is_none(), "{id:?}");
    }
    assert_eq!(scene.widget(Id::Cancel).unwrap().text, "Maybe later");
    // Someone new starts with the week.
    assert_eq!(w.session.controller.draft().format, PRESET);
    // Enter is Next, and the taskbar has the answers from there on.
    w.key(Key::Enter);
    assert_eq!(w.host.applied.last().unwrap().draft().format, PRESET);
    let scene = w.controls();
    assert_eq!(scene.widget(Id::GuideTitle).unwrap().text, "Your clock");
    assert!(scene.widget(Id::Cancel).is_none());
    w.click(Id::GuideBack);
    w.click(Id::Ok);
    w.next(1);
    // Two pages share a number.
    assert_eq!(
        w.controls().widget(Id::GuideStep).unwrap().text,
        "Step 2 of 5"
    );
    w.next(3);
    let scene = w.controls();
    assert_eq!(scene.widget(Id::GuideStep).unwrap().text, "Step 5 of 5");
    assert_eq!(scene.widget(Id::Ok).unwrap().text, "Finish");
    assert!(w.click(Id::Ok).contains(&Effect::Close));
    // Closing the window after that does not end it another time.
    w.session.leave_guide(&mut w.host);
    assert_eq!(w.host.container.as_ref().unwrap().ended, [true]);
    assert!(!w.session.controller.first_run());
}

#[test]
fn maybe_later_ends_the_guide_unfinished() {
    let mut w = guide(true);
    assert!(w.click(Id::Cancel).contains(&Effect::Close));
    w.session.leave_guide(&mut w.host);
    assert_eq!(w.host.container.as_ref().unwrap().ended, [false]);
    assert!(w.host.applied.is_empty());
    // The next time it still knows that someone is new.
    let mut again = Window::with(w.host, w.session.controller);
    again.show(Page::Guide);
    assert_eq!(again.session.controller.draft().format, PRESET);
}

#[test]
fn the_guides_questions_write_the_format() {
    let mut w = guide(true);
    w.next(1);
    let format = |w: &Window| w.session.controller.draft().format.clone();
    w.click(Id::GuideSeconds);
    assert_eq!(format(&w), "%H:%M:%S\n%g%V.%u\n%d/%m/%Y");
    w.choose(Id::Question(Question::Week), 1);
    w.choose(Id::Question(Question::Weekday), 1);
    assert!(
        format(&w).starts_with("%H:%M:%S\nW%V\n%a"),
        "{}",
        format(&w)
    );
    // Without a time there are no seconds either, and something has to be left.
    w.choose(Id::Question(Question::Time), 2);
    assert!(!w.controls().widget(Id::GuideSeconds).unwrap().enabled);
    w.choose(Id::Question(Question::Week), 2);
    w.choose(Id::Question(Question::Weekday), 0);
    let before = format(&w);
    w.choose(Id::Question(Question::Date), 4);
    assert_eq!(format(&w), before);
    assert!(w.data().status.contains("something"));
    // Written by hand, what the questions cannot say stays until they are asked for.
    w.click(Id::GuideWrite);
    w.set(Id::Format, "%H:%M o'clock");
    let scene = w.controls();
    assert!(scene.widget(Id::Question(Question::Time)).is_none());
    assert_eq!(scene.widget(Id::Format).unwrap().text, "%H:%M o'clock");
    w.click(Id::GuideWrite);
    assert_eq!(format(&w), PRESET);
    assert!(w.controls().widget(Id::Question(Question::Time)).is_some());
}

#[test]
fn a_wrong_format_keeps_the_guide_on_its_page() {
    let mut w = guide(true);
    w.next(1);
    w.click(Id::GuideWrite);
    w.set(Id::Format, "");
    w.click(Id::Ok);
    let scene = w.controls();
    assert_eq!(w.session.page(), Page::Guide);
    assert_eq!(scene.widget(Id::GuideTitle).unwrap().text, "Your clock");
    assert!(scene.widget(Id::Status).is_some());
}

#[test]
fn the_guide_turns_the_calendar_on_and_puts_back_what_a_click_did() {
    let host = FakeHost {
        container: Some(FakeContainer {
            clock: true,
            fresh: false,
            ..FakeContainer::default()
        }),
        ..FakeHost::default()
    };
    let mut w = Window::with(host, controller());
    w.show(Page::Calendar);
    w.choose(Id::Click, 2);
    w.set(Id::Path, r"C:\Windows\notepad.exe");
    let before = w.session.controller.draft().format.clone();
    w.show(Page::Guide);
    // The clock of someone who had one stays.
    assert_eq!(w.session.controller.draft().format, before);
    w.next(2);
    let scene = w.scene();
    // It can be judged before it is on.
    assert!(!scene.controls.widget(Id::GuideCalendar).unwrap().on);
    assert!(scene.calendar.is_some());
    assert!(scene.controls.widget(Id::View).unwrap().enabled);
    w.click(Id::GuideCalendar);
    assert_eq!(w.session.controller.draft().click, ClickChoice::AppCalendar);
    w.click(Id::GuideCalendar);
    assert_eq!(w.session.controller.draft().click, ClickChoice::Launch);
}

#[test]
fn a_clock_that_is_off_has_no_questions_and_no_calendar() {
    let mut w = guide(false);
    w.next(1);
    let scene = w.scene();
    assert!(
        !scene
            .controls
            .widget(Id::Question(Question::Time))
            .unwrap()
            .enabled
    );
    assert_eq!(scene.clock.width(), 0);
    assert!(scene.windows_clock.is_some());
    w.next(1);
    assert_eq!(w.controls().widget(Id::GuideTitle).unwrap().text, "The bar");
    // On again, from the page itself.
    w.click(Id::GuideBack);
    w.click(Id::Container(4));
    let scene = w.scene();
    assert!(
        scene
            .controls
            .widget(Id::Question(Question::Time))
            .unwrap()
            .enabled
    );
    assert!(scene.clock.width() > 0);
}

#[test]
fn a_link_of_the_guide_finishes_it_and_opens_the_page() {
    let mut w = guide(true);
    w.next(5);
    let effects = w.click(Id::GuideLink(1));
    let settings = Effect::OpenInstead {
        page: Page::Container(0),
        ask: false,
    };
    assert_eq!(effects, [settings]);
    assert_eq!(w.host.container.as_ref().unwrap().ended, [true]);
    // The General page opens it again.
    w.show(Page::General);
    let guide = |ask| Effect::OpenInstead {
        page: Page::Guide,
        ask,
    };
    assert_eq!(w.click(Id::OpenGuide), [guide(false)]);
    // Edits that were not applied are not dropped without asking.
    w.show(Page::Position);
    w.click(Id::SecondClock);
    w.show(Page::General);
    assert_eq!(w.click(Id::OpenGuide), [guide(true)]);
}

/// The window of a program that contains the clock.
fn contained() -> Window {
    let host = FakeHost {
        container: Some(FakeContainer::default()),
        ..FakeHost::default()
    };
    Window::with(host, controller())
}

#[test]
fn a_containing_programs_pages_follow_those_about_the_clock() {
    let mut w = contained();
    assert_eq!(w.view.page, Page::Clock);
    let scene = w.controls();
    let nav: Vec<Page> = scene
        .widgets
        .iter()
        .filter_map(|widget| match widget.id {
            Id::Nav(page) => Some(page),
            _ => None,
        })
        .collect();
    let expected = [
        Page::Clock,
        Page::Position,
        Page::Calendar,
        Page::Container(0),
        Page::Container(1),
        Page::Container(2),
        Page::General,
        Page::Support,
    ];
    assert_eq!(nav, expected);
    // The clock's own switch is the first thing on its page.
    w.click(Id::Container(4));
    assert!(w.host.container.as_ref().unwrap().clock);
    let scene = w.controls();
    let switch = scene.widget(Id::Container(4)).unwrap();
    assert!(switch.on);
    assert!(switch.rect.top < scene.widget(Id::Format).unwrap().rect.top);
    // The clock is not what these pages are about: no preview of it, and no Reset.
    w.show(Page::Container(0));
    let scene = w.controls();
    assert!(scene.widget(Id::Preview).is_none());
    assert!(!scene.widget(Id::Reset).unwrap().enabled);
    w.show(Page::Clock);
    // Ctrl+Tab goes through all of them and round.
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    for page in expected.iter().cycle().skip(1).take(expected.len()) {
        w.key_with(Key::Tab, ctrl);
        assert_eq!(w.view.page, *page);
        assert_eq!(w.session.page(), *page);
    }
}

#[test]
fn a_containing_programs_rows_follow_the_clocks_own_settings() {
    let mut w = contained();
    assert!(w.controls().widget(Id::Container(8)).is_none());
    w.host.container.as_mut().unwrap().extra_rows = true;
    w.session.runtime_changed(&mut w.host);
    let scene = w.controls();
    let chime = scene.widget(Id::Container(8)).unwrap();
    assert!(!chime.on);
    assert!(chime.rect.top > scene.widget(Id::Format).unwrap().rect.top);
    // No two widgets may share an ID, such as the program's heading and the clock's own.
    let ids: Vec<Id> = scene.widgets.iter().map(|widget| widget.id).collect();
    assert!(
        ids.iter()
            .enumerate()
            .all(|(at, id)| !ids[..at].contains(id))
    );
    let before = w.session.controller.draft().clone();
    w.click(Id::Container(8));
    assert!(w.controls().widget(Id::Container(8)).unwrap().on);
    // What is typed reaches the program and comes back, and the clock's draft stays.
    let field = Id::ContainerText(TEXT_ROWS - 4);
    w.set(field, "5");
    assert_eq!(w.host.container.as_ref().unwrap().ahead, "5");
    assert_eq!(w.data().field_text(field), Some("5"));
    assert_eq!(w.session.controller.draft(), &before);
}

#[test]
fn a_containing_programs_rows_act_at_once() {
    let mut w = contained();
    w.show(Page::Container(0));
    let on = |w: &mut Window| w.controls().widget(Id::Container(1)).unwrap().on;
    let before = w.session.controller.draft().clone();
    assert!(!on(&mut w));
    assert!(!w.controls().widget(Id::Container(2)).unwrap().enabled);
    w.click(Id::Container(1));
    assert!(on(&mut w));
    assert!(w.controls().widget(Id::Container(2)).unwrap().enabled);
    w.choose(Id::Container(2), 1);
    w.click(Id::Container(3));
    let program = w.host.container.as_mut().unwrap();
    assert_eq!(
        program.asked,
        [
            Change::Switch { id: 1, on: true },
            Change::Choice { id: 2, index: 1 },
            Change::Press { id: 3 },
        ]
    );
    // The clock's draft is not touched, so there is nothing to apply.
    assert_eq!(*w.session.controller.draft(), before);
    assert!(w.host.applied.is_empty());

    // The switch shows what the program made of it, not what was clicked.
    w.host.container.as_mut().unwrap().refuse = true;
    w.click(Id::Container(1));
    assert!(on(&mut w));
    // A change from elsewhere shows as well.
    w.host.container.as_mut().unwrap().bar = false;
    w.session.runtime_changed(&mut w.host);
    assert!(!on(&mut w));
}

#[test]
fn a_containing_program_gets_what_is_typed_and_the_color_that_is_picked() {
    let mut w = contained();
    w.show(Page::Container(0));
    let field = Id::ContainerText(0);
    assert_eq!(w.data().field_text(field), Some("Win+Q"));
    assert_eq!(w.controls().widget(field).unwrap().name(), "Hotkey");
    // The window hands over every field at each edit; only a change is one.
    w.set(field, "Win+Q");
    assert!(w.host.container.as_ref().unwrap().asked.is_empty());
    w.set(field, "");
    assert!(w.controls().widget(Id::ContainerMessage(0)).is_some());
    w.set(field, "F9");
    assert_eq!(w.data().field_text(field), Some("F9"));
    assert!(w.controls().widget(Id::ContainerMessage(0)).is_none());
    // Enter there does not close the window.
    let scene = w.controls();
    w.view.set_focus(&scene, field);
    assert_eq!(w.key(Key::Enter), []);

    // Only a text that the program changed itself has to go into the control again.
    assert!(!w.session.runtime_changed(&mut w.host));
    w.host.container.as_mut().unwrap().hotkey = "F10".into();
    assert!(w.session.runtime_changed(&mut w.host));
    assert_eq!(w.data().field_text(field), Some("F10"));

    let start = FontColor::new(1, 2, 3);
    let tint = Id::Container(5);
    assert_eq!(w.click(tint), [Effect::PickColor(tint, Some(start))]);
    w.session
        .set_color(&mut w.host, tint, FontColor::new(9, 8, 7));
    let color = Rgb::new(9, 8, 7);
    assert_eq!(w.controls().widget(tint).unwrap().kind, Kind::Swatch(color));
    w.click(Id::Container(6));
    w.click(Id::Container(7));
    let text = |text: &str| Change::Text {
        id: 0,
        text: text.into(),
    };
    assert_eq!(
        w.host.container.as_ref().unwrap().asked,
        [
            text(""),
            text("F9"),
            Change::Color { id: 5, color },
            Change::Press { id: 6 },
        ]
    );
    assert_eq!(w.session.controller.draft().font_color, None);
}

#[test]
fn the_support_page_opens_the_user_guide_and_says_so() {
    for managed in [false, true] {
        let mut w = Window::new();
        w.host.environment.managed = managed;
        w.show(Page::Support);
        w.click(Id::UserGuide);
        assert_eq!(w.host.asked.last().unwrap(), "open UserGuide");
        let message = w
            .controls()
            .widget(Id::SupportMessage)
            .unwrap()
            .text
            .clone();
        assert!(message.contains("user guide"), "{message}");
    }
}

#[test]
fn a_contained_clock_speaks_of_the_program_that_was_started() {
    let first = SettingsController::new(PreferenceSession::open(MemoryPreferencesStore::default()));
    let host = FakeHost {
        container: Some(FakeContainer::default()),
        ..FakeHost::default()
    };
    let mut w = Window::with(host, first);
    assert_eq!(
        super::session::title(&mut w.host, Page::Clock),
        "Desk Settings"
    );
    assert_eq!(
        super::session::title(&mut w.host, Page::Guide),
        "Welcome to Desk"
    );
    assert_eq!(
        super::session::title(&mut FakeHost::default(), Page::Clock),
        TITLE
    );
    assert_eq!(w.data().banner, None);
    let exit = w.controls().widget(Id::Exit).unwrap().text.clone();
    assert_eq!(exit, "Exit Desk");
    w.show(Page::General);
    let scene = w.scene();
    assert!(scene.controls.widget(Id::Startup).is_some());
    assert!(scene.controls.widget(Id::TemplateLinks).is_none());
    let Content::General(general) = w.data().content else {
        panic!("not General")
    };
    assert!(!general.startup.text.contains("ElevenClock"));

    w.host.environment.program = Some(crate::support::Program {
        name: "Desk".into(),
        version: "7.8.9".into(),
    });
    w.show(Page::Support);
    let Content::Support(support) = w.data().content else {
        panic!("not Support")
    };
    assert_eq!(support.version, "Desk 7.8.9");
    assert!(support.status.starts_with("Desk version 7.8.9"));
    assert!(w.controls().widget(Id::UserGuide).is_none());
    w.click(Id::Problem);
    assert_eq!(
        w.host.asked.last().unwrap(),
        "open Website(\"https://example.org/desk\")"
    );

    // The program opens the calendar itself, so its settings are never idle.
    w.show(Page::Calendar);
    assert!(w.controls().widget(Id::View).unwrap().enabled);
    // A click on the clock still opens the Windows calendar.
    let warned = |scene: &Scene| {
        scene
            .controls
            .widgets
            .iter()
            .any(|w| w.text.contains("Win+N"))
    };
    assert!(!warned(&w.scene()));
    w.click(Id::WeekNumbers);
    assert!(w.data().can_apply);
}

#[test]
fn a_list_shows_beside_what_is_selected_in_it_and_keeps_its_own_place() {
    let mut w = contained();
    let chosen = |w: &Window| w.host.container.as_ref().unwrap().chosen;
    w.size = PREFERRED_CONTAINED_SIZE;
    w.show(Page::Container(2));
    let (opens, find) = (
        Id::ContainerText(TEXT_ROWS - 3),
        Id::ContainerText(TEXT_ROWS - 2),
    );
    let scene = w.scene();
    assert!(
        scene.controls.beside
            && scene.controls.widget(opens).is_some()
            && scene.controls.widget(find).is_some()
    );
    assert!(
        scene.controls.widget(Id::Container(11)).is_none(),
        "no way back"
    );
    let first = scene.controls.widget(Id::Entry(100)).unwrap();
    assert_eq!(first.name(), "word0, program number 0.exe");
    // The entries are one stop, at the one that is selected.
    w.click(Id::Entry(101));
    assert_eq!((chosen(&w), w.view.focus), (Some(101), Id::Entry(101)));
    w.key(Key::Down);
    assert_eq!((chosen(&w), w.view.focus), (Some(102), Id::Entry(102)));
    w.key(Key::Tab);
    assert_eq!(w.view.focus, opens);
    w.key_with(Key::Tab, SHIFT);
    assert_eq!(w.view.focus, Id::Entry(102));
    // The last one comes into view, and the page beside it stays.
    w.key(Key::End);
    assert_eq!(chosen(&w), Some(139));
    assert!(w.view.scroll.list > 0 && w.view.scroll.page == 0);
    let shown = |w: &mut Window, id| {
        let scene = w.controls();
        scene
            .widget(id)
            .is_some_and(|of| scene.visible(of) == Some(of.rect))
    };
    assert!(shown(&mut w, Id::Entry(139)));
    w.key(Key::PageUp);
    assert!(chosen(&w).is_some_and(|id| id < 138) && !shown(&mut w, Id::Entry(100)));
    // The wheel turns what the pointer is over.
    let (scene, before) = (w.scene(), w.view.scroll.list);
    let list = scene.controls.list.unwrap().viewport;
    w.view
        .pointer_move(&scene.controls, list.left + 5, list.top + 5);
    w.view.wheel(&scene.controls, 120);
    assert_eq!(w.view.scroll.list, before - 60);
    // From the search into what it found.
    w.set(find, "word3");
    w.view.focus = find;
    w.key(Key::Down);
    assert_eq!((chosen(&w), w.view.focus), (Some(103), Id::Entry(103)));
    assert_eq!(w.data().field_text(find), Some("word3"));
    // The one that had the keyboard is gone.
    w.click(Id::Container(10));
    assert_eq!(chosen(&w), None);
    w.set(find, "nothing");
    let scene = w.controls();
    w.view.focus = Id::Entry(103);
    w.view.settle(&scene);
    assert_eq!(w.view.focus, Id::Nav(Page::Container(2)));
}

#[test]
fn facts_line_up_beside_their_names_and_are_only_text() {
    let mut w = contained();
    w.show(Page::Container(2));
    let place = |w: &mut Window, text: &str| {
        let scene = w.controls();
        let of = scene.widgets.iter().find(|of| of.text == text).unwrap();
        assert!(!of.focusable() && !of.clickable() && of.access.is_none());
        of.rect
    };
    w.size = (1200, 900);
    let (name, what) = (
        place(&mut w, "$W$"),
        place(&mut w, "What was typed after it."),
    );
    assert!(what.left >= name.right && what.top < name.bottom && name.top < what.bottom);
    let (next, other) = (place(&mut w, "$C$"), place(&mut w, "The clipboard."));
    assert_eq!((next.left, other.left), (name.left, what.left));
    assert!(next.top >= name.bottom.max(what.bottom));
    assert!(place(&mut w, "What a word can hold.").bottom <= name.top);
    // Too narrow for two columns: each explanation is below its name.
    w.size = (780, 640);
    let (name, what) = (
        place(&mut w, "$W$"),
        place(&mut w, "What was typed after it."),
    );
    assert_eq!(name.left, what.left);
    assert!(what.top >= name.bottom);
}

#[test]
fn a_narrow_window_shows_the_list_or_what_is_selected() {
    let mut w = contained();
    w.size = (560, 480);
    w.show(Page::Container(2));
    let opens = Id::ContainerText(TEXT_ROWS - 3);
    assert!(!w.controls().beside && w.controls().widget(opens).is_none());
    w.view.focus = Id::Entry(100);
    // Going through the list does not take it away; Enter does.
    w.key(Key::Down);
    assert_eq!(w.view.focus, Id::Entry(101));
    assert!(w.host.container.as_ref().unwrap().asked.is_empty());
    w.key(Key::Enter);
    let scene = w.controls();
    assert!(scene.list.is_none() && scene.widget(opens).is_some());
    assert_eq!(w.view.focus, Id::Container(11));
    w.key(Key::Enter);
    assert!(w.controls().list.is_some());
    assert_eq!(w.view.focus, Id::Entry(101));
    // Wide enough for both, whichever was showing.
    w.size = PREFERRED_CONTAINED_SIZE;
    assert!(w.controls().beside);
}

#[test]
fn every_access_key_is_a_letter_of_its_text_and_is_used_once() {
    for (state, mut w) in states() {
        let scene = w.controls();
        let mut used = Vec::new();
        for widget in &scene.widgets {
            if let Some((key, _)) = widget.access {
                let key = key.to_ascii_uppercase();
                assert!(!used.contains(&key), "{state}: {key} twice");
                used.push(key);
                // The size field's is shown nowhere: its label is the font's.
                if widget.id != Id::Size {
                    assert!(
                        widget.text.to_uppercase().contains(key),
                        "{state}: {key} in {}",
                        widget.text
                    );
                }
            }
        }
        // Reset, Cancel, Apply and Exit are always there, and in the guide Back and Next.
        let least = if w.view.page == Page::Guide { 2 } else { 4 };
        assert!(used.len() >= least, "{state}");
    }
}

#[test]
fn exit_is_last_and_a_banner_first_in_the_focus_order() {
    for (state, mut w) in states() {
        // Which has neither of them.
        if w.view.page == Page::Guide {
            continue;
        }
        let scene = w.controls();
        let order: Vec<Id> = scene
            .widgets
            .iter()
            .filter(|w| w.focusable())
            .map(|w| w.id)
            .collect();
        assert_eq!(order.last(), Some(&Id::Exit), "{state}");
        assert_eq!(order.first(), Some(&Id::Nav(Page::Clock)), "{state}");
    }
}

#[test]
fn enter_escape_and_editing_keys() {
    let mut w = Window::new();
    let scene = w.controls();
    w.view.set_focus(&scene, Id::Format);
    let (acts, used) = w.view.key(&scene, Key::Enter, Modifiers::default(), 0);
    assert!(
        acts.is_empty() && !used,
        "Enter is a new line in the editor"
    );
    let (_, used) = w.view.key(&scene, Key::Down, Modifiers::default(), 0);
    assert!(!used, "the editor keeps its arrows");
    assert_eq!(w.key(Key::Escape), [Effect::Close]);

    let scene = w.controls();
    w.view.set_focus(&scene, Id::Bold);
    assert_eq!(w.key(Key::Enter), [Effect::Close], "Enter elsewhere is OK");

    let scene = w.controls();
    w.view.set_focus(&scene, Id::Size);
    w.key(Key::Up);
    assert_eq!(w.clock().size, "10");
    w.click(Id::SizeDown);
    assert_eq!((w.clock().size.as_str(), w.view.focus), ("9", Id::Size));
}

#[test]
fn an_open_list_takes_the_keys_until_it_closes() {
    let mut w = Window::new();
    let scene = w.controls();
    w.view.set_focus(&scene, Id::Font);
    w.key(Key::Space);
    let popup = w.view.popup.clone().expect("open");
    assert_eq!(
        (popup.items[0].as_str(), popup.selected),
        ("System font", Some(0))
    );
    w.key(Key::Char('C'));
    assert_eq!(w.view.popup.as_ref().unwrap().active, 3, "Calibri");
    w.key(Key::Char('C'));
    assert_eq!(w.view.popup.as_ref().unwrap().active, 4, "the next C");
    w.key(Key::Enter);
    assert!(w.view.popup.is_none());
    assert_eq!(w.clock().font, "Cambria");
    w.key(Key::Space);
    w.key(Key::Down);
    w.key(Key::Escape);
    assert!(
        w.view.popup.is_none(),
        "Escape closes the list, not the window"
    );
    assert_eq!(w.clock().font, "Cambria");
    w.key_with(Key::Down, ALT);
    assert!(w.view.popup.is_some());
}

#[test]
fn the_date_button_adds_the_date_on_a_line_of_its_own() {
    let date = FORMAT_PARTS
        .iter()
        .position(|&(_, token)| token == DATE_PART)
        .unwrap();
    let id = Id::Insert(u8::try_from(date).unwrap());
    let mut w = Window::new();
    for (format, added) in [
        ("%H:%M", "\r\n%d/%m/%Y"),
        ("%H:%M\r\n%g%V.%u", "\r\n%d/%m/%Y"),
        ("%H:%M\r\n", "%d/%m/%Y"),
        ("", "%d/%m/%Y"),
    ] {
        w.session.set_field(&mut w.host, Id::Format, format);
        assert_eq!(w.click(id), [Effect::Append(added.into())], "{format:?}");
    }
}

#[test]
fn the_format_box_grows_with_its_lines() {
    let mut w = Window::new();
    let mut tall = |format: &str| {
        w.session.set_field(&mut w.host, Id::Format, format);
        w.controls().widget(Id::Format).unwrap().rect.height()
    };
    let two = tall("a\r\nb");
    assert_eq!(tall("a"), two);
    let three = tall("a\r\nb\r\nc");
    assert!(three > two);
    assert_eq!(tall(&["a"; 8].join("\r\n")), two + (three - two) * 6);
    assert_eq!(tall(&["a"; 12].join("\r\n")), two + (three - two) * 6);
}

#[test]
fn inserting_applying_and_turning_colors_on_and_off() {
    let mut w = Window::new();
    assert_eq!(w.click(Id::Insert(1)), [Effect::Insert("%M".into())]);
    w.click(Id::More);
    let acts = w.view.popup_select(4);
    assert_eq!(w.perform(acts), [Effect::Insert("%S".into())]);

    assert_eq!(
        w.click(Id::TextColorSwitch),
        [Effect::PickColor(Id::TextColor, None)]
    );
    assert!(w.clock().text_color.is_none(), "cancelled");
    assert!(w.controls().widget(Id::TextColor).is_none(), "no swatch");
    w.session
        .set_color(&mut w.host, Id::TextColor, FontColor::new(200, 0, 0));
    assert_eq!(w.clock().text_color, Some(Rgb::new(200, 0, 0)));
    assert!(w.controls().widget(Id::TextColor).is_some());
    assert!(w.data().can_apply);
    assert_eq!(w.click(Id::Apply), [Effect::Reload]);
    assert_eq!(w.data().status, "Settings applied.");
    assert_eq!(w.host.applied.len(), 1);
    assert!(!w.data().can_apply);
    assert_eq!(w.click(Id::TextColorSwitch), []);
    assert_eq!(w.data().status, "", "an edit clears the status");
    assert_eq!(w.click(Id::Cancel), [Effect::Close]);
    assert_eq!(w.host.applied.len(), 1);
    assert!(w.clock().text_color.is_some(), "back to what is live");

    assert_eq!(w.click(Id::Reset), [Effect::Reload]);
    assert!(w.clock().text_color.is_none());
    assert_eq!(w.click(Id::Ok), [Effect::Close]);
    assert_eq!(w.host.applied.len(), 2);
}

#[test]
fn an_invalid_format_keeps_the_last_clock_stale_and_apply_points_at_it() {
    let mut w = Window::new();
    assert_eq!(w.data().preview.lines, ["16:42", "2652.7"]);
    w.set(Id::Format, "%H:%Q");
    let data = w.data();
    assert!(data.preview.stale);
    assert_eq!(data.preview.lines, ["16:42", "2652.7"]);
    let message = w.clock().format_message;
    assert!(message.contains("not a supported token"));
    assert!(message.ends_with("under More\u{2026} shows what you can use."));
    assert!(w.controls().widget(Id::FormatMessage).is_some());
    let effects = w.click(Id::Apply);
    assert_eq!(
        effects,
        [Effect::Focus {
            page: Page::Clock,
            id: Id::Format,
            selection: Some(3..5)
        }]
    );
    assert!(w.host.applied.is_empty());
    w.set(Id::Format, "%H");
    assert!(!w.data().preview.stale);
}

#[test]
fn saving_replaces_by_name_says_so_and_deleting_asks_first() {
    let mut w = Window::new();
    w.set(Id::SaveName, "Home");
    w.click(Id::Save);
    assert!(w.data().status.starts_with("Clock saved."));
    assert_eq!(w.clock().saved, "Home");
    w.click(Id::Save);
    assert!(w.data().status.starts_with("Saved clock replaced."));
    assert_eq!(w.click(Id::Delete), [Effect::ConfirmDelete("Home".into())]);
    w.session.delete(&mut w.host, "Home");
    assert_eq!(w.clock().saved, "Work");
    w.session.delete(&mut w.host, "Work");
    assert_eq!(w.clock().saved, "None saved yet");
    let scene = w.controls();
    assert!(!scene.widget(Id::Delete).unwrap().enabled);
    // Enter in the name field saves.
    w.view.set_focus(&scene, Id::SaveName);
    w.key(Key::Enter);
    assert_eq!(w.clock().saved, "Home");
}

#[test]
fn a_link_is_copied_reviewed_and_offered_to_the_website() {
    let mut w = Window::new();
    w.click(Id::Share);
    let link = w.clock().link;
    assert_eq!(w.host.asked.last(), Some(&format!("copy {link}")));

    let other = ClockTemplate::new("%d", 7).unwrap();
    w.set(Id::Link, &other.share_link());
    assert_eq!(
        w.clock().format,
        "%H:%M\n%g%V.%u",
        "pasting changes nothing"
    );
    w.click(Id::Review);
    assert_eq!(
        (w.clock().format.as_str(), w.view.focus),
        ("%d", Id::Format)
    );
    assert!(w.data().status.starts_with("Template staged."));

    let design = SharedDesign::new(other.clone(), None).unwrap();
    let effects = w.session.receive_template(&mut w.host, &design);
    assert_eq!(
        effects,
        [Effect::Focus {
            page: Page::Clock,
            id: Id::Review,
            selection: None
        }]
    );

    assert_eq!(w.click(Id::Website), [Effect::AskTemplateLinks]);
    w.session.answer_links(&mut w.host, Some(false));
    assert_eq!(w.click(Id::Website), [Effect::Reload], "asked only once");
    assert_eq!(w.host.links, Links::Off);
    assert!(w.host.asked.last().unwrap().starts_with("open Website"));
}

fn design(theme: SharedTheme) -> SharedDesign {
    let options = CalendarOptions {
        view: CalendarView::Stacked,
        hide_today: true,
        ..CalendarOptions::default()
    };
    SharedDesign::new(
        ClockTemplate::new("%d", 7).unwrap(),
        Some(SharedCalendar { options, theme }),
    )
    .unwrap()
}
/// A link may call its colors anything.
fn colors_called(name: &str) -> SharedTheme {
    let colors = [
        "#0B1D2A", "#EEF6FB", "#9FB6C6", "#6FD6C9", "#FFC15E", "#1F4E73", "#2C4356",
    ];
    SharedTheme::Custom(CustomTheme::new(name.into(), colors, None, Some(8)).unwrap())
}

#[test]
fn a_design_is_listed_reviewed_and_written_only_on_apply() {
    let mut w = Window::new();
    let ocean = design(colors_called("../Ocean"));
    w.session.receive_template(&mut w.host, &ocean);
    let changes = w.clock().link_changes;
    assert!(
        changes.contains("Calendar view: One month becomes Months, stacked."),
        "{changes}"
    );
    assert!(
        changes.contains("Today button: shown becomes hidden."),
        "{changes}"
    );
    assert!(changes.contains("\u{201c}../Ocean\u{201d}"), "{changes}");
    let scene = w.controls();
    assert!(scene.widget(Id::LinkChanges).is_some());

    w.click(Id::Review);
    assert_eq!(w.clock().link_changes, "", "listed before review only");
    assert!(
        w.data()
            .status
            .starts_with("Template staged, with its calendar.")
    );
    assert!(w.host.theme_files().is_empty(), "Review writes nothing");
    w.show(Page::Calendar);
    w.choose(Id::Click, 1);
    assert_eq!(w.calendar().theme, "../Ocean (from the link)");
    assert!(w.calendar().theme_notice.contains("new theme file"));
    assert!(w.data().preview.calendar.is_some());
    w.session.close();
    assert!(w.host.theme_files().is_empty(), "Cancel leaves no file");

    w.show(Page::Clock);
    w.set(Id::Link, "");
    w.set(Id::Link, &ocean.share_link());
    w.click(Id::Review);
    w.perform(vec![Act::Apply]);
    assert_eq!(w.host.theme_files(), ["ocean.json"]);
    let file = CalendarTheme::File(ThemeFileName::new("ocean.json").unwrap());
    assert_eq!(*w.host.applied[0].calendar_theme(), file);

    // The same link again: nothing to change, and no second file.
    w.session.receive_template(&mut w.host, &ocean);
    assert_eq!(w.clock().link_changes, "This link changes nothing.");
    w.click(Id::Review);
    assert!(!w.data().can_apply);

    // From another theme, the same colors find their file again.
    w.show(Page::Calendar);
    w.choose(Id::Theme, 1);
    w.show(Page::Clock);
    w.session.receive_template(&mut w.host, &ocean);
    w.click(Id::Review);
    w.perform(vec![Act::Apply]);
    assert_eq!(w.host.theme_files(), ["ocean.json"]);
    assert_eq!(*w.host.applied.last().unwrap().calendar_theme(), file);
}

#[test]
fn a_theme_that_cannot_be_written_applies_nothing_and_says_why() {
    let mut w = Window::new();
    w.host.theme_error = true;
    w.set(Id::Link, &design(colors_called("Ocean")).share_link());
    w.click(Id::Review);
    w.perform(vec![Act::Apply]);
    assert!(w.host.applied.is_empty());
    let status = w.data().status;
    assert!(
        status.contains("The theme file could not be written"),
        "{status}"
    );
    assert!(w.data().can_apply);
}

#[test]
fn a_copied_link_carries_the_calendar_only_when_asked() {
    let mut w = Window::new();
    w.click(Id::Share);
    assert!(w.clock().link.contains("template=1&"));
    w.click(Id::IncludeCalendar);
    assert!(w.clock().include_calendar);
    assert!(!w.data().can_apply, "not a setting");
    w.click(Id::Share);
    let link = w.clock().link;
    assert!(link.contains("template=2&"), "{link}");
    assert!(link.ends_with("&calendar=follow"), "{link}");
    assert!(w.data().status.contains("0.5.0 cannot open it"));
    assert_eq!(w.clock().link_changes, "", "its own link");

    // A theme file travels as its colors.
    w.host
        .save_theme(match &colors_called("Mine") {
            SharedTheme::Custom(theme) => theme,
            _ => unreachable!(),
        })
        .unwrap();
    w.show(Page::Calendar);
    w.choose(Id::Click, 1);
    w.choose(Id::Theme, 1 + BuiltInTheme::ALL.len());
    w.show(Page::Clock);
    w.click(Id::Share);
    let link = w.clock().link;
    assert!(
        link.contains("&calendar=custom&name=Mine&background=%230B1D2A&"),
        "{link}"
    );

    // One whose file has gone cannot travel.
    w.perform(vec![Act::Apply]);
    std::fs::remove_file(w.host.theme_folder().join("mine.json")).unwrap();
    let mut gone = Window::with(w.host, w.session.controller);
    gone.click(Id::IncludeCalendar);
    gone.click(Id::Share);
    assert!(
        gone.data()
            .status
            .starts_with("The chosen theme file cannot be used")
    );
    assert_eq!(gone.clock().link, "");
}

#[test]
fn position_choices_apply_only_when_they_can() {
    let mut w = Window::at(Page::Position);
    let enabled = |w: &mut Window, id| w.controls().widget(id).unwrap().enabled;
    assert!(!enabled(&mut w, Id::CoverClock));
    w.click(Id::OnLeft);
    assert!(enabled(&mut w, Id::CoverClock));
    assert!(w.data().preview.placement.on_left);
    w.click(Id::SecondClock);
    assert!(!enabled(&mut w, Id::OnLeft) && !enabled(&mut w, Id::CoverClock));
    assert!(w.scene().second_clock.is_some());
    w.choose(Id::Location, 1);
    assert_eq!(w.position().location, "Top of the screen");
    let scene = w.scene();
    let preview = scene.controls.widget(Id::Preview).unwrap().rect;
    assert!(scene.clock.top < preview.top + 10, "drawn at the top");
    assert!(scene.windows_clock.is_some());

    w.set(Id::Offset, "900");
    assert!(!w.position().x_offset.1.is_empty());
    w.show(Page::Clock);
    let effects = w.click(Id::Apply);
    assert!(matches!(
        effects[..],
        [Effect::Focus {
            page: Page::Position,
            id: Id::Offset,
            ..
        }]
    ));
    assert_eq!((w.view.page, w.view.focus), (Page::Position, Id::Offset));
}

#[test]
fn the_calendar_page_reads_themes_once_and_draws_the_calendar_it_would_open() {
    let mut w = Window::new();
    assert!(!w.host.asked.contains(&"themes".to_owned()));
    w.show(Page::Calendar);
    w.show(Page::Clock);
    w.show(Page::Calendar);
    let reads = |w: &Window| w.host.asked.iter().filter(|a| *a == "themes").count();
    assert_eq!(reads(&w), 1);
    let scene = w.scene();
    assert!(scene.calendar.is_none() && scene.controls.widget(Id::Path).is_none());
    assert!(!scene.controls.widget(Id::View).unwrap().enabled);

    w.choose(Id::Click, 1);
    w.choose(Id::View, 2);
    let picture = w.data().preview.calendar.expect("a picture");
    assert!(picture.name.contains("Months, stacked"), "{}", picture.name);
    for size in [MINIMUM_SIZE, PREFERRED_SIZE, (1200, 900)] {
        for dpi in [96, 144, 240] {
            (w.size, w.dpi) = (size, dpi);
            let scene = w.scene();
            let preview = scene.controls.widget(Id::Preview).unwrap().rect;
            let (rect, scaled) = scene.calendar.unwrap();
            assert!(scaled <= dpi);
            assert!(rect.left >= preview.left && rect.right <= preview.right);
            assert!(rect.top >= preview.top);
            assert!(rect.bottom <= preview.bottom - super::scene::taskbar_height(dpi));
            assert_eq!(
                CalendarLayout::new(scaled, picture.options).size.width,
                rect.width()
            );
        }
    }
    (w.size, w.dpi) = (PREFERRED_SIZE, 96);
    w.choose(Id::Click, 2);
    assert!(w.controls().widget(Id::Path).is_some() && w.scene().calendar.is_none());
    assert!(!w.calendar().path_message.is_empty());
    assert_eq!(w.click(Id::Browse), [Effect::Browse]);
}

#[test]
fn a_letter_picks_an_entry_of_a_closed_list() {
    let mut w = Window::at(Page::Position);
    let scene = w.controls();
    w.view.set_focus(&scene, Id::Location);
    assert_eq!(w.key(Key::Char('T')), [Effect::Reload]);
    assert_eq!(w.position().location, "Top of the screen");
    assert!(w.view.popup.is_none());
}

#[test]
fn startup_acts_at_once_and_is_read_when_the_page_is_shown() {
    let mut w = Window::new();
    assert!(!w.host.asked.contains(&"startup state".to_owned()));
    w.show(Page::General);
    w.click(Id::Startup);
    assert!(w.host.asked.contains(&"startup Enable".to_owned()));
    assert!(!w.data().can_apply);
    let Content::General(general) = w.data().content else {
        panic!("not General")
    };
    assert!(general.startup.on && !general.startup_feedback.is_empty());
    w.click(Id::TemplateLinks);
    assert_eq!(w.host.links, Links::On);
}

#[test]
fn the_report_is_written_for_the_support_page_and_copied_as_shown() {
    let mut w = Window::new();
    assert!(!w.host.asked.contains(&"log".to_owned()));
    w.show(Page::Support);
    let report = w.data().field_text(Id::Report).unwrap().to_owned();
    assert!(report.contains("ElevenClock-rs"));
    w.click(Id::Copy);
    assert_eq!(w.host.asked.last(), Some(&format!("copy {report}")));
    assert!(!w.session.waiting());
    w.click(Id::Refresh);
    assert!(
        w.session.waiting(),
        "the app passes on every change until the refresh is read"
    );
    w.host.diagnostics.discovery_completed += 1;
    w.session.runtime_changed(&mut w.host);
    let Content::Support(support) = w.data().content else {
        panic!("not Support")
    };
    assert_eq!(support.feedback, "Status refreshed.");
    assert!(!w.session.waiting());
    assert!(w.controls().widget(Id::Restart).is_none());

    w.click(Id::CheckNow);
    assert_eq!(w.data().status, "Checking\u{2026}");
    assert!(!w.controls().widget(Id::CheckNow).unwrap().enabled);
    w.host.checking = false;
    w.session.update_check_ended(None);
    assert_eq!(w.data().status, "");
}

/// Which version has something to announce is the build's, so the banner of an
/// update is put into the page's values here.
#[test]
fn the_banner_of_an_update_comes_first_and_can_be_dismissed() {
    for page in Page::ALL {
        let mut w = Window::at(page);
        let mut data = w.data();
        data.banner = Some(Banner::Updated("10.20.30".into()));
        check_layout("updated", &data);
        let scene = scene_of(&data, PREFERRED_SIZE, 96, Scroll::default());
        let first = scene
            .controls
            .widgets
            .iter()
            .find(|w| w.focusable())
            .unwrap();
        assert_eq!(first.id, Id::BannerWhatsNew);
    }
    let mut w = Window::new();
    w.perform(vec![Act::Press(Id::BannerDismiss)]);
    assert_eq!(w.host.asked.last().unwrap(), "announcement ended");
}

#[test]
fn nothing_is_measured_without_a_change() {
    let mut w = Window::new();
    let checks = w.host.checks;
    for _ in 0..3 {
        let _ = w.data();
        w.key(Key::Tab);
    }
    w.set(Id::Format, "%H:%M\n%g%V.%u");
    assert_eq!(w.host.checks, checks, "the same text is no change");
    w.set(Id::Format, "%H:%M");
    assert_eq!(w.host.checks, checks + 1);
}

#[test]
fn an_unchanged_window_draws_the_same_commands() {
    let mut w = Window::new();
    let chrome = Chrome::new(Appearance::Normal {
        dark: false,
        accent: None,
    });
    let measure = Approximate { dpi: 96 };
    let data = w.data();
    let scene = w.scene();
    let first = paint(&scene, &w.view, chrome, &data.preview, &measure);
    w.view.pointer_move(&scene.controls, 1, 1);
    assert_eq!(
        paint(&scene, &w.view, chrome, &data.preview, &measure),
        first
    );
    let ok = scene.controls.widget(Id::Ok).unwrap().rect;
    w.view
        .pointer_move(&scene.controls, ok.left + 1, ok.top + 1);
    assert_ne!(
        paint(&scene, &w.view, chrome, &data.preview, &measure),
        first
    );
}

/// The window draws again after a move only if the view says that it shows, so
/// nothing else may be waiting to be drawn then: on any page, after anything.
#[test]
fn a_move_that_changes_nothing_leaves_the_picture_as_it_was() {
    let chrome = Chrome::new(Appearance::Normal {
        dark: false,
        accent: None,
    });
    let mut seed = 1u32;
    // xorshift
    let mut random = move |below: i32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 1) as i32 % below
    };
    // As `Surface::try_render` in `native.rs`.
    let render = |view: &mut View, data: &PageData, size| {
        let measure = Approximate { dpi: 96 };
        let mut scene = layout(data, size, 96, view.scroll, &measure);
        view.settle(&scene.controls);
        if view.scroll != scene.controls.scroll() {
            scene = layout(data, size, 96, view.scroll, &measure);
        }
        let mut cmds = paint(&scene, view, chrome, &data.preview, &measure);
        if let Some(popup) = &view.popup {
            cmds.extend(paint_popup(popup, (200, 300), chrome, 96));
        }
        (scene, cmds)
    };
    let (mut still, mut moved) = (0, 0);
    for (state, mut w) in states() {
        w.size = MINIMUM_SIZE;
        let mut data = w.data();
        let (mut scene, mut shown) = render(&mut w.view, &data, w.size);
        for step in 0..150 {
            let (x, y) = (random(w.size.0), random(w.size.1));
            let changed = match random(10) {
                0 => w.view.wheel(&scene.controls, random(480) - 240),
                1 => {
                    let keys = [Key::Tab, Key::Down, Key::End, Key::PageUp, Key::Space];
                    let key = keys[random(5) as usize];
                    let (acts, _) = w.view.key(&scene.controls, key, Modifiers::default(), 0);
                    w.perform(acts);
                    data = w.data();
                    true
                }
                2 => {
                    w.view.pointer_down(&scene.controls, x, y);
                    data = w.data();
                    true
                }
                3 => {
                    let acts = w.view.pointer_up(&scene.controls, x, y);
                    w.perform(acts);
                    data = w.data();
                    true
                }
                4 => {
                    w.view.pointer_leave();
                    true
                }
                5 | 6 => w.view.popup_hover(random(10) as usize),
                _ => w.view.pointer_move(&scene.controls, x, y),
            };
            if changed {
                moved += 1;
                (scene, shown) = render(&mut w.view, &data, w.size);
                continue;
            }
            still += 1;
            let before = w.view.clone();
            let again = render(&mut w.view, &data, w.size);
            assert!(again.1 == shown, "{state}, step {step}: something was due");
            assert_eq!(w.view, before, "{state}, step {step}");
            assert_eq!(
                again.0.controls.scroll(),
                scene.controls.scroll(),
                "{state}, step {step}"
            );
        }
    }
    assert!(still > 1000 && moved > 1000, "{still} and {moved}");
}

const LONG: &str = "An Unusually Long Font Family Name Semibold Condensed Extended Display";

/// Every message and long names, on whichever page this is.
fn crowded(data: &mut PageData) {
    let message = || {
        "This does not fit the clock space on the primary taskbar (needs 140 \u{d7} 40 px, 96 \
         \u{d7} 48 px available) even at 6 pt. Use a shorter format or fewer lines."
            .to_owned()
    };
    data.status = "Settings were not saved. The settings file could not be written. Your \
        previous settings are preserved."
        .into();
    match &mut data.content {
        Content::Clock(c) => {
            c.format_message = message();
            c.font_message = "Font family not found on this PC.".into();
            c.color_warning = "The text color is hard to read on the background color.".into();
            c.font = LONG.into();
            c.start = LONG.into();
            c.saved = LONG.into();
        }
        Content::Position(p) => {
            p.extra_width.1 = message();
            p.x_offset.1 = message();
            p.y_offset.1 = message();
        }
        Content::Calendar(c) => {
            c.path = format!(r"C:\{LONG}\{LONG}.exe");
            c.path_message = message();
            c.theme = LONG.into();
            c.theme_notice = message();
        }
        Content::General(g) => {
            g.startup_feedback = message();
            g.links = message();
        }
        Content::Support(s) => {
            s.feedback = message();
            s.version = format!("ElevenClock-rs 10.20.30 (managed) {LONG}");
        }
        Content::Guide(guide) => {
            guide.format_message = message();
            guide.startup_message = message();
            guide.calendar_hint = message();
            guide.view = LONG.into();
            for (_, answer) in guide.answers.iter_mut().flatten() {
                *answer = LONG.into();
            }
            guide.step.title = LONG.into();
            guide.step.text = message();
            for part in &mut guide.step.parts {
                match part {
                    Part::Text(name, what) => (*name, *what) = (LONG.into(), message()),
                    Part::Tips(all) => all.fill((LONG.into(), message())),
                    Part::Note(what) | Part::Bar { text: what, .. } => *what = message(),
                    Part::Link { title, hint, .. } => {
                        (*title, *hint) = (LONG.into(), message());
                    }
                    _ => {}
                }
            }
        }
        Content::Container(_, page) => {
            for row in &mut page.rows {
                match row {
                    Row::Heading(_) | Row::Buttons(_) => {}
                    Row::Facts(all) => {
                        for (name, what) in all.iter_mut().skip(1) {
                            *name = LONG.into();
                            *what = message();
                        }
                    }
                    Row::Switch { of, .. } | Row::Button { of, .. } | Row::Color { of, .. } => {
                        of.hint = message();
                    }
                    Row::Text {
                        of, message: wrong, ..
                    } => {
                        of.hint = message();
                        *wrong = message();
                    }
                    Row::Choice {
                        of,
                        choices,
                        selected,
                    } => {
                        of.hint = message();
                        *choices = vec![LONG.into()];
                        *selected = Some(0);
                    }
                }
            }
        }
    }
}

fn overlaps(a: ClientRect, b: ClientRect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

#[test]
fn nothing_overlaps_or_is_cut_off_at_any_size_and_scaling() {
    for (state, mut w) in states() {
        let plain = w.data();
        let mut full = plain.clone();
        crowded(&mut full);
        check_layout(state, &plain);
        check_layout(state, &full);
    }
}

fn check_layout(state: &str, data: &PageData) {
    {
        {
            for dpi in [96, 120, 144, 192, 240] {
                for size in [MINIMUM_SIZE, (640, 480), PREFERRED_SIZE, (1200, 900)] {
                    let scene = scene_of(data, size, dpi, Scroll::default());
                    let measure = Approximate { dpi };
                    let (width, height) = px(size, dpi);
                    let what = format!("{state} {size:?} at {dpi}");
                    let controls: Vec<_> = scene
                        .controls
                        .widgets
                        .iter()
                        .filter(|w| w.focusable())
                        .collect();
                    for (at, a) in controls.iter().enumerate() {
                        let r = a.rect;
                        assert!(r.left >= 0 && r.right <= width, "{what}: {:?} {r:?}", a.id);
                        if a.area == Area::Fixed {
                            assert!(r.top >= 0 && r.bottom <= height, "{what}: {:?} {r:?}", a.id);
                        }
                        for b in &controls[at + 1..] {
                            if a.area == b.area {
                                assert!(!overlaps(r, b.rect), "{what}: {:?} on {:?}", a.id, b.id);
                            }
                        }
                    }
                    // No text is under a control.
                    for text in scene.controls.widgets.iter().filter(|w| {
                        matches!(
                            w.kind,
                            Kind::Text { .. } | Kind::Message { .. } | Kind::Heading
                        )
                    }) {
                        for control in controls.iter().filter(|c| c.area == text.area) {
                            assert!(
                                !overlaps(text.rect, control.rect),
                                "{what}: {} under {:?}",
                                text.text,
                                control.id
                            );
                        }
                    }
                    // Buttons hold their captions.
                    for widget in &controls {
                        if matches!(widget.kind, Kind::Button | Kind::Primary | Kind::Chip) {
                            assert!(
                                measure.width(&widget.text, Font::Body) <= widget.rect.width()
                                    || widget.kind == Kind::Chip,
                                "{what}: {}",
                                widget.text
                            );
                        }
                    }
                    // Text stays inside its card, and cards inside the window.
                    let cards: Vec<_> = scene
                        .controls
                        .widgets
                        .iter()
                        .filter(|w| w.kind == Kind::Card)
                        .collect();
                    for card in &cards {
                        assert!(card.rect.right <= width, "{what}");
                    }
                    // The guide has text without one.
                    let guide = matches!(data.content, Content::Guide(_));
                    for widget in scene.controls.widgets.iter().filter(|w| {
                        matches!(w.kind, Kind::Text { .. } | Kind::Message { .. })
                            && w.area == Area::Page
                            && !guide
                    }) {
                        assert!(
                            cards.iter().any(|c| c.rect.left <= widget.rect.left
                                && c.rect.right >= widget.rect.right
                                && c.rect.top <= widget.rect.top
                                && c.rect.bottom >= widget.rect.bottom),
                            "{what}: {} leaves its card",
                            widget.text
                        );
                    }
                    // The footer holds its status.
                    if let Some(status) = scene.controls.widget(Id::Status) {
                        assert!(
                            status.rect.bottom <= height
                                && status.rect.top >= scene.controls.page.viewport.bottom,
                            "{what}"
                        );
                        for id in [Id::Reset, Id::Ok] {
                            let button = scene.controls.widget(id);
                            assert!(
                                button.is_none_or(|b| !overlaps(status.rect, b.rect)),
                                "{what}"
                            );
                        }
                    }
                    assert!(
                        scene.controls.page.viewport.height() > scale_dip(80, dpi),
                        "{what}"
                    );
                    // A list shows at least one entry and does not run into the page.
                    if let Some(list) = scene.controls.list {
                        assert!(list.viewport.height() >= scale_dip(34, dpi), "{what}");
                        assert!(
                            !scene.controls.beside
                                || list.viewport.right < scene.controls.page.viewport.left,
                            "{what}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn every_control_can_be_scrolled_into_view_and_has_a_name() {
    for (state, mut w) in states() {
        w.size = MINIMUM_SIZE;
        let ids: Vec<Id> = w
            .controls()
            .widgets
            .iter()
            .filter(|w| w.focusable())
            .map(|w| w.id)
            .collect();
        for id in ids {
            let scene = w.controls();
            w.view.set_focus(&scene, id);
            let scene = w.controls();
            let widget = scene.widget(id).unwrap();
            // A long text can be taller than a low window shows.
            if scene
                .pane(widget.area)
                .is_none_or(|pane| widget.rect.height() <= pane.viewport.height())
            {
                assert_eq!(scene.visible(widget), Some(widget.rect), "{state} {id:?}");
            }
            assert!(!widget.name().is_empty(), "{state} {id:?} has no name");
        }
    }
}

/// The clock is a window of its own and would cover the lines around it.
#[test]
fn the_clock_leaves_the_lines_of_the_preview_alone() {
    for dpi in [96, 120, 144, 168, 192, 240] {
        let mut w = Window::new();
        w.dpi = dpi;
        let scene = w.scene();
        let line = scale_dip(1, dpi);
        let preview = scene.controls.widget(Id::Preview).unwrap().rect;
        let taskbar = preview.bottom - super::scene::taskbar_height(dpi);
        assert!(scene.clock.top >= taskbar + line, "{dpi}");
        assert!(scene.clock.bottom <= preview.bottom - line, "{dpi}");
        assert_eq!(scene.clock.height(), scale_dip(48, dpi), "{dpi}");
    }
}

/// A touchpad sends a notch in small parts, which move as far as the notch does.
#[test]
fn small_turns_of_the_wheel_add_up_to_a_notch() {
    let mut w = Window::new();
    w.size = MINIMUM_SIZE;
    let turn = |w: &mut Window, delta| {
        let scene = w.controls();
        w.view.wheel(&scene, delta);
        w.view.scroll.page
    };
    assert_eq!(turn(&mut w, -120), 60);
    assert_eq!(turn(&mut w, 120), 0);
    assert_eq!([-1, -1, -1, -57].map(|d| turn(&mut w, d)), [0, 1, 1, 30]);
    w.click(Id::More);
    assert_eq!(w.view.popup.as_ref().map(|p| p.first), Some(0));
    turn(&mut w, -39);
    assert_eq!(w.view.popup.as_ref().map(|p| p.first), Some(0));
    turn(&mut w, -81);
    assert_eq!(w.view.popup.as_ref().map(|p| p.first), Some(3));
}

/// Several turns can share a frame, and come as far as with a frame for each.
#[test]
fn turns_of_the_wheel_before_a_frame_add_up() {
    let mut w = Window::new();
    w.size = MINIMUM_SIZE;
    let old = w.controls();
    let max = old.page.max_scroll;
    assert!(max > 120);
    let turn = |w: &mut Window, delta| (w.view.wheel(&old, delta), w.view.scroll.page);
    assert_eq!(turn(&mut w, 120), (false, 0), "already at the top");
    assert_eq!(turn(&mut w, -120), (true, 60));
    assert_eq!(turn(&mut w, -120), (true, 120));
    assert_eq!(turn(&mut w, -1), (false, 120), "less than a pixel");
    assert_eq!(turn(&mut w, -12_000), (true, max));
    assert_eq!(turn(&mut w, -120), (false, max), "already at the end");
    assert_eq!(turn(&mut w, 120), (true, max - 60));
}

#[test]
fn a_list_opens_below_or_where_there_is_room() {
    let area = ClientRect::new(0, 0, 1024, 720);
    let metrics = (200, 30, 4);
    let low = ClientRect::new(900, 660, 100, 32);
    let (rect, rows) = place_list(low, area, metrics, 40);
    assert_eq!((rect.bottom, rows), (660, 12));
    assert!(rect.right <= area.right);
    let (rect, rows) = place_list(ClientRect::new(10, 10, 300, 32), area, metrics, 3);
    assert_eq!(
        (rect.top, rect.width(), rect.height(), rows),
        (42, 300, 98, 3)
    );
}

// Pictures: the display list as SVG, to look at on a machine without Windows.

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn svg(cmds: &[Cmd], (width, height): (i32, i32), dpi: u32, out: &mut String) {
    let measure = Approximate { dpi };
    let mut clips = 0;
    for cmd in cmds {
        match cmd {
            Cmd::Rect {
                rect: r,
                radius,
                fill,
                stroke,
            } => {
                let (color, wide) = stroke.map_or(("none".into(), 0), |(c, w)| (hex(c), w));
                let half = f64::from(wide) / 2.0;
                let _ = write!(
                    out,
                    r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="{}" stroke="{color}" stroke-width="{wide}"/>"#,
                    f64::from(r.left) + half,
                    f64::from(r.top) + half,
                    f64::from(r.width()) - half * 2.0,
                    f64::from(r.height()) - half * 2.0,
                    fill.map_or("none".into(), hex),
                );
            }
            Cmd::Line {
                from,
                to,
                width,
                color,
            } => {
                let _ = write!(
                    out,
                    r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{width}" stroke-linecap="round"/>"#,
                    from.0,
                    from.1,
                    to.0,
                    to.1,
                    hex(*color)
                );
            }
            Cmd::Text {
                rect,
                text,
                font,
                color,
                align,
                wrap,
            } => {
                let lines = if *wrap {
                    measure.wrap(text, *font, rect.width())
                } else {
                    text.split('\n').map(str::to_owned).collect()
                };
                text_lines(out, &measure, *rect, &lines, *font, *color, *align);
            }
            Cmd::EditText {
                rect,
                text,
                font,
                color,
            } => {
                // The control shows what fits, from the top.
                let many = (rect.height() / measure.line(*font)).max(1) as usize;
                let long = rect.height() >= measure.line(*font) * 2;
                let mut lines: Vec<_> = if long {
                    measure.wrap(text, *font, rect.width())
                } else {
                    text.split('\n').map(str::to_owned).collect()
                };
                lines.truncate(many);
                let id = format!("e{}", out.len());
                let _ = write!(
                    out,
                    r#"<clipPath id="{id}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath><g clip-path="url(#{id})">"#,
                    rect.left,
                    rect.top,
                    rect.width(),
                    rect.height()
                );
                let shown = if long {
                    ClientRect {
                        bottom: rect.top + measure.line(*font) * lines.len() as i32,
                        ..*rect
                    }
                } else {
                    *rect
                };
                text_lines(out, &measure, shown, &lines, *font, *color, Align::Left);
                out.push_str("</g>");
            }
            Cmd::Clip(r) => {
                clips += 1;
                let id = format!("c{}", out.len());
                let _ = write!(
                    out,
                    r#"<clipPath id="{id}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath><g clip-path="url(#{id})">"#,
                    r.left,
                    r.top,
                    r.width(),
                    r.height()
                );
            }
            Cmd::Unclip => {
                clips -= 1;
                out.push_str("</g>");
            }
        }
    }
    assert_eq!(clips, 0);
    let _ = (width, height);
}

fn text_lines(
    out: &mut String,
    measure: &Approximate,
    rect: ClientRect,
    lines: &[String],
    font: Font,
    color: Rgb,
    align: Align,
) {
    let line = measure.line(font);
    let size = measure.size(font);
    let top = rect.top + (rect.height() - line * lines.len() as i32) / 2;
    for (at, text) in lines.iter().enumerate() {
        if text.is_empty() {
            continue;
        }
        let wide = measure.width(text, font);
        let x = match align {
            Align::Left => rect.left,
            Align::Center => rect.left + (rect.width() - wide) / 2,
        };
        let y = top + line * at as i32 + line * 3 / 4;
        let family = if font == Font::Mono {
            "Consolas, 'DejaVu Sans Mono', monospace"
        } else {
            "'Segoe UI Variable Text', 'Segoe UI', 'Open Sans', 'Noto Sans', sans-serif"
        };
        let weight = if font.bold() { 600 } else { 400 };
        let _ = write!(
            out,
            r#"<text x="{x}" y="{y}" font-family="{family}" font-size="{size}" font-weight="{weight}" fill="{}" textLength="{wide}" lengthAdjust="spacingAndGlyphs" xml:space="preserve">{}</text>"#,
            hex(color),
            escape(text)
        );
    }
}

#[test]
fn only_the_pages_that_change_the_clock_have_a_preview_of_it() {
    let mut w = Window::new();
    for page in Page::ALL {
        w.show(page);
        let scene = w.controls();
        let clock = matches!(page, Page::Clock | Page::Position | Page::Calendar);
        assert_eq!(scene.widget(Id::Preview).is_some(), clock, "{page:?}");
        assert!(scene.widget(Id::Reset).unwrap().enabled, "{page:?}");
    }
}

/// The preview's clocks, which the window draws with the clock's own code.
fn clock_svg(out: &mut String, scene: &Scene, data: &PageData, dpi: u32) {
    let p = &data.preview;
    let color = if p.stale {
        session::dimmed(p.text, p.background)
    } else {
        p.text
    };
    let line = scale_dip(16, dpi);
    let clocks = std::iter::once(scene.clock).chain(scene.second_clock);
    for r in clocks.filter(|r| r.width() > 0) {
        if p.background != p.taskbar {
            let _ = write!(
                out,
                r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
                r.left,
                r.top,
                r.width(),
                r.height(),
                hex(p.background)
            );
        }
        let top = r.top + (r.height() - line * p.lines.len() as i32) / 2;
        for (at, text) in p.lines.iter().enumerate() {
            let _ = write!(
                out,
                r#"<text x="{}" y="{}" text-anchor="middle" font-family="'Segoe UI', 'Noto Sans', sans-serif" font-size="{}" fill="{}">{}</text>"#,
                (r.left + r.right) / 2,
                top + line * at as i32 + line * 3 / 4,
                scale_dip(12, dpi),
                hex(color),
                escape(text)
            );
        }
    }
}

/// A stand-in for the calendar, from the layout the real drawing uses: enough to
/// see where it is and how large.
fn calendar_svg(out: &mut String, scene: &Scene, data: &PageData, chrome: Chrome) {
    let (Some((at, dpi)), Some(picture)) = (scene.calendar, data.preview.calendar.as_deref())
    else {
        return;
    };
    let layout = CalendarLayout::new(dpi, picture.options);
    let colors = picture.style.colors;
    let _ = write!(
        out,
        r#"<g transform="translate({} {})"><rect width="{}" height="{}" rx="{}" fill="{}" stroke="{}"/>"#,
        at.left,
        at.top,
        at.width(),
        at.height(),
        layout.corner_radius_px,
        hex(colors.background),
        hex(chrome.line),
    );
    let mut text = |r: ClientRect, value: &str| {
        let size = scale_dip(12, dpi);
        let _ = write!(
            out,
            r#"<text x="{}" y="{}" text-anchor="middle" font-family="'Noto Sans', sans-serif" font-size="{size}" fill="{}">{}</text>"#,
            (r.left + r.right) / 2,
            (r.top + r.bottom) / 2 + size / 3,
            hex(colors.text),
            escape(value)
        );
    };
    text(layout.header_title, "December 2026");
    for (row, days) in layout.day_cells.iter().enumerate() {
        for (column, cell) in days.iter().enumerate() {
            text(*cell, &(row * 7 + column + 1).to_string());
        }
    }
    if let Some(button) = layout.today_button {
        text(button, "Today");
    }
    if let Some(button) = layout.copy_button {
        text(button, "Copy");
    }
    out.push_str("</g>");
}

fn picture(w: &mut Window, chrome: Chrome) -> String {
    let data = w.data();
    picture_of(&w.view, w.dpi, w.size, &data, chrome)
}

fn picture_of(view: &View, dpi: u32, size: (i32, i32), data: &PageData, chrome: Chrome) -> String {
    let scene = scene_of(data, size, dpi, view.scroll);
    let measure = Approximate { dpi };
    let (width, height) = scene.controls.size;
    let mut body = String::new();
    svg(
        &paint(&scene, view, chrome, &data.preview, &measure),
        scene.controls.size,
        dpi,
        &mut body,
    );
    if scene
        .controls
        .widget(Id::Preview)
        .is_some_and(|p| scene.controls.visible(p).is_some())
    {
        clock_svg(&mut body, &scene, data, dpi);
        calendar_svg(&mut body, &scene, data, chrome);
    }
    if let Some(popup) = &view.popup {
        let owner = scene.controls.widget(popup.owner).unwrap().rect;
        let (row, border) = list_metrics(dpi);
        let (rect, _) = place_list(
            owner,
            ClientRect::new(0, 0, width, height),
            (scale_dip(230, dpi), row, border),
            popup.items.len(),
        );
        let _ = write!(
            body,
            r#"<g transform="translate({} {})">"#,
            rect.left, rect.top
        );
        svg(
            &paint_popup(popup, (rect.width(), rect.height()), chrome, dpi),
            (rect.width(), rect.height()),
            dpi,
            &mut body,
        );
        body.push_str("</g>");
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>"#
    )
}

/// `SETTINGS_WINDOW_SHOTS=folder cargo test -p clock-windows --lib pictures -- --ignored`
#[test]
#[ignore = "writes pictures for a person to look at"]
fn pictures() {
    let folder = std::path::PathBuf::from(
        std::env::var_os("SETTINGS_WINDOW_SHOTS").expect("SETTINGS_WINDOW_SHOTS"),
    );
    std::fs::create_dir_all(&folder).unwrap();
    let appearances = [
        (
            "light",
            Appearance::Normal {
                dark: false,
                accent: None,
            },
            SystemAppearance::Light,
        ),
        (
            "dark",
            Appearance::Normal {
                dark: true,
                accent: None,
            },
            SystemAppearance::Dark,
        ),
        (
            "high-contrast",
            Appearance::HighContrast(SystemColors {
                window: Rgb::new(0, 0, 0),
                window_text: Rgb::new(255, 255, 255),
                button: Rgb::new(0, 0, 0),
                button_text: Rgb::new(255, 255, 255),
                highlight: Rgb::new(26, 235, 255),
                highlight_text: Rgb::new(0, 0, 0),
                gray_text: Rgb::new(63, 242, 63),
            }),
            SystemAppearance::HighContrast {
                background: Rgb::new(0, 0, 0),
                foreground: Rgb::new(255, 255, 255),
            },
        ),
    ];
    let save = |name: String, svg: String| {
        std::fs::write(folder.join(format!("{name}.svg")), svg).unwrap();
    };
    for (theme, appearance, system) in appearances {
        let chrome = Chrome::new(appearance);
        // Every page and state: as the window opens, and the whole of it.
        for tall in [false, true] {
            for (state, mut w) in states() {
                let slug = state.replace(' ', "-");
                w.host.system = system;
                if tall {
                    w.size = (PREFERRED_SIZE.0, 1400);
                    w.view.focus = Id::Nav(w.view.page);
                }
                let height = if tall { "-tall" } else { "" };
                save(format!("{slug}-{theme}{height}"), picture(&mut w, chrome));
            }
        }
        for page in Page::ALL {
            let slug = page.title().to_lowercase();
            // At the smallest size, and scaled.
            let mut w = Window::at(page);
            w.host.system = system;
            w.size = MINIMUM_SIZE;
            save(format!("{slug}-{theme}-small"), picture(&mut w, chrome));
            let mut w = Window::at(page);
            w.host.system = system;
            w.dpi = 192;
            save(format!("{slug}-{theme}-200"), picture(&mut w, chrome));
        }
        let mut w = Window::new();
        w.host.system = system;
        w.size = (PREFERRED_SIZE.0, 1100);
        w.set(Id::Format, "%H:%M %Q\n%g%V.%u");
        w.session
            .set_color(&mut w.host, Id::TextColor, FontColor::new(110, 110, 110));
        w.session
            .set_color(&mut w.host, Id::Background, FontColor::new(140, 140, 140));
        w.key_with(Key::Char('F'), ALT);
        save(format!("clock-{theme}-invalid"), picture(&mut w, chrome));
        let mut w = Window::new();
        w.host.system = system;
        w.key_with(Key::Char('Y'), ALT);
        w.key(Key::Space);
        save(format!("clock-{theme}-list"), picture(&mut w, chrome));
        // The calendar at the other side, in its widest view, with a problem.
        let mut w = Window::at(Page::Position);
        w.host.system = system;
        w.click(Id::OnLeft);
        w.show(Page::Calendar);
        w.choose(Id::Click, 1);
        w.choose(Id::View, 3);
        save(
            format!("calendar-wide-left-{theme}"),
            picture(&mut w, chrome),
        );
        let mut w = Window::at(Page::Position);
        w.host.system = system;
        w.click(Id::CoverNotifications);
        w.set(Id::ExtraWidth, "60");
        w.set(Id::Offset, "900");
        let effects = w.click(Id::Apply);
        assert!(!effects.is_empty());
        save(format!("position-invalid-{theme}"), picture(&mut w, chrome));
        let mut data = Window::new();
        data.host.system = system;
        let mut page = data.data();
        page.banner = Some(Banner::Updated("10.20.30".into()));
        save(
            format!("updated-{theme}"),
            picture_of(&data.view, data.dpi, data.size, &page, chrome),
        );
    }
}

#[test]
fn the_startup_status_names_the_controls_this_window_has() {
    let registered = r"C:\Old\elevenclock-rs.exe".to_owned();
    for state in [
        StartupState::DisabledInWindows,
        StartupState::Stale(Stale::Unrecognised),
        StartupState::Stale(Stale::Missing {
            registered: registered.clone(),
        }),
        StartupState::Stale(Stale::OtherCopy { registered }),
    ] {
        let host = FakeHost {
            startup: Some(state),
            ..FakeHost::default()
        };
        let mut w = Window::with(host, controller());
        w.show(Page::General);
        let text = w.controls().widget(Id::StartupInfo).unwrap().text.clone();
        assert!(!text.contains("checkbox"), "{text}");
        assert!(!text.contains("startup entry to "), "{text}");
    }
}

#[test]
fn the_names_switch_shows_in_the_preview_and_the_token_list() {
    let mut w = Window::new();
    w.set(Id::Format, "%A");
    assert_eq!(w.data().preview.lines, ["Sunday"]);
    w.click(Id::WindowsNames);
    assert!(w.clock().windows_names);
    assert_eq!(w.data().preview.lines, ["zondag"]);
    w.click(Id::More);
    let popup = format!("{:?}", w.view.popup.as_ref().unwrap());
    assert!(popup.contains("maandag"), "{popup}");
    w.key(Key::Escape);

    // The regional format changes while the window is open.
    w.host.date_names = Names::default();
    w.session.runtime_changed(&mut w.host);
    assert_eq!(w.data().preview.lines, ["Sunday"]);

    w.click(Id::Apply);
    assert!(w.host.applied.last().unwrap().windows_date_names());
    w.click(Id::Reset);
    assert!(!w.clock().windows_names);
}

#[test]
fn the_tooltip_switch_shows_its_format_which_is_checked() {
    let mut w = Window::new();
    assert!(w.clock().tooltip, "on by default");
    assert_eq!(w.clock().tooltip_format, clock_core::TOOLTIP_FORMAT);
    w.set(Id::TooltipFormat, "%Q");
    assert!(w.clock().tooltip_message.contains("%Q"));
    assert!(w.controls().widget(Id::TooltipMessage).is_some());
    assert!(w.clock().format_message.is_empty());

    w.click(Id::Tooltip);
    assert!(!w.clock().tooltip);
    assert!(w.controls().widget(Id::TooltipFormat).is_none());
    assert!(w.clock().tooltip_message.is_empty());

    w.click(Id::Tooltip);
    w.set(Id::TooltipFormat, "%Y");
    w.click(Id::Apply);
    let applied = w.host.applied.last().unwrap();
    assert_eq!(applied.tooltip_format_source(), "%Y");
}

#[test]
fn the_preview_shows_the_tooltip_while_its_format_is_edited() {
    let mut w = Window::new();
    let chrome = Chrome::new(Appearance::Normal {
        dark: false,
        accent: None,
    });
    // The drawn tooltip, if any, and its color.
    let drawn = |w: &mut Window, text: &str| {
        let (data, scene) = (w.data(), w.scene());
        let measure = Approximate { dpi: 96 };
        paint(&scene, &w.view, chrome, &data.preview, &measure)
            .into_iter()
            .find_map(|cmd| match cmd {
                Cmd::Text { text: t, color, .. } if t == text => Some(color),
                _ => None,
            })
    };
    let date = "Sunday 27 December 2026";
    let before = w.scene();
    assert_eq!(
        drawn(&mut w, date),
        None,
        "not while something else is used"
    );
    w.view.focus = Id::TooltipFormat;
    let plain = drawn(&mut w, date).expect("shown");
    assert_eq!(w.scene(), before, "nothing moves for it");
    let name = &before.controls.widget(Id::Preview).unwrap().name;
    assert_eq!(name, &format!("Preview: 16:42, 2652.7. Tooltip: {date}"));

    // A mistake keeps the last one, dimmed.
    w.set(Id::TooltipFormat, "%Q");
    assert_ne!(drawn(&mut w, date), Some(plain));
    assert!(drawn(&mut w, date).is_some());

    // As typed, with the names and the zone of the draft, over more lines.
    w.session.controller.set_windows_date_names(true);
    w.session.controller.set_second_zone("UTC");
    w.set(Id::TooltipFormat, "%A\n%{%H:%M%}\n%Y");
    assert_eq!(drawn(&mut w, "zondag\n15:42\n2026"), Some(plain));
    let more = w.scene();
    let height = |scene: &Scene| scene.controls.widget(Id::Preview).unwrap().rect.height();
    assert!(height(&more) > height(&before));

    w.click(Id::Tooltip);
    assert!(w.data().preview.tooltip.is_none(), "turned off");
    assert_eq!(height(&w.scene()), height(&before));
    w.click(Id::Tooltip);
    w.show(Page::Position);
    assert!(w.data().preview.tooltip.is_none(), "another page");
}

#[test]
fn the_tooltip_in_the_preview_is_inside_it_and_beside_the_clock() {
    for (state, mut w) in states() {
        for (on_left, y) in [(false, "0"), (true, "0"), (false, "-60"), (false, "-30")] {
            w.session.controller.set_clock_on_left(on_left);
            w.session.controller.set_y_offset(y);
            w.session.evaluate(&mut w.host);
            for dpi in [96, 120, 144, 168, 192, 240] {
                w.dpi = dpi;
                for size in [MINIMUM_SIZE, PREFERRED_SIZE, (1200, 900)] {
                    w.size = size;
                    let scene = w.scene();
                    let Some(r) = scene.tooltip else {
                        assert!(w.data().preview.tooltip.is_none());
                        continue;
                    };
                    let strip = scene.controls.widget(Id::Preview).unwrap().rect;
                    let what = format!("{state} {on_left} {y} {size:?} at {dpi}");
                    assert!(
                        r.left > strip.left && r.right < strip.right,
                        "{what}: {r:?}"
                    );
                    assert!(
                        r.top > strip.top && r.bottom < strip.bottom,
                        "{what}: {r:?}"
                    );
                    assert!(!overlaps(r, scene.clock), "{what}: {r:?}");
                }
            }
        }
    }
}

#[test]
fn the_names_switch_is_offered_only_while_something_writes_names() {
    let mut w = Window::new();
    let offered = |w: &mut Window| w.controls().widget(Id::WindowsNames).is_some();
    w.set(Id::Format, "%H:%M");
    assert!(offered(&mut w), "the tooltip writes them");
    w.click(Id::WindowsNames);
    w.click(Id::Tooltip);
    assert!(!offered(&mut w));
    assert!(w.clock().windows_names, "the choice is kept");

    // Typing a token does not make the row come and go.
    w.set(Id::Format, "%A");
    assert!(offered(&mut w));
    w.set(Id::Format, "%A %");
    assert!(offered(&mut w));
    w.set(Id::Format, "%H");
    assert!(!offered(&mut w));
    w.set(Id::Format, "%H %");
    assert!(!offered(&mut w));

    // The ElevenClock calendar writes them too.
    w.show(Page::Calendar);
    w.choose(Id::Click, 1);
    w.show(Page::Clock);
    assert!(offered(&mut w));
}

#[test]
fn a_tooltip_format_without_names_does_not_offer_the_switch() {
    let mut w = Window::new();
    w.set(Id::Format, "%H:%M");
    w.set(Id::TooltipFormat, "%d/%m/%Y");
    assert!(w.controls().widget(Id::WindowsNames).is_none());
    w.set(Id::TooltipFormat, "%d %B");
    assert!(w.controls().widget(Id::WindowsNames).is_some());
}

#[test]
fn focus_and_tab_order_follow_the_names_switch() {
    let mut w = Window::new();
    w.set(Id::Format, "%H:%M");
    let scene = w.controls();
    w.view.set_focus(&scene, Id::WindowsNames);
    w.set(Id::TooltipFormat, "%d");
    let scene = w.scene();
    w.view.settle(&scene.controls);
    assert_eq!(w.view.focus, Id::StartFrom);
    assert!(
        !w.view
            .tab_stops(&scene.controls)
            .contains(&Id::WindowsNames)
    );

    // It comes and goes without taking the focus from the editor.
    w.view.set_focus(&scene.controls, Id::Format);
    for format in ["%A", "%H"] {
        w.set(Id::Format, format);
        let scene = w.controls();
        w.view.settle(&scene);
        assert_eq!(w.view.focus, Id::Format);
    }
}

#[test]
fn the_zone_picker_shows_only_while_a_part_asks_for_it() {
    let mut w = Window::new();
    assert!(w.controls().widget(Id::SecondZone).is_none());
    assert!(!w.host.asked.iter().any(|asked| asked == "time zones"));

    w.set(Id::Format, "%H:%M %{%H:%M%}");
    assert!(w.controls().widget(Id::SecondZone).is_some());
    assert_eq!(w.clock().zone, "Choose a time zone");
    // Typing does not make the row come and go.
    w.set(Id::Format, "%H:%M %{%H:%M");
    assert!(w.controls().widget(Id::SecondZone).is_some());
    w.set(Id::Format, "%H:%M");
    assert!(w.controls().widget(Id::SecondZone).is_none());

    w.set(Id::TooltipFormat, "%{%A%}");
    assert!(w.controls().widget(Id::SecondZone).is_some());
    w.click(Id::Tooltip);
    assert!(w.controls().widget(Id::SecondZone).is_none());
}

#[test]
fn apply_asks_for_a_zone_and_takes_the_one_chosen_with_the_keyboard() {
    let mut w = Window::new();
    w.set(Id::Format, "%H:%M / %{%H:%M%}");
    assert_eq!(
        w.clock().zone_message,
        "Choose a time zone for the part between %{ and %}."
    );
    assert!(w.clock().zone_error);
    assert_eq!(w.session.preview_clock().unwrap().lines, ["16:42 / --:--"]);
    w.click(Id::Apply);
    assert!(w.host.applied.is_empty());
    assert_eq!(w.view.focus, Id::SecondZone);

    // The letters of a city lead to it, although each name starts with its offset.
    for letter in "kol".chars() {
        w.key(Key::Char(letter));
    }
    assert_eq!(
        w.clock().zone,
        "(UTC+05:30) Chennai, Kolkata, Mumbai, New Delhi"
    );
    assert!(w.clock().zone_message.is_empty());
    assert_eq!(w.session.preview_clock().unwrap().lines, ["16:42 / 21:12"]);
    w.key(Key::Down);
    assert_eq!(w.clock().zone, "(UTC+05:45) Kathmandu");
    w.click(Id::Apply);
    let applied = w.host.applied.last().unwrap();
    assert_eq!(applied.second_zone(), Some("Nepal Standard Time"));

    // A choice that nothing shows any more is kept, until Reset.
    w.set(Id::Format, "%H:%M");
    w.click(Id::Apply);
    let applied = w.host.applied.last().unwrap();
    assert_eq!(applied.second_zone(), Some("Nepal Standard Time"));
    w.click(Id::Reset);
    w.click(Id::Apply);
    assert_eq!(w.host.applied.last().unwrap().second_zone(), None);
}

#[test]
fn a_saved_zone_this_pc_lacks_is_explained_and_kept() {
    let mut saved = controller();
    saved.set_format("%{%H:%M%}");
    saved.set_second_zone("India Standard Time");
    let now = FakeHost::default().now;
    assert!(matches!(
        saved.apply(&mut FakeHost::default(), now, false),
        ApplyOutcome::Applied(_)
    ));
    let mut host = FakeHost::default();
    host.zones.retain(|zone| zone.key != "India Standard Time");
    let mut w = Window::with(host, saved);

    assert_eq!(w.clock().zone, "India Standard Time (not on this PC)");
    assert_eq!(w.clock().zone_message, UNKNOWN_ZONE_MESSAGE);
    assert!(!w.clock().zone_error);
    assert_eq!(w.session.preview_clock().unwrap().lines, ["--:--"]);
    // Something else can be changed without losing it.
    w.click(Id::Bold);
    w.click(Id::Apply);
    let applied = w.host.applied.last().unwrap();
    assert_eq!(applied.second_zone(), Some("India Standard Time"));
}

#[test]
fn a_shared_link_brings_the_part_and_asks_for_a_zone() {
    let link = ClockTemplate::new("%H:%M %{%H:%M%}", 11)
        .unwrap()
        .share_link();
    let mut w = Window::new();
    w.set(Id::Link, &link);
    w.click(Id::Review);
    assert_eq!(w.clock().format, "%H:%M %{%H:%M%}");
    assert!(w.clock().zone_error);
    w.click(Id::Apply);
    assert!(w.host.applied.is_empty());
}
