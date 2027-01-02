//! The window's draft and everything else it shows: what each request does, and
//! what the page holds. The rules are `settings_model`'s; this only connects
//! them to the window. Whatever is not the window's own comes through [`Host`].
mod guide;

use super::{
    Id, Page, TITLE,
    scene::{
        Banner, CalendarData, CalendarPicture, ClockData, ContainerData, Content, GeneralData,
        PageData, PositionData, PreviewData, SupportData, TooltipPicture,
    },
    view::{Act, TypeAhead, View, choice_matches},
};
use crate::{
    calendar::themes::{self, OpeningTheme, Scan, ThemeError},
    container::{Change, Container, ContainerPage, Guide, Part, Row},
    preferences_store::PreferencesStore,
    render::scale_dip,
    runtime::{Diagnostics, Reason},
    settings_model::*,
    startup::{StartupError, StartupState},
    support::{self, ClipboardError, Environment, Progress, RefreshWatch},
    template_protocol::{Links, should_offer},
    templates::SavedTemplate,
    theme::{Rgb, SystemAppearance, TaskbarColors, clock_palette, font_rgb},
    time_zone::Zone,
    update_check::UpdateAccess,
    whats_new,
};
use clock_core::{
    CalendarOptions, CalendarTheme, CompiledFormat, FontColor, ThemeFileName, ValidatedPreferences,
    design::{SharedCalendar, SharedDesign, SharedTheme},
    format::PRESETS,
    template::{ClockTemplate, TemplateError},
    theme::CustomTheme,
};
use std::{ops::Range, time::Instant};
use time::{Month, OffsetDateTime, Weekday};

/// The taskbar of the monitor the window is on, as its clock would see it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewTaskbar {
    pub system: SystemAppearance,
    /// What was read from the taskbar, if anything.
    pub colors: Option<TaskbarColors>,
    /// The Windows clock's size there, in 96-DPI units.
    pub slot: (i32, i32),
}

/// Something of Windows' own that the window asks to have opened.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Open {
    /// The latest release page, or the one an update check found.
    Releases,
    /// The page of changes of the running version.
    ReleaseNotes,
    /// `settings_model::PROBLEM_URL`.
    ProblemForm,
    /// The website editor: its own address or a validated template link.
    Website(String),
    /// `settings_model::USER_GUIDE_URL`.
    UserGuide,
    LogFolder,
    /// The themes folder, created if need be.
    ThemesFolder,
}

/// What the window needs from the application. The window holds none of it: it
/// is lent for each call, so that the app can lend what its message loop owns.
///
/// Nothing here may run a message loop or call back into the window.
pub trait Host: ApplyHost {
    /// The local time now.
    fn now(&mut self) -> OffsetDateTime;
    /// The zones Windows knows, in its order.
    fn time_zones(&mut self) -> Vec<Zone>;
    /// The installed font families, for the font list.
    fn font_families(&mut self) -> Vec<String>;
    /// The colors and clock size of the taskbar by the window; see
    /// `preview_taskbar` of this module for the real one.
    fn preview_taskbar(&mut self) -> PreviewTaskbar;

    /// The saved clocks, read now if they could not be before; `None` while
    /// they cannot be read (`templates::Library`).
    fn saved_clocks(&mut self) -> Option<Vec<SavedTemplate>>;
    /// Save under `name`, replacing one of that name. The error is shown.
    fn save_clock(&mut self, name: &str, clock: &ClockTemplate) -> Result<(), String>;
    fn delete_clock(&mut self, name: &str) -> Result<(), String>;

    /// The theme files, read now (`calendar::themes::scan`). Asked for when the
    /// Calendar page is first shown and when its theme list is used.
    fn themes(&mut self) -> Scan;

    /// What Windows holds for starting at sign-in, read now; `None` when the app
    /// cannot tell where it runs from. Also the moment to keep the diagnostics'
    /// startup fact in step.
    fn startup_state(&mut self) -> Option<Result<StartupState, StartupError>>;
    /// Change it, and log how that went.
    fn change_startup(&mut self, action: StartupAction) -> Result<(), StartupError>;

    /// The registration of template links, read now.
    fn template_links(&mut self) -> Option<Links>;
    /// Register or remove them: whether Windows took it, `None` when the app
    /// cannot tell where it runs from.
    fn set_template_links(&mut self, enabled: bool) -> Option<bool>;

    /// The facts of the report, with managed mode and the update policy read
    /// now. Which update controls exist follows from these.
    fn environment(&mut self) -> Environment;
    fn diagnostics(&mut self) -> Diagnostics;
    /// The newest log lines.
    fn recent_log(&mut self) -> Vec<String>;
    /// Ask the runtime to look at the taskbars again; the answer arrives as a
    /// change of [`Host::diagnostics`], announced by `runtime_changed`.
    fn refresh_status(&mut self);
    /// Restart the app; the window closes itself after this.
    fn restart(&mut self);

    /// Put `text` on the clipboard, because the user asked for it.
    fn copy(&mut self, text: &str) -> Result<(), ClipboardError>;
    /// Open something; false if Windows would not.
    fn open(&mut self, what: Open) -> bool;

    /// Start a check now; false if it could not start. Its end is told to the
    /// window with `update_check_ended`.
    fn check_for_updates(&mut self) -> bool;
    fn checking_for_updates(&mut self) -> bool;

    /// The preferences are saved; the running clock takes them.
    fn applied(&mut self, preferences: ValidatedPreferences);
    /// The news of an update was seen or dismissed: the menu item goes too.
    fn announcement_ended(&mut self);
    /// **Exit ElevenClock-rs** was chosen.
    fn exit(&mut self);

    /// The program that contains the clock, if any.
    fn container(&mut self) -> Option<&mut dyn Container> {
        None
    }
}

/// The window's title.
pub fn title(host: &mut dyn Host, page: Page) -> String {
    match host.container().map(|container| container.name()) {
        None => TITLE.to_owned(),
        Some(name) if page == Page::Guide => format!("Welcome to {name}"),
        Some(name) => format!("{name} Settings"),
    }
}

/// What the window has to do after a request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    /// Lay out again and put the values back into the edit controls.
    Reload,
    /// Replace the format editor's selection.
    Insert(String),
    /// Put this after the end of the format, wherever the caret is.
    Append(String),
    OpenList {
        owner: Id,
        items: Vec<String>,
        selected: Option<usize>,
    },
    /// Ask for a color; answer with [`Session::set_color`].
    PickColor(Id, Option<FontColor>),
    /// Ask whether damaged saved data may be replaced; answer with
    /// [`Session::apply`].
    ConfirmRecovery {
        close: bool,
    },
    /// Ask before a saved clock goes; answer with [`Session::delete`].
    ConfirmDelete(String),
    /// Ask whether template links may be turned on; answer with
    /// [`Session::answer_links`].
    AskTemplateLinks,
    /// Ask for a program or document; answer with [`Session::set_field`].
    Browse,
    /// Show `page` and send the keyboard to `id`, selecting what is wrong.
    Focus {
        page: Page,
        id: Id,
        selection: Option<Range<usize>>,
    },
    /// Close this window and open the one with that page: the guide is a window of its own.
    /// `ask` first, because what was not applied is dropped.
    OpenInstead {
        page: Page,
        ask: bool,
    },
    Close,
}

/// The clock to show, and whether the draft has moved on from it.
#[derive(Clone, Debug)]
struct Shown {
    clock: PreviewClock,
    stale: bool,
}

/// What the program that contains the clock last said.
struct Program {
    it: support::Program,
    problem_url: String,
    opens_calendar: bool,
    pages: Vec<ContainerPage>,
    clock_switch: Option<Row>,
    clock_rows: Vec<Row>,
    guide: Option<Guide>,
}

/// What the Support page was last written from.
struct SupportText {
    diagnostics: Diagnostics,
    status: String,
    report: String,
}

pub struct Session<S> {
    pub controller: SettingsController<S>,
    page: Page,
    container: Option<Program>,
    status: String,
    problems: Problems,
    shown: Option<Shown>,
    /// The tooltip as it last was with a valid format.
    tooltip: Option<TooltipPicture>,
    /// Whether the clock format and the tooltip format write day or month
    /// names, as of when each was last valid, so that the switch for them does
    /// not come and go while a token is typed.
    format_writes_names: bool,
    tooltip_writes_names: bool,
    /// The same for a part of the second zone.
    format_uses_zone: bool,
    tooltip_uses_zone: bool,
    /// The zones of this PC, read when a format first asks for one.
    zones: Option<Vec<Zone>>,
    welcome: bool,
    environment: Environment,
    families: Vec<String>,
    typed: TypeAhead,
    // Clock
    saved: Option<Vec<SavedTemplate>>,
    save_name: String,
    link: String,
    /// The link was reviewed and has not changed since: its changes are no
    /// longer listed.
    reviewed: bool,
    include_calendar: bool,
    /// The saved clock chosen in the list, by name.
    picked: Option<String>,
    // Calendar, read when first shown
    themes: Option<Scan>,
    themes_failed: bool,
    // General, read when shown
    startup: Option<StartupView>,
    startup_feedback: String,
    links: Option<Links>,
    // Support, read when shown
    support: Option<SupportText>,
    support_feedback: String,
    refresh: Option<(RefreshWatch, Instant)>,
    /// Where someone is in the guide, while it shows.
    guide_at: Option<guide::Progress>,
}

const CHOOSE_ZONE: &str = "Choose a time zone";
const SYSTEM_FONT: &str = "System font";
const CUSTOM_FORMAT: &str = "Custom format";
const NO_SAVED: &str = "None saved yet";
const UNREADABLE_SAVED: &str = "Not available";

fn label_of<T: PartialEq>(list: &[(T, &str)], value: &T) -> String {
    list.iter()
        .find(|(of, _)| of == value)
        .map_or_else(String::new, |(_, label)| (*label).to_owned())
}
fn names<T>(list: &[(T, &str)]) -> Vec<String> {
    list.iter().map(|(_, label)| (*label).to_owned()).collect()
}

impl<S: PreferencesStore> Session<S> {
    /// A window opens on what is live, at the Clock page.
    pub fn new(controller: SettingsController<S>, host: &mut dyn Host) -> Self {
        let mut session = Self::idle(controller);
        session.read(host);
        session
    }

    /// A session that has not asked the host for anything yet, so that whoever
    /// opens a window can take the controller back if opening fails.
    pub(crate) fn idle(mut controller: SettingsController<S>) -> Self {
        controller.open();
        Self {
            welcome: controller.first_run(),
            controller,
            page: Page::Clock,
            container: None,
            status: String::new(),
            problems: Problems::default(),
            shown: None,
            tooltip: None,
            format_writes_names: false,
            tooltip_writes_names: false,
            format_uses_zone: false,
            tooltip_uses_zone: false,
            zones: None,
            environment: Environment::unknown(),
            families: Vec::new(),
            typed: TypeAhead::default(),
            saved: None,
            save_name: String::new(),
            link: String::new(),
            reviewed: false,
            include_calendar: false,
            picked: None,
            themes: None,
            themes_failed: false,
            startup: None,
            startup_feedback: String::new(),
            links: None,
            support: None,
            support_feedback: String::new(),
            refresh: None,
            guide_at: None,
        }
    }

    /// Read what the first page shows.
    pub(crate) fn read(&mut self, host: &mut dyn Host) {
        self.environment = host.environment();
        self.families = host.font_families();
        self.read_container(host);
        self.enter(host, Page::Clock);
        self.evaluate(host);
    }

    fn read_container(&mut self, host: &mut dyn Host) {
        self.container = host.container().map(|container| Program {
            it: support::Program {
                name: container.name(),
                version: container.version(),
            },
            problem_url: container.problem_url(),
            opens_calendar: container.opens_calendar(),
            pages: container.pages(),
            clock_switch: container.clock_switch(),
            clock_rows: container.clock_rows(),
            guide: container.guide(),
        });
    }

    fn container_texts(&self) -> Vec<(u16, String)> {
        let pages = self.container.iter().flat_map(|program| &program.pages);
        let search = pages.clone().filter_map(|page| page.list.as_ref());
        let clock = self
            .container
            .iter()
            .flat_map(|program| &program.clock_rows);
        let rows = pages.flat_map(|page| &page.rows).chain(self.guide_rows());
        let rows = rows.chain(clock);
        rows.filter_map(|row| match row {
            Row::Text { of, text, .. } => Some((of.id, text.clone())),
            _ => None,
        })
        .chain(search.map(|list| (list.search.id, list.text.clone())))
        .collect()
    }

    /// `text` with the name of the program people started.
    pub fn named(&self, text: &str) -> String {
        match &self.container {
            Some(program) => program.it.say(text),
            None => text.to_owned(),
        }
    }

    fn guide_rows(&self) -> impl Iterator<Item = &Row> {
        let guide = self.container.iter().filter_map(|c| c.guide.as_ref());
        let parts = guide.flat_map(|guide| &guide.steps).flat_map(|s| &s.parts);
        parts.filter_map(|part| match part {
            Part::Row(row) => Some(row),
            _ => None,
        })
    }

    fn container_row(&self, id: u16) -> Option<&Row> {
        let program = self.container.as_ref()?;
        let rows = program.pages.iter().flat_map(|page| &page.rows);
        rows.chain(&program.clock_switch)
            .chain(&program.clock_rows)
            .chain(self.guide_rows())
            .find(|row| row.settings().iter().any(|of| of.id == id))
    }

    /// Tell the program, and show what it made of it.
    fn change_container(&mut self, host: &mut dyn Host, change: Change) -> Vec<Effect> {
        if let Some(container) = host.container() {
            container.changed(change);
        }
        self.read_container(host);
        vec![Effect::Reload]
    }

    /// Whether the page waits for an answer that may never come, so that it has
    /// to be asked again although nothing changed.
    #[cfg(any(windows, test))]
    pub(crate) fn waiting(&self) -> bool {
        self.page == Page::Support && self.refresh.is_some()
    }

    pub const fn page(&self) -> Page {
        self.page
    }

    /// `page` is about to be shown: read what only it needs.
    pub fn enter(&mut self, host: &mut dyn Host, page: Page) {
        let changed = self.page != page;
        self.page = page;
        match page {
            Page::Clock => {
                if self.saved.is_none() {
                    self.saved = host.saved_clocks();
                    if self.saved.is_none() {
                        self.status = LIBRARY_UNREADABLE.into();
                    } else if changed {
                        self.status = LIBRARY_BACK.into();
                    }
                }
            }
            Page::Position => {}
            Page::Guide => self.enter_guide(host),
            Page::Container(_) => self.read_container(host),
            Page::Calendar => {
                if self.themes.is_none() {
                    self.themes = Some(host.themes());
                }
            }
            Page::General => {
                if changed || self.startup.is_none() {
                    self.startup = Some(startup_view(host.startup_state()));
                    self.startup_feedback.clear();
                    self.links = host.template_links();
                    self.environment = host.environment();
                }
            }
            Page::Support => {
                if changed || self.support.is_none() {
                    // The report names the program that starts at sign-in.
                    if self.startup.is_none() {
                        self.startup = Some(startup_view(host.startup_state()));
                    }
                    self.environment = host.environment();
                    self.support = None;
                    self.support_feedback.clear();
                    self.write_support(host);
                }
            }
        }
    }

    /// Rewrite the status and report if what they say has changed.
    fn write_support(&mut self, host: &mut dyn Host) {
        let diagnostics = host.diagnostics();
        let finished = self.refresh.as_ref().and_then(|(watch, started)| {
            match watch.progress(&diagnostics, started.elapsed()) {
                Progress::Waiting => None,
                Progress::Done => Some(REFRESH_DONE),
                Progress::TimedOut => Some(REFRESH_TIMED_OUT),
            }
        });
        if finished.is_some() {
            self.refresh = None;
        }
        let status = support::status_text(&self.environment, &diagnostics);
        let same = self
            .support
            .as_ref()
            .is_some_and(|shown| shown.diagnostics == diagnostics && shown.status == status);
        if !same {
            // What was last copied no longer matches the preview.
            if self.support.is_some() && self.refresh.is_none() {
                self.support_feedback.clear();
            }
            let now = host.now().to_offset(time::UtcOffset::UTC);
            let report = support::report(&self.environment, &diagnostics, now)
                + &support::log_section(&host.recent_log());
            self.support = Some(SupportText {
                diagnostics,
                status,
                report,
            });
        }
        if let Some(message) = finished {
            self.support_feedback = message.into();
        }
    }

    /// The runtime has moved on: a taskbar answered, a check ran, a policy
    /// changed. Cheap for a page that does not show any of it.
    ///
    /// True if a containing program changed a text of its own, which then has to go into
    /// its edit control: the control would otherwise hand the old one back.
    pub fn runtime_changed(&mut self, host: &mut dyn Host) -> bool {
        let before = self.container_texts();
        self.read_container(host);
        let texts_changed = before != self.container_texts();
        // The regional format can change while the window is open.
        if self.controller.draft().windows_date_names
            && self
                .preview_clock()
                .is_some_and(|clock| *clock.format.names() != host.date_names())
        {
            self.evaluate(host);
        }
        if self.page == Page::Support {
            self.environment = host.environment();
            self.write_support(host);
        } else if self.page == Page::General {
            self.environment = host.environment();
        }
        texts_changed
    }

    /// An update check started here or by itself has ended, with what to say.
    pub fn update_check_ended(&mut self, message: Option<String>) {
        match message {
            Some(message) => self.status = message,
            None if self.status == CHECKING_STATUS => self.status.clear(),
            None => {}
        }
    }

    /// The page of changes was opened from outside the window, or failed to.
    pub fn release_notes_opened(&mut self, opened: bool) {
        self.status = release_notes_status(opened).into();
    }

    /// Look at the draft again. Nothing else measures or renders it.
    pub fn evaluate(&mut self, host: &mut dyn Host) {
        let draft = self.controller.draft();
        for (format, writes, zone) in [
            (
                &draft.format,
                &mut self.format_writes_names,
                &mut self.format_uses_zone,
            ),
            (
                &draft.tooltip_format,
                &mut self.tooltip_writes_names,
                &mut self.tooltip_uses_zone,
            ),
        ] {
            if let Ok(format) = CompiledFormat::parse(format) {
                *writes = format.writes_names();
                *zone = format.uses_second_zone();
            }
        }
        if self.zone_applies() && self.zones.is_none() {
            self.zones = Some(host.time_zones());
        }
        let now = host.now();
        self.problems = self.controller.evaluate(host, now);
        match self.controller.preview_clock(host, now) {
            Some(clock) => {
                self.shown = Some(Shown {
                    clock,
                    stale: false,
                })
            }
            None => {
                if let Some(shown) = &mut self.shown {
                    shown.stale = true;
                }
            }
        }
        if self.controller.draft().tooltip {
            match self.controller.preview_tooltip(host, now) {
                Some(text) => self.tooltip = Some(TooltipPicture { text, stale: false }),
                None => {
                    if let Some(tooltip) = &mut self.tooltip {
                        tooltip.stale = true;
                    }
                }
            }
        }
    }

    /// An edit: the old status no longer applies.
    fn edited(&mut self, host: &mut dyn Host) {
        self.status.clear();
        self.evaluate(host);
    }

    /// The text of the edit control `id` is now `text`.
    pub fn set_field(&mut self, host: &mut dyn Host, id: Id, text: &str) {
        let draft = self.controller.draft();
        match id {
            Id::Format if draft.format != text.replace("\r\n", "\n") => {
                self.controller.set_format(text);
            }
            Id::TooltipFormat if draft.tooltip_format != text.replace("\r\n", "\n") => {
                self.controller.set_tooltip_format(text);
            }
            Id::Size if draft.font_size != text => self.controller.set_font_size(text),
            Id::Path if draft.click_path != text => self.controller.set_click_path(text),
            Id::ExtraWidth if draft.extra_width != text => self.controller.set_extra_width(text),
            Id::Offset if draft.x_offset != text => self.controller.set_x_offset(text),
            Id::VerticalOffset if draft.y_offset != text => self.controller.set_y_offset(text),
            // Every edit of any field hands all of them over again.
            Id::ContainerText(id) => {
                let same = matches!(self.container_row(id),
                    Some(Row::Text { text: now, .. }) if now == text);
                if !same {
                    let text = text.to_owned();
                    self.change_container(host, Change::Text { id, text });
                }
                return;
            }
            // These two are not settings.
            Id::SaveName => {
                text.clone_into(&mut self.save_name);
                return;
            }
            Id::Link => {
                // Every edit of any field hands all of them over again.
                if self.link != text {
                    text.clone_into(&mut self.link);
                    self.link_changed(host);
                }
                return;
            }
            _ => return,
        }
        self.edited(host);
    }

    /// The clock for the preview, or `None` while no valid one has been seen.
    pub fn preview_clock(&self) -> Option<&PreviewClock> {
        self.shown.as_ref().map(|shown| &shown.clock)
    }

    fn saved_list(&self) -> &[SavedTemplate] {
        self.saved.as_deref().unwrap_or_default()
    }

    fn start(&self) -> (Vec<String>, Option<usize>) {
        let draft = self.controller.draft();
        let items = PRESETS
            .iter()
            .map(|preset| preset.name.to_owned())
            .chain(self.saved_list().iter().map(|saved| saved.name.clone()))
            .collect();
        let preset = PRESETS
            .iter()
            .position(|preset| preset.format == draft.format);
        let saved = || {
            self.saved_list().iter().position(|saved| {
                ClockTemplate::from_link(&saved.link).is_ok_and(|template| {
                    template.format() == draft.format
                        && template.font_size_pt().to_string() == draft.font_size
                })
            })
        };
        (
            items,
            preset.or_else(|| saved().map(|at| PRESETS.len() + at)),
        )
    }

    /// Whether the picker of the second zone is shown.
    fn zone_applies(&self) -> bool {
        self.format_uses_zone || self.controller.draft().tooltip && self.tooltip_uses_zone
    }

    fn zone_choices(&self) -> (Vec<String>, Option<usize>) {
        let zones = self.zones.as_deref().unwrap_or_default();
        let chosen = self.controller.draft().second_zone.as_deref();
        (
            zones.iter().map(|zone| zone.name.clone()).collect(),
            zones
                .iter()
                .position(|zone| Some(zone.key.as_str()) == chosen),
        )
    }

    /// What the list of zones shows, what is said below it and whether that
    /// holds up Apply.
    fn zone_view(&self) -> (String, String, bool) {
        let (mut names, selected) = self.zone_choices();
        let problem = self.problems.second_zone.clone().unwrap_or_default();
        match (&self.controller.draft().second_zone, selected) {
            (Some(_), Some(at)) => (names.swap_remove(at), problem, true),
            (Some(key), None) => (
                format!("{key} (not on this PC)"),
                UNKNOWN_ZONE_MESSAGE.into(),
                false,
            ),
            (None, _) => (CHOOSE_ZONE.into(), problem, true),
        }
    }

    fn fonts(&self) -> (Vec<String>, Option<usize>) {
        let family = self.controller.draft().font_family.trim().to_owned();
        let mut items = vec![SYSTEM_FONT.to_owned()];
        items.extend(self.families.iter().cloned());
        let selected = if family.is_empty() {
            Some(0)
        } else {
            items
                .iter()
                .position(|item| item.eq_ignore_ascii_case(&family))
        };
        (items, selected)
    }

    fn saved_choices(&self) -> (Vec<String>, Option<usize>) {
        let items: Vec<String> = self
            .saved_list()
            .iter()
            .map(|saved| saved.name.clone())
            .collect();
        let picked = self.picked.as_deref().map(str::to_lowercase);
        let selected = items
            .iter()
            .position(|name| Some(name.to_lowercase()) == picked)
            .or_else(|| (!items.is_empty()).then_some(0));
        (items, selected)
    }

    /// The theme list, with the colors of a link that no file holds yet.
    fn theme_menu(&self) -> themes::Menu {
        let draft = self.controller.draft();
        let mut menu = themes::menu(self.themes.as_ref(), &draft.calendar_theme);
        if let Some(theme) = &draft.new_theme {
            menu.selected = menu.entries.len();
            menu.entries.push((
                format!("{} (from the link)", theme.name()),
                draft.calendar_theme.clone(),
            ));
        }
        menu
    }

    /// Read the theme files, unless that was done already.
    fn read_themes(&mut self, host: &mut dyn Host) {
        if self.themes.is_none() {
            self.themes = Some(host.themes());
        }
    }

    /// The design in the link field, if it is one.
    fn linked(&self) -> Option<SharedDesign> {
        SharedDesign::from_link(self.link.trim()).ok()
    }

    /// Another link is in the field. To say what a link with a calendar changes,
    /// the theme files have to be known.
    fn link_changed(&mut self, host: &mut dyn Host) {
        self.reviewed = false;
        if self.linked().is_some_and(|d| d.calendar().is_some()) {
            self.read_themes(host);
        }
    }

    /// The entries of a drop-down list and the chosen one.
    fn list(&self, owner: Id) -> Option<(Vec<String>, Option<usize>)> {
        let draft = self.controller.draft();
        let options = draft.calendar_options;
        fn at<T: PartialEq>(list: &[(T, &str)], value: &T) -> Option<usize> {
            list.iter().position(|(of, _)| of == value)
        }
        Some(match owner {
            Id::Container(id) => match self.container_row(id)? {
                Row::Choice {
                    choices, selected, ..
                } => (choices.clone(), *selected),
                _ => return None,
            },
            Id::Question(question) => self.question_list(question),
            Id::StartFrom => self.start(),
            Id::Font => self.fonts(),
            Id::SecondZone => self.zone_choices(),
            Id::More => (self.tokens(), None),
            Id::SavedList => self.saved_choices(),
            Id::Displays => (names(&DISPLAYS), at(&DISPLAYS, &draft.monitors)),
            Id::Location => (names(&LOCATIONS), at(&LOCATIONS, &draft.location)),
            Id::Click => (names(&CLICKS), at(&CLICKS, &draft.click)),
            Id::View => (names(&VIEWS), at(&VIEWS, &options.view)),
            Id::Spacing => (names(&SPACINGS), at(&SPACINGS, &options.spacing)),
            Id::Theme => {
                let menu = self.theme_menu();
                let selected = Some(menu.selected);
                (
                    menu.entries.into_iter().map(|(label, _)| label).collect(),
                    selected,
                )
            }
            _ => return None,
        })
    }

    /// The list behind "More\u{2026}". With Windows' names on, the tokens that
    /// write a name show one.
    fn tokens(&self) -> Vec<String> {
        let names = self
            .shown
            .as_ref()
            .filter(|_| self.controller.draft().windows_date_names)
            .map(|shown| shown.clock.format.names());
        FORMAT_TOKENS
            .iter()
            .map(|(token, what)| {
                let example = names.map_or("", |names| match *token {
                    "%a" => names.weekday_short(Weekday::Monday),
                    "%A" => names.weekday(Weekday::Monday),
                    "%b" => names.month_short(Month::January, false),
                    "%B" => names.month(Month::January, false),
                    "%p" => names.am_pm(13),
                    _ => "",
                });
                if example.is_empty() {
                    format!("{token}  {what}")
                } else {
                    format!("{token}  {what}: {example}")
                }
            })
            .collect()
    }

    fn choose(&mut self, host: &mut dyn Host, owner: Id, index: usize) -> Vec<Effect> {
        let options = self.controller.draft().calendar_options;
        let draft_pending = self.controller.draft().new_theme.is_some();
        match owner {
            Id::Container(id) => {
                return self.change_container(host, Change::Choice { id, index });
            }
            Id::Question(question) => return self.answer(host, question, index),
            Id::StartFrom => {
                if !self.controller.select_preset(index) {
                    let template = index
                        .checked_sub(PRESETS.len())
                        .and_then(|at| self.saved_list().get(at))
                        .and_then(|saved| ClockTemplate::from_link(&saved.link).ok());
                    let Some(template) = template else {
                        return Vec::new();
                    };
                    self.controller.stage_template(&template);
                }
            }
            Id::Font => {
                let (items, _) = self.fonts();
                let family = match index {
                    0 => "",
                    _ => items.get(index).map_or("", String::as_str),
                };
                self.controller.set_font_family(family);
            }
            Id::SecondZone => {
                let zone = self.zones.as_deref().and_then(|zones| zones.get(index));
                match zone {
                    Some(zone) => self.controller.set_second_zone(&zone.key),
                    None => return Vec::new(),
                }
            }
            // Only which one Delete takes.
            Id::SavedList => {
                self.picked = self.saved_list().get(index).map(|saved| saved.name.clone());
                return Vec::new();
            }
            Id::Displays => match DISPLAYS.get(index) {
                Some((monitors, _)) => self.controller.set_monitors(*monitors),
                None => return Vec::new(),
            },
            Id::Location => match LOCATIONS.get(index) {
                Some((location, _)) => self.controller.set_location(*location),
                None => return Vec::new(),
            },
            Id::Click => match CLICKS.get(index) {
                Some((click, _)) => self.controller.set_click(*click),
                None => return Vec::new(),
            },
            Id::View => match VIEWS.get(index) {
                Some((view, _)) => self.controller.set_calendar_options(CalendarOptions {
                    view: *view,
                    ..options
                }),
                None => return Vec::new(),
            },
            Id::Spacing => match SPACINGS.get(index) {
                Some((spacing, _)) => self.controller.set_calendar_options(CalendarOptions {
                    spacing: *spacing,
                    ..options
                }),
                None => return Vec::new(),
            },
            Id::Theme => match self.theme_menu().entries.into_iter().nth(index) {
                // The colors of a link are chosen already.
                Some(_) if draft_pending && index == self.theme_menu().selected => {
                    return Vec::new();
                }
                Some((_, theme)) => {
                    self.themes_failed = false;
                    self.controller.set_calendar_theme(theme);
                }
                None => return Vec::new(),
            },
            _ => return Vec::new(),
        }
        self.edited(host);
        vec![Effect::Reload]
    }

    pub fn perform(&mut self, host: &mut dyn Host, view: &View, act: Act) -> Vec<Effect> {
        let editable = !self.controller.saving_blocked();
        if let Some(effects) = self.guide_act(host, view, &act) {
            return effects;
        }
        match act {
            Act::ShowPage(page) => {
                self.enter(host, page);
                vec![Effect::Reload]
            }
            Act::Exit => {
                host.exit();
                self.close()
            }
            Act::InsertPart(part) => FORMAT_PARTS
                .get(part)
                .map(|&(_, token)| {
                    if token != DATE_PART {
                        return Effect::Insert(token.to_owned());
                    }
                    let format = &self.controller.draft().format;
                    let ready = format.is_empty() || format.ends_with('\n');
                    // An edit control breaks a line at CR LF.
                    Effect::Append(format!("{}{token}", if ready { "" } else { "\r\n" }))
                })
                .into_iter()
                .collect(),
            // The entry about leading zeros inserts its example.
            Act::InsertToken(at) => FORMAT_TOKENS
                .get(at)
                .map(|(token, _)| Effect::Insert((*token).to_owned()))
                .into_iter()
                .collect(),
            Act::Open(owner) => {
                // The folder is read when the user goes to choose.
                if owner == Id::Theme {
                    self.themes = Some(host.themes());
                }
                self.list(owner)
                    .map(|(items, selected)| Effect::OpenList {
                        owner,
                        items,
                        selected,
                    })
                    .into_iter()
                    .collect()
            }
            Act::Arrow(owner, key) => {
                let Some((items, selected)) = self.list(owner) else {
                    return Vec::new();
                };
                match View::closed_choice(key, selected, items.len()) {
                    Some(index) => self.choose(host, owner, index),
                    None => Vec::new(),
                }
            }
            Act::Type(owner, letter, now_ms) => {
                if owner == Id::Theme {
                    self.themes = Some(host.themes());
                }
                let Some((items, selected)) = self.list(owner) else {
                    return Vec::new();
                };
                match self
                    .typed
                    .find(&items, selected, letter, now_ms, choice_matches)
                {
                    Some(index) if Some(index) != selected => self.choose(host, owner, index),
                    _ => Vec::new(),
                }
            }
            Act::Choose(owner, index)
                if editable || matches!(owner, Id::SavedList | Id::Container(_)) =>
            {
                self.choose(host, owner, index)
            }
            Act::Choose(..) => Vec::new(),
            Act::StepSize(up) => {
                self.controller.step_font_size(up);
                self.edited(host);
                vec![Effect::Reload]
            }
            Act::Toggle(id) => self.toggle(host, id),
            Act::Press(id) => self.press(host, id),
            Act::Align(alignment) => {
                self.controller.set_alignment(alignment);
                self.edited(host);
                Vec::new()
            }
            Act::PickColor(Id::Container(id)) => match self.container_row(id) {
                Some(Row::Color { color, .. }) => {
                    let start = FontColor::new(color.r, color.g, color.b);
                    vec![Effect::PickColor(Id::Container(id), Some(start))]
                }
                _ => Vec::new(),
            },
            Act::PickColor(id) => {
                let draft = self.controller.draft();
                let start = if id == Id::Background {
                    draft.background_color
                } else {
                    draft.font_color
                };
                vec![Effect::PickColor(id, start)]
            }
            Act::Reset => {
                self.reviewed = false;
                self.controller.reset_to_defaults();
                if !self.updates(host).is_available() {
                    self.controller.keep_saved_update_choice();
                }
                self.edited(host);
                vec![Effect::Reload]
            }
            Act::Ok => self.apply(host, view, true, None),
            Act::Apply => self.apply(host, view, false, None),
            Act::Cancel => self.close(),
        }
    }

    /// Managed mode and the update policy as they are now.
    fn updates(&mut self, host: &mut dyn Host) -> UpdateAccess {
        self.environment = host.environment();
        self.environment.update_access()
    }

    fn toggle(&mut self, host: &mut dyn Host, id: Id) -> Vec<Effect> {
        match id {
            Id::Container(id) => {
                return match self.container_row(id) {
                    Some(Row::Switch { on, .. }) => {
                        let on = !on;
                        self.change_container(host, Change::Switch { id, on })
                    }
                    _ => Vec::new(),
                };
            }
            // These two act at once and are not part of the draft.
            Id::Startup => {
                let on = self.startup.as_ref().is_some_and(|view| view.on);
                let action = if on {
                    StartupAction::Disable
                } else {
                    StartupAction::Enable
                };
                self.change_startup(host, action);
                return vec![Effect::Reload];
            }
            Id::TemplateLinks => {
                let done = host.set_template_links(self.links != Some(Links::On));
                self.links = host.template_links();
                self.status = link_change_status(done, self.links).into();
                return vec![Effect::Reload];
            }
            // Says what a link carries; not a setting.
            Id::IncludeCalendar => {
                self.include_calendar = !self.include_calendar;
                return Vec::new();
            }
            _ => {}
        }
        let draft = self.controller.draft();
        let (style, text, background, options) = (
            draft.text_style,
            draft.font_color,
            draft.background_color,
            draft.calendar_options,
        );
        let (left, second, cover, notifications, pin, updates) = (
            draft.clock_on_left,
            draft.second_clock,
            draft.cover_windows_clock,
            draft.cover_notifications,
            draft.pin_to_desktop,
            draft.update_check_enabled,
        );
        let (windows_names, tooltip) = (draft.windows_date_names, draft.tooltip);
        let controller = &mut self.controller;
        match id {
            Id::WindowsNames => controller.set_windows_date_names(!windows_names),
            Id::Tooltip => controller.set_tooltip(!tooltip),
            Id::Bold => controller.set_bold(!style.bold),
            Id::Italic => controller.set_italic(!style.italic),
            // Turning a color on asks for it; cancelling leaves it off.
            Id::TextColorSwitch => match text {
                Some(_) => controller.set_font_color(None),
                None => return vec![Effect::PickColor(Id::TextColor, None)],
            },
            Id::BackgroundSwitch => match background {
                Some(_) => controller.set_background_color(None),
                None => return vec![Effect::PickColor(Id::Background, None)],
            },
            Id::OnLeft => controller.set_clock_on_left(!left),
            Id::SecondClock => controller.set_second_clock(!second),
            Id::CoverClock => controller.set_cover_windows_clock(!cover),
            Id::CoverNotifications => controller.set_cover_notifications(!notifications),
            Id::Pin => controller.set_pin_to_desktop(!pin),
            Id::AutoUpdate => controller.set_update_check_enabled(!updates),
            Id::WeekNumbers => controller.set_calendar_options(CalendarOptions {
                hide_week_numbers: !options.hide_week_numbers,
                ..options
            }),
            Id::TodayButton => controller.set_calendar_options(CalendarOptions {
                hide_today: !options.hide_today,
                ..options
            }),
            Id::SelectedDay => controller.set_calendar_options(CalendarOptions {
                hide_selected_day: !options.hide_selected_day,
                ..options
            }),
            _ => return Vec::new(),
        }
        self.edited(host);
        Vec::new()
    }

    fn change_startup(&mut self, host: &mut dyn Host, action: StartupAction) {
        let result = host.change_startup(action);
        self.startup_feedback = startup_feedback(action, &result);
        // What is shown is always what Windows holds afterwards.
        self.startup = Some(startup_view(host.startup_state()));
    }

    fn press(&mut self, host: &mut dyn Host, id: Id) -> Vec<Effect> {
        match id {
            Id::Container(id) | Id::Entry(id) => {
                return self.change_container(host, Change::Press { id });
            }
            Id::Save => self.save(host),
            Id::Delete => {
                let (items, selected) = self.saved_choices();
                return match selected.and_then(|at| items.get(at)) {
                    Some(name) => vec![Effect::ConfirmDelete(name.clone())],
                    None => {
                        self.status = CHOOSE_SAVED.into();
                        Vec::new()
                    }
                };
            }
            Id::OpenGuide => {
                return vec![Effect::OpenInstead {
                    page: Page::Guide,
                    ask: self.controller.is_dirty(),
                }];
            }
            Id::Share => self.share(host),
            Id::Website => {
                let links = host.template_links();
                let declined = self.controller.template_links_declined();
                self.environment = host.environment();
                if links
                    .is_some_and(|links| should_offer(links, self.environment.managed, declined))
                {
                    return vec![Effect::AskTemplateLinks];
                }
                self.open_website(host, false);
            }
            Id::Review => return self.review(host),
            Id::Browse => return vec![Effect::Browse],
            Id::ThemesFolder => {
                self.themes_failed = !host.open(Open::ThemesFolder);
            }
            Id::Repair => {
                self.change_startup(host, StartupAction::Repair);
                // Repair goes once it has worked: keep the keyboard on the page.
                return vec![
                    Effect::Reload,
                    Effect::Focus {
                        page: Page::General,
                        id: Id::Startup,
                        selection: None,
                    },
                ];
            }
            Id::WhatsNew | Id::BannerWhatsNew => {
                let opened = host.open(Open::ReleaseNotes);
                self.status = release_notes_status(opened).into();
                if opened {
                    self.controller.release_notes_seen();
                    host.announcement_ended();
                }
            }
            Id::BannerDismiss => {
                self.controller.release_notes_seen();
                host.announcement_ended();
            }
            Id::Refresh => {
                if self.refresh.is_some() {
                    self.support_feedback = REFRESH_RUNNING.into();
                } else {
                    let watch = RefreshWatch::start(&host.diagnostics());
                    self.refresh = Some((watch, Instant::now()));
                    host.refresh_status();
                    self.support_feedback = REFRESH_STARTED.into();
                    self.write_support(host);
                }
            }
            Id::Restart => {
                if host.diagnostics().discovery_disabled {
                    host.restart();
                    return self.close();
                }
            }
            Id::Copy => {
                if let Some(shown) = &self.support {
                    let result = host.copy(&shown.report);
                    match result {
                        Ok(()) => crate::logging::log("diagnostics copied to the clipboard"),
                        Err(error) => crate::logging::log(&format!(
                            "diagnostics were not copied ({:?}, clipboard cleared: {})",
                            error.fault, error.replaced
                        )),
                    }
                    self.support_feedback = support::copy_message(result);
                }
            }
            Id::Problem => {
                let opened = host.open(match &self.container {
                    Some(program) => Open::Website(program.problem_url.clone()),
                    None => Open::ProblemForm,
                });
                self.support_feedback = self.named(problem_form_status(opened));
            }
            Id::LogFolder => {
                let opened = host.open(Open::LogFolder);
                self.support_feedback = log_folder_status(opened).into();
            }
            Id::UserGuide => {
                let opened = host.open(Open::UserGuide);
                self.support_feedback = user_guide_status(opened).into();
            }
            Id::CheckNow => {
                if self.updates(host).is_available() {
                    self.status = if host.check_for_updates() {
                        CHECKING_STATUS
                    } else {
                        CHECK_FAILED_STATUS
                    }
                    .into();
                }
            }
            Id::Releases => {
                if self.updates(host).is_available() {
                    let opened = host.open(Open::Releases);
                    self.status = releases_status(opened).into();
                }
            }
            _ => return Vec::new(),
        }
        vec![Effect::Reload]
    }

    fn save(&mut self, host: &mut dyn Host) {
        let (Some(saved), Ok(template)) = (&self.saved, self.controller.template()) else {
            self.status = SAVE_NEEDS_VALID.into();
            return;
        };
        let name = self.save_name.trim().to_lowercase();
        let replaces = saved.iter().any(|old| old.name.to_lowercase() == name);
        self.status = match host.save_clock(&self.save_name, &template) {
            Ok(()) => {
                self.picked = Some(self.save_name.trim().to_owned());
                self.saved = host.saved_clocks();
                if replaces {
                    REPLACED_CLOCK
                } else {
                    SAVED_CLOCK
                }
                .into()
            }
            Err(message) => message,
        };
    }

    /// The answer to [`Effect::ConfirmDelete`].
    pub fn delete(&mut self, host: &mut dyn Host, name: &str) {
        self.status = match host.delete_clock(name) {
            Ok(()) => DELETED_CLOCK.into(),
            Err(message) => message,
        };
        self.saved = host.saved_clocks();
        self.picked = None;
    }

    /// The draft as a link, with its calendar if that was chosen. The error is
    /// what to say instead.
    fn design(&mut self, host: &mut dyn Host) -> Result<SharedDesign, String> {
        let clock = self.controller.template().map_err(|error| match error {
            TemplateError::Invalid => SHARE_NEEDS_VALID.into(),
            // The format is valid and applied, but not shareable as a template.
            reason => reason.to_string(),
        })?;
        let calendar = if self.include_calendar {
            self.read_themes(host);
            let draft = self.controller.draft();
            let theme: SharedTheme =
                shared_theme(draft, self.themes.as_ref()).ok_or(THEME_NOT_SHARED)?;
            Some(SharedCalendar {
                options: draft.calendar_options,
                theme,
            })
        } else {
            None
        };
        SharedDesign::new(clock, calendar).map_err(|error| error.to_string())
    }

    fn share(&mut self, host: &mut dyn Host) {
        self.status = match self.design(host) {
            Ok(design) => {
                self.link = design.share_link();
                // The draft's own link has nothing to review.
                self.reviewed = true;
                let copied = if design.calendar().is_some() {
                    DESIGN_COPIED
                } else {
                    LINK_COPIED
                };
                match host.copy(&self.link) {
                    Ok(()) => copied,
                    Err(_) => LINK_NOT_COPIED,
                }
                .into()
            }
            Err(message) => message,
        };
    }

    fn review(&mut self, host: &mut dyn Host) -> Vec<Effect> {
        match SharedDesign::from_link(self.link.trim()) {
            Ok(design) if !self.controller.saving_blocked() => {
                if design.calendar().is_some() {
                    self.read_themes(host);
                }
                self.controller.stage_design(&design, self.themes.as_ref());
                self.reviewed = true;
                self.page = Page::Clock;
                self.evaluate(host);
                self.status = if design.calendar().is_some() {
                    DESIGN_STAGED
                } else {
                    TEMPLATE_STAGED
                }
                .into();
                return vec![Effect::Focus {
                    page: Page::Clock,
                    id: Id::Format,
                    selection: None,
                }];
            }
            Ok(_) => self.status = TEMPLATE_BLOCKED.into(),
            Err(error) => self.status = error.to_string(),
        }
        vec![Effect::Reload]
    }

    fn open_website(&mut self, host: &mut dyn Host, links_failed: bool) {
        // Without a link for the whole design, the clock still goes along.
        let link = self
            .design(host)
            .map(|design| design.share_link())
            .or_else(|_| self.controller.template().map(|clock| clock.share_link()))
            .unwrap_or_else(|_| WEBSITE_URL.into());
        let opened = host.open(Open::Website(link));
        self.status = website_status(opened, links_failed);
    }

    /// The answer to [`Effect::AskTemplateLinks`]; `None` when nobody could be
    /// asked, so that nothing is remembered.
    pub fn answer_links(&mut self, host: &mut dyn Host, answer: Option<bool>) {
        let mut failed = false;
        match answer {
            Some(true) => failed = host.set_template_links(true) != Some(true),
            Some(false) => {
                if let Err(error) = self.controller.decline_template_links() {
                    crate::logging::log(&format!(
                        "the template link answer was not saved: {}",
                        error.log_text()
                    ));
                }
            }
            None => {}
        }
        self.links = host.template_links();
        self.open_website(host, failed);
    }

    /// A template received from outside is put in the link field to be reviewed;
    /// the draft is as it was.
    pub fn receive_template(&mut self, host: &mut dyn Host, design: &SharedDesign) -> Vec<Effect> {
        self.link = design.share_link();
        self.link_changed(host);
        self.enter(host, Page::Clock);
        self.status = TEMPLATE_RECEIVED.into();
        vec![Effect::Focus {
            page: Page::Clock,
            id: Id::Review,
            selection: None,
        }]
    }

    pub fn set_color(&mut self, host: &mut dyn Host, id: Id, color: FontColor) {
        if let Id::Container(id) = id {
            let color = font_rgb(color);
            self.change_container(host, Change::Color { id, color });
            return;
        }
        if id == Id::Background {
            self.controller.set_background_color(Some(color));
        } else {
            self.controller.set_font_color(Some(color));
        }
        self.edited(host);
    }

    /// Cancel, Escape and the close button: whatever was not applied is dropped.
    pub fn close(&mut self) -> Vec<Effect> {
        // Someone who puts the guide off gets it another time as if for the first time.
        if self.guide_at.is_none() {
            self.controller.finish_first_run();
        }
        self.controller.discard();
        vec![Effect::Close]
    }

    /// Apply, and for OK also close. `recover` is the answer to
    /// [`Effect::ConfirmRecovery`].
    pub fn apply(
        &mut self,
        host: &mut dyn Host,
        view: &View,
        close: bool,
        recover: Option<bool>,
    ) -> Vec<Effect> {
        if !self.updates(host).is_available() {
            self.controller.keep_saved_update_choice();
        }
        if !self.controller.is_dirty() {
            return if close { self.close() } else { Vec::new() };
        }
        if recover == Some(false) {
            self.status = DAMAGED_KEPT_STATUS.into();
            return Vec::new();
        }
        let now = host.now();
        match self.controller.apply(host, now, recover == Some(true)) {
            ApplyOutcome::Applied(applied) => {
                // A theme file may have been added.
                if matches!(applied.calendar_theme(), CalendarTheme::File(_)) {
                    self.themes = None;
                    if self.page == Page::Calendar {
                        self.read_themes(host);
                    }
                }
                host.applied(applied);
                self.controller.finish_first_run();
                if close {
                    return vec![Effect::Close];
                }
                self.evaluate(host);
                self.status = APPLIED_STATUS.into();
                vec![Effect::Reload]
            }
            ApplyOutcome::RecoveryRequired => vec![Effect::ConfirmRecovery { close }],
            ApplyOutcome::Invalid => {
                self.evaluate(host);
                self.status = INVALID_STATUS.into();
                self.problem_focus(host, view)
            }
            ApplyOutcome::NotSaved(message) => {
                crate::logging::log(&format!("settings were not saved: {message}"));
                self.status = not_saved_status(&message);
                Vec::new()
            }
        }
    }

    /// Go to the first problem, on whichever page it is.
    fn problem_focus(&mut self, host: &mut dyn Host, view: &View) -> Vec<Effect> {
        let (page, id) = match self.problems.first() {
            Some(Field::Format) => (Page::Clock, Id::Format),
            Some(Field::TooltipFormat) => (Page::Clock, Id::TooltipFormat),
            Some(Field::SecondZone) => (Page::Clock, Id::SecondZone),
            Some(Field::FontSize) => (Page::Clock, Id::Size),
            Some(Field::FontFamily) => (Page::Clock, Id::Font),
            Some(Field::ClickPath) => (Page::Calendar, Id::Path),
            Some(Field::ExtraWidth) => (Page::Position, Id::ExtraWidth),
            Some(Field::Offset) => (Page::Position, Id::Offset),
            Some(Field::VerticalOffset) => (Page::Position, Id::VerticalOffset),
            None => return Vec::new(),
        };
        let problem = match id {
            Id::Format => self.problems.format.as_ref(),
            Id::TooltipFormat => self.problems.tooltip_format.as_ref(),
            _ => None,
        };
        let selection = problem.and_then(|problem| problem.selection.clone());
        if view.page != page {
            self.enter(host, page);
        }
        vec![Effect::Focus {
            page,
            id,
            selection,
        }]
    }

    /// What the window shows now, at `dpi`.
    pub fn data(&self, host: &mut dyn Host, dpi: u32) -> PageData {
        let hidden = host
            .diagnostics()
            .taskbars
            .iter()
            .any(|bar| matches!(bar.reason, Some(Reason::Overflow(_))));
        // Both speak of ElevenClock-rs as the program.
        let banner = if self.container.is_some() {
            None
        } else if self.welcome {
            Some(Banner::Welcome)
        } else {
            self.controller
                .announces_update()
                .then(|| Banner::Updated(whats_new::RELEASE.running.to_owned()))
        };
        let content = match self.page {
            Page::Container(at) => Content::Container(
                at,
                self.container
                    .as_ref()
                    .and_then(|program| program.pages.get(usize::from(at)))
                    .cloned()
                    .unwrap_or_default(),
            ),
            Page::Clock => Content::Clock(Box::new(self.clock_data())),
            Page::Position => Content::Position(self.position_data()),
            Page::Calendar => Content::Calendar(self.calendar_data(host)),
            Page::General => Content::General(self.general_data()),
            Page::Support => Content::Support(self.support_data(host)),
            Page::Guide => Content::Guide(Box::new(self.guide_data())),
        };
        PageData {
            status: status_line(&self.status, self.controller.notice(), hidden),
            editable: !self.controller.saving_blocked(),
            can_apply: self.controller.can_apply(),
            preview: self.preview(host, dpi),
            banner,
            content,
            container: self.container.as_ref().map(|program| ContainerData {
                name: program.it.name.clone(),
                clock_switch: program.clock_switch.clone(),
                clock_rows: program.clock_rows.clone(),
                pages: program
                    .pages
                    .iter()
                    .map(|page| (page.title.clone(), page.icon))
                    .collect(),
            }),
        }
    }

    fn clock_data(&self) -> ClockData {
        let draft = self.controller.draft();
        let (items, selected) = self.start();
        let start = selected
            .and_then(|at| items.get(at).cloned())
            .unwrap_or_else(|| CUSTOM_FORMAT.into());
        let family = draft.font_family.trim();
        let (names, picked) = self.saved_choices();
        let saved = match picked.and_then(|at| names.get(at)) {
            Some(name) => name.clone(),
            None if self.saved.is_some() => NO_SAVED.into(),
            None => UNREADABLE_SAVED.into(),
        };
        let (zone, zone_message, zone_error) = self.zone_view();
        ClockData {
            format: draft.format.clone(),
            zone_applies: self.zone_applies(),
            zone,
            zone_message,
            zone_error,
            windows_names: draft.windows_date_names,
            names_apply: self.format_writes_names
                || draft.tooltip && self.tooltip_writes_names
                || draft.click == ClickChoice::AppCalendar,
            tooltip: draft.tooltip,
            tooltip_format: draft.tooltip_format.clone(),
            tooltip_message: self
                .problems
                .tooltip_format
                .as_ref()
                .map_or_else(String::new, |problem| problem.message.clone()),
            size: draft.font_size.clone(),
            start,
            font: if family.is_empty() {
                SYSTEM_FONT.into()
            } else {
                family.to_owned()
            },
            bold: draft.text_style.bold,
            italic: draft.text_style.italic,
            alignment: draft.text_style.alignment,
            text_color: draft.font_color.map(font_rgb),
            background: draft.background_color.map(font_rgb),
            format_message: self.problems.format_message().to_owned(),
            font_message: self.problems.font_message().to_owned(),
            color_warning: self.controller.color_warning().unwrap_or_default().into(),
            save_name: self.save_name.clone(),
            saved,
            has_saved: !names.is_empty(),
            library: self.saved.is_some(),
            link: self.link.clone(),
            link_changes: self.linked().filter(|_| !self.reviewed).map_or_else(
                String::new,
                |design| {
                    let mut menu = self.theme_menu();
                    let theme = menu.entries.swap_remove(menu.selected).0;
                    link_changes(
                        self.controller.draft(),
                        &design,
                        &theme,
                        self.themes.as_ref(),
                    )
                },
            ),
            include_calendar: self.include_calendar,
        }
    }

    fn position_data(&self) -> PositionData {
        let draft = self.controller.draft();
        let field = |value: &str, problem: &Option<String>| {
            (value.to_owned(), problem.clone().unwrap_or_default())
        };
        PositionData {
            displays: label_of(&DISPLAYS, &draft.monitors),
            on_left: draft.clock_on_left,
            left_applies: draft.left_applies(),
            second_clock: draft.second_clock,
            cover_windows_clock: draft.cover_windows_clock,
            cover_applies: draft.leaves_windows_clock_place(),
            cover_notifications: draft.cover_notifications,
            location: label_of(&LOCATIONS, &draft.location),
            pin_to_desktop: draft.pin_to_desktop,
            extra_width: field(&draft.extra_width, &self.problems.extra_width),
            x_offset: field(&draft.x_offset, &self.problems.x_offset),
            y_offset: field(&draft.y_offset, &self.problems.y_offset),
        }
    }

    fn calendar_data(&self, host: &mut dyn Host) -> CalendarData {
        let draft = self.controller.draft();
        let options = draft.calendar_options;
        let mut menu = self.theme_menu();
        let theme = menu.entries.swap_remove(menu.selected).0;
        let (theme_notice, theme_problem) = if self.themes_failed {
            (THEMES_NOT_OPENED.to_owned(), true)
        } else if let Some(theme) = &draft.new_theme {
            (
                new_theme_notice(theme, |family| host.has_font(family)),
                false,
            )
        } else {
            themes::notice(self.themes.as_ref(), &draft.calendar_theme, |family| {
                host.has_font(family)
            })
        };
        CalendarData {
            click: label_of(&CLICKS, &draft.click),
            launch: draft.path_applies(),
            calendar: self.calendar_applies(),
            replaces_notifications: draft.calendar_applies(),
            path: draft.click_path.clone(),
            path_message: self.problems.click_path.clone().unwrap_or_default(),
            view: label_of(&VIEWS, &options.view),
            spacing: label_of(&SPACINGS, &options.spacing),
            theme,
            theme_notice,
            theme_problem,
            week_numbers: !options.hide_week_numbers,
            today_button: !options.hide_today,
            selected_day: !options.hide_selected_day,
        }
    }

    fn general_data(&self) -> GeneralData {
        let startup = self.startup.as_ref();
        GeneralData {
            startup: StartupView {
                text: self.named(startup.map_or("", |view| &view.text)),
                ..startup.cloned().unwrap_or_default()
            },
            startup_feedback: self.named(&self.startup_feedback),
            links: link_sentence(self.links).to_owned(),
            links_on: self.links == Some(Links::On),
            links_can_change: !matches!(self.links, None | Some(Links::Taken)),
            updates: self.environment.update_access(),
            check_automatically: self.controller.draft().update_check_enabled,
            guide: self.container.as_ref().is_some_and(|c| c.guide.is_some()),
        }
    }

    fn support_data(&self, host: &mut dyn Host) -> SupportData {
        let shown = self.support.as_ref();
        let managed = self.environment.managed;
        SupportData {
            status: shown.map_or_else(String::new, |s| s.status.clone()),
            report: shown.map_or_else(String::new, |s| s.report.clone()),
            restart: shown.is_some_and(|s| s.diagnostics.discovery_disabled),
            feedback: self.support_feedback.clone(),
            version: self.named(&format!("ElevenClock-rs {}", self.environment.version())),
            restart_label: self.named("Restart ElevenClock-rs"),
            managed,
            updates: self.environment.update_access(),
            checking: host.checking_for_updates(),
        }
    }

    fn preview(&self, host: &mut dyn Host, dpi: u32) -> PreviewData {
        let taskbar = host.preview_taskbar();
        let shown = self.shown.as_ref();
        let clock = shown.map(|shown| &shown.clock);
        let background = clock.and_then(|c| c.background_color).map(font_rgb);
        let (palette, _) = clock_palette(taskbar.system, taskbar.colors, background);
        let high_contrast = matches!(taskbar.system, SystemAppearance::HighContrast { .. });
        let text = clock
            .and_then(|c| c.font_color)
            .filter(|_| !high_contrast)
            .map_or(palette.foreground, font_rgb);
        let now = host.now();
        let (bar, _) = clock_palette(taskbar.system, taskbar.colors, None);
        PreviewData {
            taskbar: bar.background,
            taskbar_text: bar.foreground,
            background: palette.background,
            text,
            lines: clock.map_or_else(Vec::new, |c| c.lines.clone()),
            clock: (
                scale_dip(taskbar.slot.0, dpi),
                scale_dip(taskbar.slot.1, dpi),
            ),
            placement: self.controller.draft().placement(),
            off: self.guide_hides_clock(),
            windows_clock: [
                format!("{:02}:{:02}", now.hour(), now.minute()),
                format!(
                    "{:02}/{:02}/{}",
                    now.day(),
                    u8::from(now.month()),
                    now.year()
                ),
            ],
            stale: shown.is_some_and(|s| s.stale),
            tooltip: self.tooltip.clone().filter(|tooltip| {
                self.page == Page::Clock
                    && self.controller.draft().tooltip
                    && !tooltip.text.trim().is_empty()
            }),
            calendar: self.picture(host, taskbar.system),
        }
    }

    /// Whether anything opens the ElevenClock calendar.
    fn calendar_applies(&self) -> bool {
        self.controller.draft().calendar_applies()
            || self
                .container
                .as_ref()
                .is_some_and(|program| program.opens_calendar)
    }

    /// The ElevenClock calendar as the draft would open it.
    fn picture(
        &self,
        host: &mut dyn Host,
        system: SystemAppearance,
    ) -> Option<Box<CalendarPicture>> {
        let draft = self.controller.draft();
        let shows = self.page == Page::Calendar && self.calendar_applies();
        if !shows && !self.guide_shows_calendar() {
            return None;
        }
        let format = self.shown.as_ref()?.clock.format.clone();
        let choice: &CalendarTheme = &draft.calendar_theme;
        // From what was read; the picture reads no file. Colors that are not
        // in a file yet are drawn from the link.
        let pending = draft
            .new_theme
            .as_ref()
            .map(|theme| themes::ThemeDocument::from(theme.clone()));
        let stand_in = pending
            .as_ref()
            .and(ThemeFileName::new("link.json"))
            .map(CalendarTheme::File);
        let style = OpeningTheme::default().style(
            stand_in.as_ref().unwrap_or(choice),
            system,
            |name| {
                if let Some(theme) = &pending {
                    return Ok(theme.clone());
                }
                self.themes
                    .iter()
                    .flat_map(|scan| &scan.themes)
                    .find(|(file, _)| file == name)
                    .map(|(_, theme)| theme.clone())
                    .ok_or(ThemeError::Missing)
            },
            |_| {},
        );
        let options = draft.calendar_options;
        let menu = self.theme_menu();
        Some(Box::new(CalendarPicture {
            options,
            style,
            today: host.now().date(),
            format,
            name: format!(
                "Preview of the ElevenClock calendar: {}, {}, {}",
                label_of(&VIEWS, &options.view),
                label_of(&SPACINGS, &options.spacing),
                menu.entries[menu.selected].0
            ),
        }))
    }
}

/// Below the theme list while the colors of a link are chosen.
fn new_theme_notice(theme: &CustomTheme, font_exists: impl FnOnce(&str) -> bool) -> String {
    let mut text = "Apply saves these colors as a new theme file.".to_owned();
    let document = themes::ThemeDocument::from(theme.clone());
    let hard = document.colors.hard_to_read();
    if !hard.is_empty() {
        text += &format!(" Hard to read on its background: {}.", hard.join(", "));
    }
    if theme.font().is_some_and(|font| !font_exists(font)) {
        text += " The theme's font is not installed; the system font is used.";
    }
    text
}

/// Halfway to the background, for a clock that is no longer the draft's.
pub fn dimmed(text: Rgb, background: Rgb) -> Rgb {
    let mix = |a: u8, b: u8| ((u16::from(a) * 2 + u16::from(b) * 3) / 5) as u8;
    Rgb::new(
        mix(text.r, background.r),
        mix(text.g, background.g),
        mix(text.b, background.b),
    )
}
