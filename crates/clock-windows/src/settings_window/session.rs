//! The window's draft: what each request does to it, and what the page shows of
//! it. The rules are `settings_model`'s; this only connects them to the window.
use super::{
    Id, Page,
    scene::{PageData, PreviewData},
    view::{Act, View},
};
use crate::{
    preferences_store::PreferencesStore,
    render::scale_dip,
    settings_model::{
        APPLIED_STATUS, ApplyOutcome, DAMAGED_KEPT_STATUS, FORMAT_PARTS, FORMAT_TOKENS, Field,
        INVALID_STATUS, LayoutCheck, PreviewClock, Problems, SettingsController, not_saved_status,
    },
    templates::SavedTemplate,
    theme::{Rgb, SystemAppearance, TaskbarColors, clock_palette},
};
use clock_core::{FontColor, ValidatedPreferences, format::PRESETS, template::ClockTemplate};
use std::ops::Range;
use time::OffsetDateTime;

/// The taskbar of the monitor the window is on, as its clock would see it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewTaskbar {
    pub system: SystemAppearance,
    /// What was read from the taskbar, if anything.
    pub colors: Option<TaskbarColors>,
    /// The Windows clock's size there, in 96-DPI units.
    pub slot: (i32, i32),
}

/// What the window needs from the application.
pub trait Host: LayoutCheck {
    fn now(&mut self) -> OffsetDateTime;
    /// The installed font families.
    fn font_families(&mut self) -> Vec<String>;
    fn saved_clocks(&mut self) -> Vec<SavedTemplate>;
    fn preview_taskbar(&mut self) -> PreviewTaskbar;
    /// False while update checks are unavailable, so that nothing here changes
    /// the saved choice.
    fn updates_available(&mut self) -> bool {
        true
    }
    /// The preferences are saved; the running clock takes them.
    fn applied(&mut self, preferences: ValidatedPreferences);
    /// **Exit ElevenClock-rs** was chosen.
    fn exit(&mut self);
}

/// What the window has to do after a request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    /// Put the draft's text back into the edit controls.
    Reload,
    /// Replace the format editor's selection.
    Insert(String),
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
    /// Send the keyboard to a setting that is not valid, selecting what is wrong.
    Focus(Id, Option<Range<usize>>),
    Close,
}

/// The clock to show, and whether the draft has moved on from it.
#[derive(Clone, Debug)]
struct Shown {
    clock: PreviewClock,
    stale: bool,
}

pub struct Session<S> {
    pub controller: SettingsController<S>,
    status: String,
    problems: Problems,
    shown: Option<Shown>,
    families: Vec<String>,
    saved: Vec<SavedTemplate>,
}

const SYSTEM_FONT: &str = "System font";
const CUSTOM_FORMAT: &str = "Custom format";

impl<S: PreferencesStore> Session<S> {
    /// A window opens on what is live.
    pub fn new(mut controller: SettingsController<S>, host: &mut dyn Host) -> Self {
        controller.open();
        let mut session = Self {
            families: host.font_families(),
            saved: host.saved_clocks(),
            controller,
            status: String::new(),
            problems: Problems::default(),
            shown: None,
        };
        session.evaluate(host);
        session
    }

    /// Look at the draft again. Nothing else measures or renders it.
    pub fn evaluate(&mut self, host: &mut dyn Host) {
        let now = host.now();
        self.problems = self.controller.evaluate(host, now).problems;
        match self.controller.preview_clock(now) {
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
    }

    /// An edit: the old status no longer applies.
    fn edited(&mut self, host: &mut dyn Host) {
        self.status.clear();
        self.evaluate(host);
    }

    pub fn set_format(&mut self, host: &mut dyn Host, text: &str) {
        if self.controller.draft().format != text.replace("\r\n", "\n") {
            self.controller.set_format(text);
            self.edited(host);
        }
    }
    pub fn set_font_size(&mut self, host: &mut dyn Host, text: &str) {
        if self.controller.draft().font_size != text {
            self.controller.set_font_size(text);
            self.edited(host);
        }
    }

    /// The clock for the preview, or `None` while no valid one has been seen.
    pub fn preview_clock(&self) -> Option<&PreviewClock> {
        self.shown.as_ref().map(|shown| &shown.clock)
    }

    fn start(&self) -> (Vec<String>, Option<usize>) {
        let draft = self.controller.draft();
        let items = PRESETS
            .iter()
            .map(|preset| preset.name.to_owned())
            .chain(self.saved.iter().map(|saved| saved.name.clone()))
            .collect();
        let preset = PRESETS
            .iter()
            .position(|preset| preset.format == draft.format);
        let saved = || {
            self.saved.iter().position(|saved| {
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

    fn list(&self, owner: Id) -> Option<(Vec<String>, Option<usize>)> {
        match owner {
            Id::StartFrom => Some(self.start()),
            Id::Font => Some(self.fonts()),
            Id::More => Some((
                FORMAT_TOKENS
                    .iter()
                    .map(|(token, what)| format!("{token}  {what}"))
                    .collect(),
                None,
            )),
            _ => None,
        }
    }

    fn choose(&mut self, host: &mut dyn Host, owner: Id, index: usize) -> Vec<Effect> {
        match owner {
            Id::StartFrom => {
                if !self.controller.select_preset(index) {
                    let template = index
                        .checked_sub(PRESETS.len())
                        .and_then(|at| self.saved.get(at))
                        .and_then(|saved| ClockTemplate::from_link(&saved.link).ok());
                    let Some(template) = template else {
                        return Vec::new();
                    };
                    self.controller.stage_template(&template);
                }
                self.edited(host);
                vec![Effect::Reload]
            }
            Id::Font => {
                let (items, _) = self.fonts();
                let family = match index {
                    0 => "",
                    _ => items.get(index).map_or("", String::as_str),
                };
                self.controller.set_font_family(family);
                self.edited(host);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn perform(&mut self, host: &mut dyn Host, view: &View, act: Act) -> Vec<Effect> {
        let editable = !self.controller.saving_blocked();
        match act {
            Act::ShowPage(_) => Vec::new(),
            Act::Exit => {
                host.exit();
                self.close()
            }
            Act::InsertPart(part) => FORMAT_PARTS
                .get(part)
                .map(|(_, token)| Effect::Insert((*token).to_owned()))
                .into_iter()
                .collect(),
            // The entry about leading zeros inserts its example.
            Act::InsertToken(at) => FORMAT_TOKENS
                .get(at)
                .map(|(token, _)| Effect::Insert((*token).to_owned()))
                .into_iter()
                .collect(),
            Act::Open(owner) => self
                .list(owner)
                .map(|(items, selected)| Effect::OpenList {
                    owner,
                    items,
                    selected,
                })
                .into_iter()
                .collect(),
            Act::Arrow(owner, key) => {
                let Some((items, selected)) = self.list(owner) else {
                    return Vec::new();
                };
                match View::closed_choice(key, selected, items.len()) {
                    Some(index) => self.choose(host, owner, index),
                    None => Vec::new(),
                }
            }
            Act::Choose(owner, index) if editable => self.choose(host, owner, index),
            Act::Choose(..) => Vec::new(),
            Act::StepSize(up) => {
                self.controller.step_font_size(up);
                self.edited(host);
                vec![Effect::Reload]
            }
            Act::Toggle(id) => {
                let draft = self.controller.draft();
                let (style, text, background) =
                    (draft.text_style, draft.font_color, draft.background_color);
                match id {
                    Id::Bold => self.controller.set_bold(!style.bold),
                    Id::Italic => self.controller.set_italic(!style.italic),
                    // Turning a color on asks for it; cancelling leaves it off.
                    Id::TextColorSwitch => match text {
                        Some(_) => self.controller.set_font_color(None),
                        None => return vec![Effect::PickColor(Id::TextColor, None)],
                    },
                    Id::BackgroundSwitch => match background {
                        Some(_) => self.controller.set_background_color(None),
                        None => return vec![Effect::PickColor(Id::Background, None)],
                    },
                    _ => return Vec::new(),
                }
                self.edited(host);
                Vec::new()
            }
            Act::Align(alignment) => {
                self.controller.set_alignment(alignment);
                self.edited(host);
                Vec::new()
            }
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
                self.controller.reset_to_defaults();
                if !host.updates_available() {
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

    pub fn set_color(&mut self, host: &mut dyn Host, id: Id, color: FontColor) {
        if id == Id::Background {
            self.controller.set_background_color(Some(color));
        } else {
            self.controller.set_font_color(Some(color));
        }
        self.edited(host);
    }

    /// Cancel, Escape and the close button: whatever was not applied is dropped.
    pub fn close(&mut self) -> Vec<Effect> {
        self.controller.finish_first_run();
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
        if !host.updates_available() {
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
                self.problem_focus(view)
            }
            ApplyOutcome::NotSaved(message) => {
                crate::logging::log(&format!("settings were not saved: {message}"));
                self.status = not_saved_status(&message);
                Vec::new()
            }
        }
    }

    /// Where the first problem of the Clock page is.
    fn problem_focus(&self, view: &View) -> Vec<Effect> {
        if view.page != Page::Clock {
            return Vec::new();
        }
        let (id, selection) = match self.problems.first() {
            Some(Field::Format) => (
                Id::Format,
                self.problems
                    .format
                    .as_ref()
                    .and_then(|problem| problem.selection.clone()),
            ),
            Some(Field::FontSize) => (Id::Size, None),
            Some(Field::FontFamily) => (Id::Font, None),
            _ => return Vec::new(),
        };
        vec![Effect::Focus(id, selection)]
    }

    /// What the window shows now, at `dpi`.
    pub fn data(&self, host: &mut dyn Host, page: Page, dpi: u32) -> PageData {
        let draft = self.controller.draft();
        let (items, selected) = self.start();
        let start = selected
            .and_then(|at| items.get(at).cloned())
            .unwrap_or_else(|| CUSTOM_FORMAT.into());
        let family = draft.font_family.trim();
        let format_message = self
            .problems
            .format
            .as_ref()
            .map(|problem| problem.message.clone())
            .or_else(|| self.problems.fit.clone())
            .unwrap_or_default();
        let font_message = self
            .problems
            .font
            .clone()
            .or_else(|| self.problems.font_family.clone())
            .unwrap_or_default();
        PageData {
            page,
            format: draft.format.clone(),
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
            text_color: draft.font_color.map(Rgb::from),
            background: draft.background_color.map(Rgb::from),
            format_message,
            font_message,
            color_warning: self.controller.color_warning().unwrap_or_default().into(),
            status: if self.status.is_empty() {
                self.controller.notice().unwrap_or_default()
            } else {
                self.status.clone()
            },
            editable: !self.controller.saving_blocked(),
            can_apply: self.controller.can_apply(),
            preview: self.preview(host, dpi),
        }
    }

    fn preview(&self, host: &mut dyn Host, dpi: u32) -> PreviewData {
        let taskbar = host.preview_taskbar();
        let shown = self.shown.as_ref();
        let clock = shown.map(|shown| &shown.clock);
        let background = clock.and_then(|c| c.background_color).map(Rgb::from);
        let (palette, _) = clock_palette(taskbar.system, taskbar.colors, background);
        let high_contrast = matches!(taskbar.system, SystemAppearance::HighContrast { .. });
        let text = clock
            .and_then(|c| c.font_color)
            .filter(|_| !high_contrast)
            .map_or(palette.foreground, Rgb::from);
        let width = taskbar.slot.0 + i32::from(clock.map_or(0, |c| c.extra_width_dip));
        PreviewData {
            taskbar: palette.background,
            text,
            lines: clock.map_or_else(Vec::new, |c| c.lines.clone()),
            clock: (scale_dip(width, dpi), scale_dip(taskbar.slot.1, dpi)),
            on_left: clock.is_some_and(|c| c.clock_on_left),
            stale: shown.is_some_and(|s| s.stale),
        }
    }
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
