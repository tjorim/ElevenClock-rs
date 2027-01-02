//! The app's side of Settings (UI thread only): what lives while the window is
//! closed (the preferences session, update checks and the notification about an
//! update) and the [`Host`] that is lent to the open window.
//!
//! The window is `settings_window`'s. Everything it keeps, down to its window
//! classes and the saved clocks it listed, exists only while it is open. What it
//! asks of the running clock or the update checks is noted and done after its
//! call has returned, so that the runtime is changed outside the boundary that
//! catches the window's failures: a Settings window that fails or panics is
//! logged and closed, the tray says so, and the clock keeps running.
use crate::{
    bindings::*,
    calendar::themes,
    container::{Container, ContainerPage, Guide, Row},
    interaction, logging, managed,
    preferences_store::{PreferenceSession, PreferencesStore},
    render::{font_families, font_family_exists},
    runtime::{Diagnostics, Input, Platform, Runtime, TaskbarReading},
    settings_model::{
        self, ApplyHost, CHECK_FAILED_STATUS, FitProblem, FitQuery, LayoutCheck,
        SettingsController, StartupAction,
    },
    settings_window::{
        Id, Page, SettingsWindow, copy_to_clipboard, open_in_windows, preview_taskbar,
        session::{Host, Open, PreviewTaskbar},
        window_monitor,
    },
    startup::{
        RegistryRunKey, StartupController, StartupError, StartupKind, StartupState,
        current_executable,
    },
    support::{self, ClipboardError, Environment},
    template_protocol::{self, Links},
    templates::{Library, SavedTemplate},
    time_zone::Zone,
    update_check::{
        self, CheckResult, Failure, ResultKind, UpdateAccess, UpdateRuntime, native::Worker,
    },
    update_policy,
};
use clock_core::{
    CompiledFormat, Names, TextStyle, ThemeFileName, Times, ValidatedPreferences,
    design::SharedDesign, template::ClockTemplate, theme::CustomTheme,
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    time::Duration,
};
use time::OffsetDateTime;

/// Posted to this thread when an update check ends, so that the loop wakes.
const WM_UPDATE_CHECKED: u32 = WM_APP as u32 + 10;

/// Who holds the preferences session.
enum Place<S: PreferencesStore> {
    Closed(Box<SettingsController<S>>),
    Open(Box<SettingsWindow<S>>),
}

/// What the open window was last told about, to tell it only of changes.
#[derive(PartialEq)]
struct Shown {
    diagnostics: Diagnostics,
    taskbar: TaskbarReading,
    environment: Environment,
    checking: bool,
    region: u64,
    /// The pages of the program that contains the clock.
    pages: Vec<ContainerPage>,
    clock_switch: Option<Row>,
    clock_rows: Vec<Row>,
    guide: Option<Guide>,
}

/// What the app holds for Settings beside the preferences session.
#[derive(Default)]
struct Side {
    /// The program that contains the clock.
    container: Option<Box<dyn Container>>,
    /// Gathered when first asked for; the fields below are kept in step here.
    facts: Option<Environment>,
    managed: bool,
    update_policy: bool,
    update_automatic: bool,
    update_result: Option<ResultKind>,
    startup: Option<StartupKind>,
    updates: UpdateRuntime,
    update_due: Option<Duration>,
    update_worker: Option<Worker>,
    /// The page of the release that a check found.
    release_url: Option<String>,
    /// The saved clocks, while the window is open and once they could be read.
    library: Option<Library>,
    // What the window asked for, done once its call has returned.
    applied: Option<ValidatedPreferences>,
    check_requested: bool,
}

impl Side {
    /// Tell the program that contains the clock. A failure in it must not end the clock.
    fn tell_closed(&mut self) {
        if let Some(container) = &mut self.container
            && catch_unwind(AssertUnwindSafe(|| container.settings_closed())).is_err()
        {
            logging::log("The program failed after Settings closed");
        }
    }

    /// Who may check for updates now. Asked after every message, so inside another
    /// program, where neither fact changes the answer, only the report reads them.
    fn read_access(&mut self) -> UpdateAccess {
        if self.container.is_some() {
            return UpdateAccess::Contained;
        }
        self.read_facts();
        UpdateAccess::new(self.managed, self.update_policy)
    }
    /// Read managed mode and the update policy now.
    fn read_facts(&mut self) {
        self.managed = self.container.is_none() && managed::detect();
        self.update_policy = update_policy::disables_update_checks();
    }
    /// The facts of the report, with the access as last read.
    fn environment(&mut self) -> Environment {
        let facts = self.facts.get_or_insert_with(support::detect_environment);
        Environment {
            managed: self.managed,
            program: self.container.as_ref().map(|container| support::Program {
                name: container.name(),
                version: container.version(),
            }),
            update_policy: self.update_policy,
            update_automatic: self.update_automatic,
            update_result: self.update_result.unwrap_or(facts.update_result),
            startup: self.startup.unwrap_or(facts.startup),
            ..facts.clone()
        }
    }
    fn cancel_update(&mut self) {
        self.updates.cancel();
        if let Some(worker) = &self.update_worker {
            worker.cancel();
        }
    }
}

/// The [`Host`] of one call into the window.
struct AppHost<'a, P: Platform> {
    runtime: &'a mut Runtime<P>,
    side: &'a mut Side,
}

impl<P: Platform> LayoutCheck for AppHost<'_, P> {
    fn check(
        &mut self,
        format: &CompiledFormat,
        font_pt: u8,
        style: TextStyle,
        family: Option<&str>,
        query: FitQuery,
        now: Times,
    ) -> Vec<FitProblem> {
        self.runtime
            .check(format, font_pt, style, family, query, now)
    }
    fn has_font(&mut self, family: &str) -> bool {
        font_family_exists(family)
    }
    fn date_names(&mut self) -> Names {
        self.runtime.windows_date_names()
    }
    fn second_time(&mut self, zone: &str, at: OffsetDateTime) -> Option<OffsetDateTime> {
        self.runtime.platform_mut().zone_time(zone, at)
    }
}

impl<P: Platform> ApplyHost for AppHost<'_, P> {
    fn save_theme(
        &mut self,
        theme: &CustomTheme,
    ) -> Result<themes::SavedTheme, themes::ThemeError> {
        let folder =
            themes::folder().map_err(|error| themes::ThemeError::Unreadable(error.kind()))?;
        themes::save(&folder, theme)
    }
    fn remove_theme(&mut self, file: &ThemeFileName) {
        // Only ever the file that was made a moment ago.
        if themes::folder()
            .and_then(|folder| std::fs::remove_file(folder.join(file.as_str())))
            .is_err()
        {
            logging::log("a theme file that is not used could not be removed");
        }
    }
}

impl Side {
    fn startup_controller(&self) -> Option<StartupController<RegistryRunKey>> {
        let path = current_executable()?;
        Some(match &self.container {
            Some(container) => {
                StartupController::for_host(RegistryRunKey::named(&container.startup_value()), path)
            }
            None => StartupController::new(RegistryRunKey::new(), path),
        })
    }
}

impl<P: Platform> Host for AppHost<'_, P> {
    fn now(&mut self) -> OffsetDateTime {
        self.runtime.platform_mut().local_now()
    }
    fn time_zones(&mut self) -> Vec<Zone> {
        self.runtime.platform_mut().time_zones()
    }
    fn font_families(&mut self) -> Vec<String> {
        font_families()
    }
    /// What the clock on the window's monitor has measured; the screen is read
    /// only for what it has not.
    fn preview_taskbar(&mut self) -> PreviewTaskbar {
        let system = self.runtime.platform_mut().system_appearance();
        let known = window_monitor().map_or_else(TaskbarReading::default, |monitor| {
            self.runtime.taskbar_reading(monitor, system)
        });
        let mut taskbar = match known.colors {
            Some(colors) => PreviewTaskbar {
                system,
                colors: Some(colors),
                slot: (80, 48),
            },
            None => preview_taskbar(),
        };
        if let Some(clock) = known.clock {
            taskbar.slot = clock;
        }
        taskbar
    }
    fn saved_clocks(&mut self) -> Option<Vec<SavedTemplate>> {
        if self.side.library.is_none() {
            self.side.library = Library::open().ok();
        }
        self.side
            .library
            .as_ref()
            .map(|library| library.entries().to_vec())
    }
    fn save_clock(&mut self, name: &str, clock: &ClockTemplate) -> Result<(), String> {
        match &mut self.side.library {
            Some(library) => library.save(name, clock).map_err(|error| error.to_string()),
            None => Err(settings_model::SAVE_NEEDS_VALID.into()),
        }
    }
    fn delete_clock(&mut self, name: &str) -> Result<(), String> {
        match &mut self.side.library {
            Some(library) => library.remove(name).map_err(|error| error.to_string()),
            None => Err(settings_model::CHOOSE_SAVED.into()),
        }
    }
    fn themes(&mut self) -> themes::Scan {
        themes::folder().map_or_else(|_| Default::default(), |folder| themes::scan(&folder))
    }
    fn startup_state(&mut self) -> Option<Result<StartupState, StartupError>> {
        let mut controller = self.side.startup_controller()?;
        Some(controller.status().map(|(state, program)| {
            // The diagnostics report names the program that starts at sign-in.
            self.side.startup = Some(program);
            state
        }))
    }
    fn change_startup(&mut self, action: StartupAction) -> Result<(), StartupError> {
        // Without the program's path the window offers no change.
        let Some(mut controller) = self.side.startup_controller() else {
            return Ok(());
        };
        let result = match action {
            StartupAction::Enable => controller.enable(),
            StartupAction::Disable => controller.disable(),
            StartupAction::Repair => controller.repair(),
        };
        match &result {
            Ok(()) => logging::log("login startup registration changed"),
            Err(error) => logging::log(&format!(
                "login startup was not changed: {}",
                error.message()
            )),
        }
        result
    }
    fn template_links(&mut self) -> Option<Links> {
        // A link starts a program with `--template`, which only this app knows.
        if self.side.container.is_some() {
            return None;
        }
        current_executable().and_then(|exe| template_protocol::state(&exe).ok())
    }
    fn set_template_links(&mut self, enabled: bool) -> Option<bool> {
        if self.side.container.is_some() {
            return None;
        }
        current_executable().map(|exe| template_protocol::set_enabled(&exe, enabled).is_ok())
    }
    fn environment(&mut self) -> Environment {
        self.side.read_facts();
        self.side.environment()
    }
    fn diagnostics(&mut self) -> Diagnostics {
        self.runtime.diagnostics()
    }
    fn recent_log(&mut self) -> Vec<String> {
        logging::recent()
    }
    fn refresh_status(&mut self) {
        self.runtime.refresh_status();
    }
    fn restart(&mut self) {
        crate::runtime::native::request_restart();
    }
    fn copy(&mut self, text: &str) -> Result<(), ClipboardError> {
        copy_to_clipboard(text)
    }
    fn open(&mut self, what: Open) -> bool {
        let what = match (what, &self.side.release_url) {
            (Open::Releases, Some(url)) => Open::Website(url.clone()),
            (what, _) => what,
        };
        let opened = open_in_windows(&what);
        if !opened && what == Open::ReleaseNotes {
            logging::log("the What's new page could not be opened");
        }
        opened
    }
    fn check_for_updates(&mut self) -> bool {
        self.side.check_requested = true;
        true
    }
    fn checking_for_updates(&mut self) -> bool {
        self.side.check_requested || self.side.update_worker.is_some()
    }
    fn applied(&mut self, preferences: ValidatedPreferences) {
        self.side.applied = Some(preferences);
    }
    fn announcement_ended(&mut self) {
        self.runtime.platform_mut().set_update_announced(false);
    }
    fn exit(&mut self) {
        crate::runtime::native::request_exit();
    }
    fn container(&mut self) -> Option<&mut dyn Container> {
        match &mut self.side.container {
            Some(container) => Some(container.as_mut()),
            None => None,
        }
    }
}

/// The preferences session, wherever it is; the other fields stay free.
fn holder<S: PreferencesStore>(place: &mut Option<Place<S>>) -> &mut SettingsController<S> {
    match place.as_mut().expect("the preferences have a holder") {
        Place::Closed(controller) => controller,
        Place::Open(window) => window.controller(),
    }
}

pub(crate) struct Settings<S: PreferencesStore> {
    /// Always `Some` between calls.
    place: Option<Place<S>>,
    side: Side,
    shown: Option<Shown>,
    /// An update's notification has not been shown yet.
    notification_waiting: bool,
    /// Its attempts that Windows refused.
    notification_refused: u8,
}

impl<S: PreferencesStore> Settings<S> {
    pub(crate) fn new(
        session: PreferenceSession<S>,
        container: Option<Box<dyn Container>>,
    ) -> Self {
        let controller = Box::new(SettingsController::new(session));
        Self {
            notification_waiting: container.is_none() && controller.notifies_update(),
            notification_refused: 0,
            place: Some(Place::Closed(controller)),
            side: Side {
                container,
                ..Side::default()
            },
            shown: None,
        }
    }

    fn controller(&mut self) -> &mut SettingsController<S> {
        holder(&mut self.place)
    }

    pub(crate) fn is_open(&self) -> bool {
        matches!(self.place, Some(Place::Open(_)))
    }

    /// Call the open window, if there is one, lending it what it needs.
    fn with_window<P: Platform, R>(
        &mut self,
        runtime: &mut Runtime<P>,
        call: impl FnOnce(&mut SettingsWindow<S>, &mut AppHost<'_, P>) -> R,
    ) -> Option<R> {
        let Some(Place::Open(window)) = &mut self.place else {
            return None;
        };
        let mut host = AppHost {
            runtime,
            side: &mut self.side,
        };
        let result = catch_unwind(AssertUnwindSafe(|| call(window, &mut host))).ok();
        if result.is_none() {
            logging::log("Settings was closed after an internal error");
            self.close_window();
            runtime.platform_mut().notify_settings_failed();
        }
        result
    }

    /// Open the window, or bring the open one forward with its unsaved edits.
    pub(crate) fn show_or_focus<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        self.open_at(runtime, Page::Clock);
    }

    /// `page` is only for a window that was not open.
    fn open_at<P: Platform>(&mut self, runtime: &mut Runtime<P>, page: Page) {
        match self.place.take().expect("the preferences have a holder") {
            Place::Open(window) => {
                window.focus();
                self.place = Some(Place::Open(window));
            }
            Place::Closed(controller) => {
                let mut host = AppHost {
                    runtime,
                    side: &mut self.side,
                };
                self.place = Some(
                    match SettingsWindow::open_at(*controller, &mut host, page) {
                        Ok(window) => Place::Open(Box::new(window)),
                        Err((error, controller)) => {
                            logging::log(&format!("Settings could not be opened: {error}"));
                            runtime.platform_mut().notify_settings_failed();
                            self.side.tell_closed();
                            Place::Closed(controller)
                        }
                    },
                );
                self.finish_call(runtime);
            }
        }
    }

    /// Open the guide of the program that contains the clock.
    pub(crate) fn show_guide<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        let there = match &mut self.side.container {
            Some(container) => container.guide().is_some(),
            None => false,
        };
        if !there || self.shows_guide() {
            self.show_or_focus(runtime);
        } else if self.is_open() {
            self.open_instead(runtime, Page::Guide);
        } else {
            self.open_at(runtime, Page::Guide);
        }
    }

    fn shows_guide(&self) -> bool {
        matches!(&self.place, Some(Place::Open(window)) if window.is_guide())
    }

    /// Replace the open window by one with `page`.
    fn open_instead<P: Platform>(&mut self, runtime: &mut Runtime<P>, page: Page) {
        self.with_window(runtime, |window, host| window.open_instead(host, page));
        self.finish_call(runtime);
    }

    /// Open the window at a page of the program that contains the clock, with the keyboard
    /// in the text row `field`.
    pub(crate) fn show_container_page<P: Platform>(
        &mut self,
        runtime: &mut Runtime<P>,
        page: u8,
        field: Option<u16>,
    ) {
        if self.shows_guide() {
            self.open_instead(runtime, Page::Clock);
        }
        self.show_or_focus(runtime);
        self.with_window(runtime, |window, host| {
            let there = host
                .container()
                .is_some_and(|program| usize::from(page) < program.pages().len());
            if there {
                window.show_page(host, Page::Container(page), field.map(Id::ContainerText));
            }
        });
        self.finish_call(runtime);
    }

    pub(crate) fn show_clock_page<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        if self.shows_guide() {
            self.open_instead(runtime, Page::Clock);
        }
        self.show_or_focus(runtime);
        self.with_window(runtime, |window, host| {
            window.show_page(host, Page::Clock, None)
        });
        self.finish_call(runtime);
    }

    pub(crate) fn receive_template<P: Platform>(
        &mut self,
        runtime: &mut Runtime<P>,
        design: &SharedDesign,
    ) {
        self.show_or_focus(runtime);
        self.with_window(runtime, |window, host| {
            window.receive_template(host, design);
        });
        self.finish_call(runtime);
    }

    /// Keys and the wheel of the open window: true if the message was used.
    pub(crate) fn handle_message<P: Platform>(
        &mut self,
        runtime: &mut Runtime<P>,
        message: &MSG,
    ) -> bool {
        if !self.is_open() {
            return false;
        }
        // What the window asked for is done by `service`, which follows.
        self.with_window(runtime, |window, host| window.handle_message(host, message))
            .unwrap_or(true)
    }

    /// Call after every message: acts on what the window's procedures queued.
    pub(crate) fn service<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        if let Some(Err(error)) = self.with_window(runtime, |window, host| window.service(host)) {
            logging::log(&format!("Settings was closed: {error}"));
            self.close_window();
            runtime.platform_mut().notify_settings_failed();
        }
        self.finish_call(runtime);
    }

    /// Do what the window asked for, and let go of it once it has closed.
    fn finish_call<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        if let Some(applied) = self.side.applied.take() {
            if !applied.update_check_enabled() && self.side.updates.is_automatic() {
                self.side.cancel_update();
            }
            // Already on disk: only now does the running clock change.
            runtime.handle(Input::Preferences(applied));
        }
        if std::mem::take(&mut self.side.check_requested) {
            self.start_update(runtime);
        }
        let mut next = None;
        if let Some(Place::Open(window)) = &self.place
            && !window.is_open()
        {
            next = window.next();
            if next.is_some() {
                interaction::hold_foreground();
            }
            self.close_window();
        }
        // Also after an error closed it, or it could not open.
        if !self.is_open() {
            runtime.forget_fit();
        }
        if let Some(page) = next {
            self.open_at(runtime, page);
        }
    }

    /// Destroy the window. Whatever was not applied is dropped.
    fn close_window(&mut self) {
        match self.place.take() {
            Some(Place::Open(window)) => {
                let mut controller = window.into_controller();
                controller.discard();
                self.place = Some(Place::Closed(Box::new(controller)));
            }
            closed => {
                self.place = closed;
                return;
            }
        }
        // A check the user asked for has nobody to tell any more.
        if !self.side.updates.is_automatic() {
            self.side.cancel_update();
        }
        self.side.library = None;
        self.shown = None;
        self.side.tell_closed();
    }

    /// Call after the runtime has handled the pending work: the open window
    /// follows what has changed.
    pub(crate) fn refresh<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        // The heap is also that of a program that contains the clock, which knows
        // best when to clean it up.
        if self.side.container.is_none() {
            runtime.settings_open(self.is_open());
        }
        let Some(Place::Open(window)) = &self.place else {
            return;
        };
        let waiting = window.waiting();
        let system = runtime.platform_mut().system_appearance();
        let now = Shown {
            diagnostics: runtime.diagnostics(),
            taskbar: window_monitor().map_or_else(TaskbarReading::default, |monitor| {
                runtime.taskbar_reading(monitor, system)
            }),
            environment: self.side.environment(),
            checking: self.side.update_worker.is_some(),
            region: runtime.region_revision(),
            pages: match &mut self.side.container {
                Some(container) => container.pages(),
                None => Vec::new(),
            },
            guide: match &mut self.side.container {
                Some(container) => container.guide(),
                None => None,
            },
            clock_switch: match &mut self.side.container {
                Some(container) => container.clock_switch(),
                None => None,
            },
            clock_rows: match &mut self.side.container {
                Some(container) => container.clock_rows(),
                None => Vec::new(),
            },
        };
        if waiting || self.shown.as_ref() != Some(&now) {
            self.shown = Some(now);
            self.with_window(runtime, |window, host| window.runtime_changed(host));
            self.finish_call(runtime);
        }
    }

    /// The app is ending. Nothing is saved.
    pub(crate) fn shutdown(&mut self) {
        self.close_window();
        self.side.cancel_update();
    }

    // ---- update checks ------------------------------------------------------

    /// The check the user asked for.
    fn start_update<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        let context = runtime.update_context(self.side.read_access());
        let controller = holder(&mut self.place);
        if !self
            .side
            .updates
            .begin(&mut controller.session, context, false)
        {
            self.check_ended(runtime, Some(CHECK_FAILED_STATUS.into()));
            return;
        }
        if !self.start_worker() {
            self.finish_update(CheckResult::Failed(Failure::Network), runtime);
        }
    }

    fn start_worker(&mut self) -> bool {
        // SAFETY: numeric id of this UI thread; the worker posts only a wakeup.
        self.side.update_worker = Worker::start(unsafe { GetCurrentThreadId() }, WM_UPDATE_CHECKED);
        self.side.update_worker.is_some()
    }

    fn check_ended<P: Platform>(&mut self, runtime: &mut Runtime<P>, message: Option<String>) {
        self.with_window(runtime, |window, host| {
            window.update_check_ended(host, message);
        });
    }

    /// The one-shot fired; allow rearming if a distant deadline was clamped by USER.
    pub(crate) fn update_timer_fired(&mut self) {
        self.side.update_due = None;
    }

    /// Background update service, called by the host after lifecycle inputs. The
    /// preferences session owns background commits, also without a window.
    pub(crate) fn service_updates<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        // This runs after every message, and the facts below open a file and the
        // registry. With checks off there is nothing to decide; the open window shows
        // the facts, and one that opens reads them itself.
        if !self.is_open()
            && !self.controller().active().update_check_enabled()
            && self.side.update_worker.is_none()
            && self.side.update_due.is_none()
            && self.side.updates.is_idle()
        {
            self.side.update_automatic = false;
            return;
        }
        let context = runtime.update_context(self.side.read_access());
        let automatic = self.controller().active().update_check_enabled();
        self.side.update_automatic = automatic;
        let controller = holder(&mut self.place);
        self.side.updates.schedule(&controller.session, context);
        if self.side.updates.needs_cancel()
            && let Some(worker) = &self.side.update_worker
        {
            worker.cancel();
        }
        self.poll_update(runtime);
        let controller = holder(&mut self.place);
        if self.side.updates.is_due(context.monotonic) {
            if self
                .side
                .updates
                .begin(&mut controller.session, context, true)
            {
                if !self.start_worker() {
                    self.finish_update(CheckResult::Failed(Failure::Network), runtime);
                }
            } else {
                self.side.updates.defer();
            }
        }
        let controller = holder(&mut self.place);
        let due = self.side.updates.schedule(&controller.session, context);
        if self.side.update_due != due {
            runtime
                .platform_mut()
                .arm_update_timer(due.map(|d| d.saturating_sub(context.monotonic)));
            self.side.update_due = due;
        }
    }

    fn poll_update<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        let result =
            self.side
                .update_worker
                .as_ref()
                .and_then(|worker| match worker.results.try_recv() {
                    Ok(result) => Some(result),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        Some(CheckResult::Failed(Failure::Network))
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                });
        if let Some(result) = result {
            self.side.update_worker = None;
            self.finish_update(result, runtime);
        }
    }

    fn finish_update<P: Platform>(&mut self, result: CheckResult, runtime: &mut Runtime<P>) {
        let context = runtime.update_context(self.side.read_access());
        let controller = holder(&mut self.place);
        let eligible = self
            .side
            .updates
            .accepts_result(&controller.session, context);
        let (show, notify) = self
            .side
            .updates
            .complete(&mut controller.session, &result, context);
        if notify && let CheckResult::Available { version, url } = &result {
            runtime.platform_mut().notify_update(version, url);
        }
        if show || notify {
            // Only a fixed result/failure vocabulary reaches the bounded log.
            match &result {
                CheckResult::Failed(failure) => {
                    let kind = match failure {
                        Failure::Network => "network",
                        Failure::Timeout => "timeout",
                        Failure::BadResponse => "bad response",
                        Failure::Oversized => "oversized response",
                        Failure::RateLimited { .. } => "rate limited",
                        Failure::Cancelled => "cancelled",
                    };
                    logging::log(&format!("update check failed ({kind})"));
                }
                _ => logging::log(&format!("update check: {}", result.kind().label())),
            }
            self.side.release_url = Some(match &result {
                CheckResult::Available { url, .. } => url.clone(),
                _ => update_check::RELEASES_URL.into(),
            });
        }
        // Quiet automatic failures still contribute their bounded result kind.
        if show || notify || eligible {
            self.side.update_result = Some(result.kind());
        }
        // Without a message this only ends the progress text of a check that
        // became ineligible (cancelled, managed, policy).
        self.check_ended(runtime, show.then(|| result.message()));
    }

    // ---- an update of the app itself ----------------------------------------

    /// This start shows no window.
    pub(crate) fn quiet_start(&mut self) {
        self.controller().quiet_start();
    }

    /// Whether an update is announced.
    pub(crate) fn announces_update(&mut self) -> bool {
        self.side.container.is_none() && self.controller().announces_update()
    }

    /// Show the update's notification when the moment has come. Cheap once it has
    /// been shown, and for every start without one.
    pub(crate) fn service_update_notification<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        if !self.notification_waiting {
            return;
        }
        // Seen meanwhile, from the menu or Settings.
        if !self.controller().notifies_update() {
            self.notification_waiting = false;
        } else if runtime.update_notification_due() {
            if update_policy::disables_whats_new_notification() {
                self.notification_waiting = false;
            } else if runtime.platform_mut().show_update_notification() {
                self.notification_waiting = false;
                self.controller().update_notified();
            } else {
                self.notification_refused = self.notification_refused.saturating_add(1);
                self.notification_waiting = self.notification_refused < 20;
            }
        }
    }

    /// Open the page of changes in the default browser, from the menu or the
    /// notification. No request is made by this app. Opened counts as seen; a
    /// failure keeps the announcement and is told in Settings.
    pub(crate) fn open_release_notes<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        // A fixed HTTPS address; the shell call runs outside window callbacks.
        let opened = open_in_windows(&Open::ReleaseNotes);
        if opened {
            self.controller().release_notes_seen();
            let announced = self.controller().announces_update();
            runtime.platform_mut().set_update_announced(announced);
        } else {
            logging::log("the What's new page could not be opened");
            // From the menu there may be no window to say so in.
            self.show_or_focus(runtime);
        }
        self.with_window(runtime, |window, host| {
            window.release_notes_opened(host, opened);
        });
        self.finish_call(runtime);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{preferences_store::MemoryPreferencesStore, runtime};
    use clock_core::Monitors;
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::{Mutex, MutexGuard, PoisonError},
    };

    /// Hold this while a test has a real window: Windows knows the window's classes by
    /// name for the whole process, so a second thread cannot open one.
    fn one_window() -> MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        ONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Asked {
        Pages,
        Closed,
    }
    #[derive(Default)]
    struct Desk {
        asked: Rc<RefCell<Vec<Asked>>>,
        fails: bool,
    }
    impl Container for Desk {
        fn name(&self) -> String {
            "Desk".into()
        }
        fn version(&self) -> String {
            "7.8.9".into()
        }
        fn problem_url(&self) -> String {
            String::new()
        }
        fn startup_value(&self) -> String {
            "Desk".into()
        }
        fn pages(&mut self) -> Vec<ContainerPage> {
            self.asked.borrow_mut().push(Asked::Pages);
            assert!(!self.fails, "for the test");
            Vec::new()
        }
        fn clock_switch(&mut self) -> Option<Row> {
            None
        }
        fn changed(&mut self, _change: crate::container::Change) {}
        fn settings_closed(&mut self) {
            self.asked.borrow_mut().push(Asked::Closed);
            assert!(!self.fails, "for the test");
        }
    }

    /// With real windows, however one goes away.
    #[test]
    fn the_program_hears_once_that_each_window_has_closed() {
        let _one = one_window();
        let asked = Rc::new(RefCell::new(Vec::new()));
        let settings = |fails| {
            let session = PreferenceSession::open(MemoryPreferencesStore::default());
            let asked = asked.clone();
            Settings::new(session, Some(Box::new(Desk { asked, fails })))
        };
        // In turn, without how often the pages were asked for.
        let heard = || {
            let mut asked = asked.take();
            asked.dedup_by(|a, b| (*a, *b) == (Asked::Pages, Asked::Pages));
            asked
        };
        let mut runtime = runtime::tests::runtime(Monitors::All);

        let mut works = settings(false);
        works.shutdown();
        assert_eq!(heard(), []);
        works.show_or_focus(&mut runtime);
        works.service(&mut runtime);
        works.refresh(&mut runtime);
        assert!(works.is_open());
        assert_eq!(heard(), [Asked::Pages]);
        works.open_instead(&mut runtime, Page::Support);
        assert!(works.is_open());
        assert_eq!(heard(), [Asked::Closed, Asked::Pages]);
        works.shutdown();
        works.refresh(&mut runtime);
        works.shutdown();
        assert_eq!(heard(), [Asked::Closed]);

        // A program that fails takes nothing else down with it.
        let mut fails = settings(true);
        fails.show_or_focus(&mut runtime);
        assert!(!fails.is_open());
        assert_eq!(heard(), [Asked::Pages, Asked::Closed]);
    }

    /// With a real window.
    #[test]
    fn only_a_window_that_is_up_waits_for_a_frame() {
        use crate::settings_window::WAITS;
        let _one = one_window();
        let store = MemoryPreferencesStore::default();
        let mut settings = Settings::new(PreferenceSession::open(store), None);
        let mut runtime = runtime::tests::runtime(Monitors::All);
        settings.show_or_focus(&mut runtime);
        assert!(settings.is_open());
        assert_eq!(WAITS.take(), [true], "once, after it was shown");

        // The preview goes with its page, and comes back in the window that is up.
        for (page, waits) in [(Page::Support, vec![]), (Page::Clock, vec![true])] {
            settings.with_window(&mut runtime, |window, host| {
                window.show_page(host, page, None);
            });
            assert_eq!(WAITS.take(), waits, "{page:?}");
        }
        settings.shutdown();
    }

    /// With a real window: turns of the wheel that are waiting share a frame, that frame
    /// always comes, and other input never meets an older picture.
    #[test]
    fn waiting_turns_of_the_wheel_share_a_frame() {
        use crate::{
            settings_window::{FRAMES, main_window, scrolled},
            ui::native::LONGEST_WAIT,
        };
        let _one = one_window();
        let store = MemoryPreferencesStore::default();
        let mut settings = Settings::new(PreferenceSession::open(store), None);
        let mut runtime = runtime::tests::runtime(Monitors::All);
        settings.show_or_focus(&mut runtime);
        let hwnd = main_window();
        let post = |message: i32, wp: WPARAM| {
            // SAFETY: a message to our own window.
            unsafe { PostMessageW(Some(hwnd), message as u32, wp, 0) }
                .ok()
                .unwrap();
        };
        let turn = |delta: i16| post(WM_MOUSEWHEEL, (delta as u16 as usize) << 16);
        let next = || {
            let mut message = MSG::default();
            // SAFETY: takes a message of this thread.
            unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE as u32) }
                .as_bool()
                .then_some(message)
        };
        let dispatch = |message: &MSG| {
            // SAFETY: as every message loop does.
            unsafe { DispatchMessageW(message) };
        };
        // As the loops of the clock and of a program that contains it.
        let run = |settings: &mut Settings<_>, runtime: &mut _| {
            while let Some(message) = next() {
                if !settings.handle_message(runtime, &message) {
                    dispatch(&message);
                }
                settings.service(runtime);
            }
        };
        let current = || {
            let (wanted, drawn) = scrolled();
            wanted == drawn
        };
        run(&mut settings, &mut runtime);
        FRAMES.set(0);

        turn(-120);
        run(&mut settings, &mut runtime);
        assert!(scrolled().0.page > 0 && current());
        // Windows may ask for another where the preview was.
        assert!((1..=3).contains(&FRAMES.take()), "one notch");
        for _ in 0..100 {
            turn(-120);
        }
        run(&mut settings, &mut runtime);
        let end = scrolled().0.page;
        assert!(current() && FRAMES.take() < 20, "100 waiting turns");
        for _ in 0..10 {
            turn(-120);
        }
        run(&mut settings, &mut runtime);
        assert_eq!((scrolled().0.page, FRAMES.take()), (end, 0), "at the end");

        // Taken, but not drawn yet.
        let wheel = |settings: &mut Settings<_>, runtime: &mut _, delta| {
            run(settings, runtime);
            turn(delta);
            assert!(settings.handle_message(runtime, &next().unwrap()));
            assert!(!current());
        };
        // A loop that does not call us, as while a message box is open.
        wheel(&mut settings, &mut runtime, 120);
        while let Some(message) = next() {
            dispatch(&message);
        }
        assert!(current());
        // More keeps coming, so Windows does not ask.
        wheel(&mut settings, &mut runtime, 120);
        std::thread::sleep(LONGEST_WAIT);
        settings.service(&mut runtime);
        assert!(current());
        // Other input, of which none scrolls. A press is queued by the window procedure.
        FRAMES.set(0);
        for (message, wp) in [(WM_KEYDOWN, VK_SHIFT), (WM_LBUTTONDOWN, 0), (WM_SIZE, 0)] {
            wheel(&mut settings, &mut runtime, 120);
            post(message, wp as WPARAM);
            let message = next().unwrap();
            if !settings.handle_message(&mut runtime, &message) {
                dispatch(&message);
            }
            settings.service(&mut runtime);
            assert!(current(), "{:#x}", message.message);
        }
        assert!(FRAMES.take() >= 3);
        // Nothing is left to be drawn again.
        run(&mut settings, &mut runtime);
        FRAMES.set(0);
        run(&mut settings, &mut runtime);
        assert_eq!(FRAMES.take(), 0);

        // Another page starts at its top, and closing does not wait for a frame.
        wheel(&mut settings, &mut runtime, 120);
        settings.with_window(&mut runtime, |window, host| {
            window.show_page(host, Page::Support, None);
        });
        assert_eq!(scrolled().0.page, 0);
        assert!(current());
        wheel(&mut settings, &mut runtime, -120);
        post(WM_CLOSE, 0);
        run(&mut settings, &mut runtime);
        assert!(!settings.is_open());
    }

    /// With real windows. The heap is also that of a program that contains the clock.
    #[test]
    fn a_closed_window_gives_free_memory_back_only_without_another_program() {
        use crate::events::RECOVERY_POLL;
        let _one = one_window();
        let minute = Duration::from_secs(60);
        let releases = |container: Option<Box<dyn Container>>| {
            let session = PreferenceSession::open(MemoryPreferencesStore::default());
            let mut settings = Settings::new(session, container);
            let mut runtime = runtime::tests::runtime(Monitors::All);
            settings.show_or_focus(&mut runtime);
            settings.refresh(&mut runtime);
            // Another page in a new window, as with the guide.
            settings.open_instead(&mut runtime, Page::Support);
            settings.refresh(&mut runtime);
            assert!(settings.is_open());
            let while_open = runtime::tests::releases(&mut runtime, minute, RECOVERY_POLL);
            assert_eq!(while_open, 0);
            settings.shutdown();
            settings.refresh(&mut runtime);
            runtime::tests::releases(&mut runtime, minute, RECOVERY_POLL)
        };
        assert_eq!(releases(None), 1);
        assert_eq!(releases(Some(Box::new(Desk::default()))), 0);
    }

    #[test]
    fn only_the_program_on_its_own_reads_the_facts_to_decide_about_checks() {
        let real = (managed::detect(), update_policy::disables_update_checks());
        // The opposite of what a read finds, so that a read shows.
        let side = |container| Side {
            container,
            managed: !real.0,
            update_policy: !real.1,
            ..Side::default()
        };
        let mut alone = side(None);
        assert_eq!(alone.read_access(), UpdateAccess::new(real.0, real.1));
        assert_eq!((alone.managed, alone.update_policy), real);

        let mut inside = side(Some(Box::new(Desk::default())));
        assert_eq!(inside.read_access(), UpdateAccess::Contained);
        assert_eq!((inside.managed, inside.update_policy), (!real.0, !real.1));
        // The host can report the policy, but only the standalone clock is managed.
        inside.read_facts();
        let facts = inside.environment();
        assert_eq!((facts.managed, facts.update_policy), (false, real.1));
        assert_eq!(facts.update_access(), UpdateAccess::Contained);
    }

    /// Settings of the program on its own, with the facts the other way round, so that a
    /// read shows. Without a window.
    fn with_unread_facts() -> (Settings<MemoryPreferencesStore>, (bool, bool)) {
        let real = (managed::detect(), update_policy::disables_update_checks());
        let session = PreferenceSession::open(MemoryPreferencesStore::default());
        let mut settings = Settings::new(session, None);
        (settings.side.managed, settings.side.update_policy) = (!real.0, !real.1);
        (settings, real)
    }
    fn facts(settings: &Settings<MemoryPreferencesStore>) -> (bool, bool) {
        (settings.side.managed, settings.side.update_policy)
    }
    fn turn_checks(settings: &mut Settings<MemoryPreferencesStore>, on: bool) {
        let session = &mut settings.controller().session;
        let mut draft = session.active().draft();
        draft.update_check_enabled = on;
        session.apply(draft).unwrap();
    }

    #[test]
    fn the_facts_about_checks_are_read_after_a_message_only_with_checks_on() {
        let (mut settings, real) = with_unread_facts();
        let mut runtime = runtime::tests::runtime(Monitors::All);
        settings.service_updates(&mut runtime);
        assert_eq!(facts(&settings), (!real.0, !real.1), "off by default");

        turn_checks(&mut settings, true);
        settings.service_updates(&mut runtime);
        assert_eq!(facts(&settings), real);
        assert!(settings.side.update_automatic);
        let planned = settings.side.update_due;
        assert_eq!(planned.is_some(), real == (false, false));

        // Off again: the wakeup goes first, also when it fires at that very moment.
        for fired in [false, true] {
            turn_checks(&mut settings, true);
            settings.service_updates(&mut runtime);
            assert_eq!(settings.side.update_due, planned);
            turn_checks(&mut settings, false);
            if fired {
                settings.update_timer_fired();
            }
            settings.service_updates(&mut runtime);
            assert_eq!(settings.side.update_due, None);
            assert!(settings.side.updates.is_idle());
            assert!(!settings.side.update_automatic);
        }
        (settings.side.managed, settings.side.update_policy) = (!real.0, !real.1);
        settings.service_updates(&mut runtime);
        assert_eq!(facts(&settings), (!real.0, !real.1), "off again");
    }

    #[test]
    fn a_running_check_ends_also_with_checks_off() {
        let (mut settings, _) = with_unread_facts();
        let mut runtime = runtime::tests::runtime(Monitors::All);
        let context = runtime.update_context(UpdateAccess::Available);
        let session = &mut settings.controller().session;
        let mut updates = UpdateRuntime::default();
        assert!(updates.begin(session, context, false));
        let (worker, result) = Worker::scripted();
        settings.side.updates = updates;
        settings.side.update_worker = Some(worker);
        settings.service_updates(&mut runtime);
        assert!(settings.side.update_worker.is_some());

        result.send(CheckResult::UpToDate).unwrap();
        settings.service_updates(&mut runtime);
        assert!(settings.side.update_worker.is_none());
        assert!(settings.side.updates.is_idle());
    }

    /// With a real window.
    #[test]
    fn a_window_that_opens_has_the_facts_about_checks_at_once() {
        let _one = one_window();
        let (mut settings, real) = with_unread_facts();
        let mut runtime = runtime::tests::runtime(Monitors::All);
        settings.service_updates(&mut runtime);
        assert_eq!(facts(&settings), (!real.0, !real.1));
        settings.show_or_focus(&mut runtime);
        assert!(settings.is_open());
        assert_eq!(facts(&settings), real);

        // While it is open they are read after every message, also with checks off.
        (settings.side.managed, settings.side.update_policy) = (!real.0, !real.1);
        settings.service_updates(&mut runtime);
        assert_eq!(facts(&settings), real);
        settings.shutdown();
    }

    /// With real windows. The dates of a long format are over a megabyte.
    #[test]
    fn the_dates_of_a_draft_go_with_the_window() {
        use runtime::tests::a_draft_is_sampled;
        let _one = one_window();
        let store = MemoryPreferencesStore::default();
        let mut settings = Settings::new(PreferenceSession::open(store), None);
        let mut runtime = runtime::tests::runtime(Monitors::All);
        assert!(a_draft_is_sampled(&mut runtime));
        settings.show_or_focus(&mut runtime);
        a_draft_is_sampled(&mut runtime);
        settings.service(&mut runtime);
        assert!(settings.is_open());
        assert!(!a_draft_is_sampled(&mut runtime), "kept while it is open");

        settings.open_instead(&mut runtime, Page::Support);
        assert!(settings.is_open());
        assert!(a_draft_is_sampled(&mut runtime), "another window");

        settings.with_window(&mut runtime, |_, _| panic!("for the test"));
        settings.service(&mut runtime);
        assert!(!settings.is_open());
        assert!(a_draft_is_sampled(&mut runtime), "closed by an error");
    }
}
