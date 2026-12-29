//! The guide of the program that contains the clock: which page shows, and what the clock's
//! own parts of it change. Next applies the draft, so the taskbar shows the answers at once.
use super::*;
use crate::{
    container::{Guide, Part},
    settings_window::{Question, scene::GuideData},
};
use clock_core::questions::{Answers, DateStyle, TimeStyle, WeekStyle, WeekdayStyle};

const TIMES: [(TimeStyle, &str); 3] = [
    (TimeStyle::Hours24, "21:05"),
    (TimeStyle::Hours12, "9:05 PM"),
    (TimeStyle::Hidden, "Hidden"),
];
const WEEKS: [(WeekStyle, &str); 3] = [
    (WeekStyle::IsoDate, "2642.2 (year, week, day)"),
    (WeekStyle::Number, "W42"),
    (WeekStyle::Hidden, "Hidden"),
];
const WEEKDAYS: [(WeekdayStyle, &str); 3] = [
    (WeekdayStyle::Hidden, "Hidden"),
    (WeekdayStyle::Short, "Tue"),
    (WeekdayStyle::Full, "Tuesday"),
];
const DATES: [(DateStyle, &str); 5] = [
    (DateStyle::DayFirst, "13/10/2026"),
    (DateStyle::MonthFirst, "10/13/2026"),
    (DateStyle::YearFirst, "2026-10-13"),
    (DateStyle::Named, "13 Oct 2026"),
    (DateStyle::Hidden, "Hidden"),
];

/// Where someone is in the guide.
#[derive(Clone, Debug)]
pub(super) struct Progress {
    at: usize,
    /// The format itself shows, although the questions could have made it.
    write: bool,
    /// What a click did before, for when the calendar is turned off again.
    click: ClickChoice,
    /// Whether to start with Windows once the guide is done.
    startup: bool,
}

impl<S: PreferencesStore> Session<S> {
    fn guide(&self) -> Option<&Guide> {
        self.container.as_ref()?.guide.as_ref()
    }

    /// The guide is about to be shown, from its first page.
    pub(super) fn enter_guide(&mut self, host: &mut dyn Host) {
        self.read_container(host);
        let Some(fresh) = self.guide().map(|guide| guide.fresh) else {
            self.enter(host, Page::Clock);
            return;
        };
        self.read_themes(host);
        self.status.clear();
        self.startup_feedback.clear();
        let startup = host.startup_state();
        let refused = matches!(startup, Some(Ok(StartupState::DisabledInWindows)));
        let view = startup_view(startup);
        // A clock that was set up before stays as it is.
        if fresh
            && self.controller.first_run()
            && !self.controller.is_dirty()
            && let Some(format) = Answers::default().format()
        {
            self.controller.set_format(&format);
        }
        self.guide_at = Some(Progress {
            at: 0,
            write: false,
            click: match self.controller.draft().click {
                ClickChoice::AppCalendar => ClickChoice::Calendar,
                other => other,
            },
            // Whoever turned it off in Windows meant it.
            startup: view.on || fresh && view.can_toggle && !refused,
        });
        self.startup = Some(view);
        self.evaluate(host);
    }

    fn answers(&self) -> Option<Answers> {
        Answers::of(&self.controller.draft().format)
    }

    fn clock_on(&self) -> bool {
        let switch = self
            .container
            .as_ref()
            .and_then(|c| c.clock_switch.as_ref());
        !matches!(switch, Some(Row::Switch { on: false, .. }))
    }

    /// The clock in the pictures is off.
    pub(super) fn guide_hides_clock(&self) -> bool {
        self.page == Page::Guide && !self.clock_on()
    }

    pub(super) fn guide_shows_calendar(&self) -> bool {
        self.page == Page::Guide
            && self
                .guide_step()
                .is_some_and(|(_, step)| step.parts.contains(&Part::Calendar))
    }

    /// The page that shows. There can be fewer of them than before.
    fn guide_step(&self) -> Option<(usize, &crate::container::Step)> {
        let steps = &self.guide()?.steps;
        let at = self.guide_at.as_ref()?.at.min(steps.len().checked_sub(1)?);
        Some((at, &steps[at]))
    }

    pub(super) fn guide_data(&self) -> GuideData {
        let (Some(guide), Some((at, step)), Some(progress)) =
            (self.guide(), self.guide_step(), self.guide_at.as_ref())
        else {
            return GuideData::default();
        };
        let draft = self.controller.draft();
        let answers = self.answers().filter(|_| !progress.write);
        let shown = answers.unwrap_or_default();
        let startup = self.startup.as_ref();
        let can_change = startup.is_some_and(|view| view.can_toggle);
        let problem = self.problems.format.as_ref();
        GuideData {
            step: step.clone(),
            of: guide.of,
            first: at == 0,
            last: at + 1 == guide.steps.len(),
            clock_on: self.clock_on(),
            answers: answers.map(|a| {
                [
                    (Question::Time, label_of(&TIMES, &a.time)),
                    (Question::Week, label_of(&WEEKS, &a.week)),
                    (Question::Weekday, label_of(&WEEKDAYS, &a.weekday)),
                    (Question::Date, label_of(&DATES, &a.date)),
                ]
            }),
            time_shows: shown.time != TimeStyle::Hidden,
            seconds: shown.seconds,
            format: draft.format.clone(),
            format_message: problem.map(|p| p.message.clone()).unwrap_or_default(),
            calendar: draft.click == ClickChoice::AppCalendar,
            calendar_hint: match (draft.click, progress.click) {
                (ClickChoice::AppCalendar, _) => {
                    "Your notifications no longer open with it. Press Win+N for those."
                }
                (_, ClickChoice::Launch) => "Off: a click opens your program or document, as now.",
                _ => "Off: a click opens the Windows calendar and your notifications, as now.",
            }
            .into(),
            view: label_of(&VIEWS, &draft.calendar_options.view),
            startup: progress.startup,
            startup_can_change: can_change,
            startup_message: if self.startup_feedback.is_empty() && !can_change {
                self.named(startup.map_or("", |view| &view.text))
            } else {
                self.named(&self.startup_feedback)
            },
        }
    }

    /// The list of answers to `question`, and the one given.
    pub(super) fn question_list(&self, question: Question) -> (Vec<String>, Option<usize>) {
        fn of<T: PartialEq>(list: &[(T, &str)], value: &T) -> (Vec<String>, Option<usize>) {
            (names(list), list.iter().position(|(of, _)| of == value))
        }
        let a = self.answers().unwrap_or_default();
        match question {
            Question::Time => of(&TIMES, &a.time),
            Question::Week => of(&WEEKS, &a.week),
            Question::Weekday => of(&WEEKDAYS, &a.weekday),
            Question::Date => of(&DATES, &a.date),
        }
    }

    pub(super) fn answer(
        &mut self,
        host: &mut dyn Host,
        question: Question,
        index: usize,
    ) -> Vec<Effect> {
        let mut a = self.answers().unwrap_or_default();
        let known = match question {
            Question::Time => TIMES.get(index).map(|of| a.time = of.0),
            Question::Week => WEEKS.get(index).map(|of| a.week = of.0),
            Question::Weekday => WEEKDAYS.get(index).map(|of| a.weekday = of.0),
            Question::Date => DATES.get(index).map(|of| a.date = of.0),
        };
        if known.is_some() {
            self.answered(host, a);
        }
        vec![Effect::Reload]
    }

    fn answered(&mut self, host: &mut dyn Host, mut answers: Answers) {
        answers.seconds &= answers.time != TimeStyle::Hidden;
        match answers.format() {
            Some(format) => {
                self.controller.set_format(&format);
                self.edited(host);
            }
            None => self.status = "The clock has to show something.".into(),
        }
    }

    /// The guide's own controls; `None` for what works as on every other page.
    pub(super) fn guide_act(
        &mut self,
        host: &mut dyn Host,
        view: &View,
        act: &Act,
    ) -> Option<Vec<Effect>> {
        if self.page != Page::Guide {
            return None;
        }
        match act {
            Act::Ok => return Some(self.guide_next(host, view)),
            Act::Press(Id::GuideBack) => {
                // Also when the draft has a mistake: it is still there on the way back.
                let at = self.guide_step().map_or(0, |(at, _)| at);
                self.go_to(at.saturating_sub(1));
            }
            Act::Press(Id::GuideWrite) => {
                let readable = self.answers().is_some();
                if let Some(progress) = &mut self.guide_at {
                    progress.write = readable && !progress.write;
                }
                if !readable {
                    self.answered(host, Answers::default());
                }
            }
            Act::Press(Id::GuideLink(wanted)) => {
                let to = self.guide_step().and_then(|(_, step)| {
                    let links = step.parts.iter().filter_map(|part| match part {
                        Part::Link { to, .. } => Some(*to),
                        _ => None,
                    });
                    links.into_iter().nth(usize::from(*wanted))
                });
                let to = to?;
                if self.guide_done(host, view) {
                    self.enter(host, to);
                    return Some(vec![
                        Effect::Grow,
                        Effect::Focus {
                            page: to,
                            id: Id::Nav(to),
                            selection: None,
                        },
                    ]);
                }
            }
            Act::Toggle(Id::GuideSeconds) => {
                if let Some(a) = self.answers() {
                    let seconds = !a.seconds;
                    self.answered(host, Answers { seconds, ..a });
                }
            }
            Act::Toggle(Id::GuideCalendar) => {
                let before = self.guide_at.as_ref()?.click;
                let on = self.controller.draft().click == ClickChoice::AppCalendar;
                let click = if on { before } else { ClickChoice::AppCalendar };
                self.controller.set_click(click);
                self.edited(host);
            }
            Act::Toggle(Id::GuideStartup) => {
                let progress = self.guide_at.as_mut()?;
                progress.startup = !progress.startup;
            }
            _ => return None,
        }
        Some(vec![Effect::Reload])
    }

    fn go_to(&mut self, at: usize) {
        self.status.clear();
        if let Some(progress) = &mut self.guide_at {
            progress.at = at;
        }
    }

    /// Save what the page changed about the clock. False if that has to wait, with what
    /// to do about it.
    fn guide_apply(&mut self, host: &mut dyn Host, view: &View) -> Result<(), Vec<Effect>> {
        if !self.controller.is_dirty() {
            return Ok(());
        }
        let effects = self.apply(host, view, false, None);
        if !self.controller.is_dirty() {
            self.status.clear();
            return Ok(());
        }
        // Applying goes to the page of Settings with the mistake. Here the guide stays, and
        // says what is wrong if its own pages do not show it.
        self.page = Page::Guide;
        if let Some(problem) = &self.problems.format {
            self.status.clone_from(&problem.message);
        }
        Err(effects
            .into_iter()
            .filter(|effect| matches!(effect, Effect::ConfirmRecovery { .. }))
            .chain([Effect::Reload])
            .collect())
    }

    fn guide_next(&mut self, host: &mut dyn Host, view: &View) -> Vec<Effect> {
        if let Err(effects) = self.guide_apply(host, view) {
            return effects;
        }
        let (Some((at, _)), Some(guide)) = (self.guide_step(), self.guide()) else {
            return self.close();
        };
        if at + 1 < guide.steps.len() {
            self.go_to(at + 1);
            return vec![Effect::Reload];
        }
        if self.guide_done(host, view) {
            return self.close();
        }
        vec![Effect::Reload]
    }

    /// The end of the guide. False if something could not be saved, which then shows.
    fn guide_done(&mut self, host: &mut dyn Host, view: &View) -> bool {
        if self.guide_apply(host, view).is_err() {
            return false;
        }
        let wanted = self.guide_at.as_ref().is_some_and(|p| p.startup);
        let now = self.startup.clone().unwrap_or_default();
        if now.can_toggle && now.on != wanted {
            self.change_startup(
                host,
                if wanted {
                    StartupAction::Enable
                } else {
                    StartupAction::Disable
                },
            );
            let on = self.startup.as_ref().is_some_and(|view| view.on);
            if on != wanted {
                // Said once. The next time, the guide ends with it as it is.
                if let Some(progress) = &mut self.guide_at {
                    progress.startup = on;
                }
                return false;
            }
        }
        self.controller.finish_first_run();
        self.guide_at = None;
        if let Some(container) = host.container() {
            container.guide_ended(true);
        }
        true
    }

    /// The window closes. Someone who has not finished the guide is asked again.
    pub fn leave_guide(&mut self, host: &mut dyn Host) {
        if self.guide_at.take().is_some()
            && let Some(container) = host.container()
        {
            container.guide_ended(false);
        }
    }
}
