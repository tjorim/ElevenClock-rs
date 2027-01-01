//! Windows platform layer and the single UI message loop.
//!
//! Everything native lives on one thread: the hidden host window, the overlay
//! windows, Direct2D, timers, WinEvent hooks, session notifications and the
//! Settings window. The only other thread is the bounded discovery worker, which
//! owns helper *processes* and communicates by value.
//!
//! Window procedures and hook callbacks only record a flag or queue a `Signal`
//! (`events::enqueue`); the loop turns them into `Runtime` inputs after the
//! message returns, so callbacks stay short and cannot re-enter runtime state.
use super::{
    ClockSlot, Input, Layer, Observation, OverlayLayout, OverlayPlacement, PaintContext,
    PaintResult, Placed, Platform, PopupLook, Reason, Runtime, ShellIdentity, UserAction,
    content_layout,
    overlay_window::{Overlay, OverlayClass, REPAINT_EPOCH, Strip},
    shell::{covers_monitor, is_click_through, is_docked},
    tooltip,
};
use crate::bindings::*;
use crate::{
    PlatformError,
    calendar::{
        CalendarPopup, CloseCause,
        themes::{self, CalendarStyle, OpeningTheme},
    },
    clock_time,
    container::Container,
    date_names,
    events::{self, AppBar, Notifications, ShellEvent, Signal, WM_WAKE, is_full_screen_notice},
    instance::{
        HOST_CLASS, InstanceGuard, LaunchMode, WM_SHOW_CALENDAR, WM_SHOW_CLOCK,
        WM_SHOW_CLOCK_SETTINGS, WM_SHOW_GUIDE, WM_SHOW_SETTINGS,
    },
    interaction::{
        self, CalendarOutcome, Interaction, MenuCommand, ScreenPoint, WM_INTERACTION, click_help,
    },
    logging,
    matching::{self, SampleRegion, TaskbarSample},
    preferences_store::{PreferenceSession, PreferencesStore},
    render::{Fit, PaintOutcome, PaintRequest, PixelSize, RenderError, Renderer, WorstCase},
    sampler,
    settings_app::Settings,
    taskbar::{
        probe::{current_shell, physical_rect, taskbar_handles},
        worker::{DEADLINE, DiscoveryWorker, TEARDOWN_LIMIT, same_executable},
    },
    theme::{self, SystemAppearance, TaskbarColors},
    time_zone,
    tray::{Tray, WM_TRAYICON, interaction_for_message},
    ui_guard, whats_new,
};
use clock_core::{
    ClickAction, ClockText, CompiledFormat, Names, PhysicalRect, ShellGeneration, TaskbarKey,
    TaskbarSnapshot, TextStyle, ValidatedPreferences,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use time::OffsetDateTime;
use windows_core::{HSTRING, PCWSTR, PWSTR, w};

const WM_DISCOVERY: u32 = WM_APP as u32 + 3;
const TIMER_CLOCK: usize = 1;
const TIMER_POLL: usize = 2;
const TIMER_UPDATE: usize = 3;

thread_local! {
    static BALLOON_CLICK: Cell<bool> = const { Cell::new(false) };
    static UPDATE_TIMER: Cell<bool> = const { Cell::new(false) };
    static CLOCK_TIMER: Cell<bool> = const { Cell::new(false) };
    static POLL_TIMER: Cell<bool> = const { Cell::new(false) };
    static DISCOVERY_READY: Cell<bool> = const { Cell::new(false) };
    static SHOW_SETTINGS: Cell<bool> = const { Cell::new(false) };
    static SHOW_CLOCK_SETTINGS: Cell<bool> = const { Cell::new(false) };
    /// The container's page to show, and the text row on it.
    static SHOW_PAGE: Cell<Option<(u8, Option<u16>)>> = const { Cell::new(None) };
    /// The guide of the container.
    static SHOW_GUIDE: Cell<bool> = const { Cell::new(false) };
    static SHOW_CALENDAR: Cell<bool> = const { Cell::new(false) };
    static SHOW_RELEASE_NOTES: Cell<bool> = const { Cell::new(false) };
    /// What the program that contains the clock last asked for.
    static SHOW_CLOCK: Cell<Option<bool>> = const { Cell::new(None) };
    static EXIT: Cell<bool> = const { Cell::new(false) };
    static RESTART: Cell<bool> = const { Cell::new(false) };
    /// Timers `SetTimer` refused, with the delay they were meant to have. They are
    /// tried again after the next message so a transient failure cannot freeze the
    /// clock or stop recovery polling.
    static UNARMED: RefCell<HashMap<usize, Duration>> = RefCell::new(HashMap::new());
}

/// Ask the loop to quit (Settings "Exit", `WM_CLOSE` on the host; the clock/tray
/// menu's Exit goes through the runtime and ends the same way).
/// Quitting removes every overlay; the native clock was never modified.
pub(crate) fn request_exit() {
    EXIT.set(true);
}

/// Ask the loop to quit and launch a fresh copy of the executable (Settings →
/// Support "Restart ElevenClock-rs" when discovery was disabled for the session).
pub(crate) fn request_restart() {
    RESTART.set(true);
    EXIT.set(true);
}

/// What the caller should do after [`run`] finishes tearing down the session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExitAction {
    Stop,
    /// The clock is off and Settings has closed ([`RunOptions::clock`]).
    Idle,
    Restart,
}

fn render_error(error: RenderError) -> windows_core::Error {
    let code = match error {
        RenderError::Native { code, .. } => code,
        _ => 0x80004005u32 as i32,
    };
    windows_core::Error::new(windows_core::HRESULT(code), error.to_string())
}

fn is_taskbar_class(hwnd: HWND) -> bool {
    let mut class = [0u16; 32];
    // SAFETY: writable buffer of the advertised length; stale handles yield zero.
    let length = unsafe { GetClassNameW(hwnd, PWSTR(class.as_mut_ptr()), class.len() as i32) }
        .max(0) as usize;
    let text = String::from_utf16_lossy(&class[..length]);
    text == "Shell_TrayWnd" || text == "Shell_SecondaryTrayWnd"
}
fn window_rect(hwnd: HWND) -> Option<PhysicalRect> {
    let mut rect = RECT::default();
    // SAFETY: live output buffer; a stale handle fails closed.
    if !unsafe { GetWindowRect(hwnd, &mut rect) }.as_bool() {
        return None;
    }
    physical_rect(rect)
}

/// The taskbar's legacy notification-area child, relative to the taskbar so an
/// auto-hide slide is not a change. One window lookup: no UI Automation.
fn tray_rect(taskbar: HWND, taskbar_rect: PhysicalRect) -> Option<PhysicalRect> {
    // SAFETY: read-only lookup of a direct child of a possibly stale window.
    let tray = unsafe { FindWindowExW(Some(taskbar), None, w!("TrayNotifyWnd"), None) }.valid()?;
    let rect = window_rect(tray)?;
    PhysicalRect::new(
        rect.left() - taskbar_rect.left(),
        rect.top() - taskbar_rect.top(),
        rect.width(),
        rect.height(),
    )
    .ok()
}

/// What is in front: its rectangle, and whether it is exempt from full-screen
/// detection (the desktop, the shell, or a click-through overlay).
fn foreground() -> (Option<PhysicalRect>, bool) {
    // SAFETY: simple queries on a handle that may vanish at any time.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return (None, false);
    }
    let mut class = [0u16; 64];
    let length = unsafe { GetClassNameW(hwnd, PWSTR(class.as_mut_ptr()), class.len() as i32) }
        .max(0) as usize;
    let class = String::from_utf16_lossy(&class[..length]);
    let shell = matches!(
        class.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    );
    // SAFETY: style query on a possibly stale handle; failure reads as zero.
    let extended = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    (window_rect(hwnd), shell || is_click_through(extended))
}

#[derive(Clone, Copy)]
struct TaskbarInfo {
    dpi: u32,
    clock_rect: Option<PhysicalRect>,
    show_desktop: Option<PhysicalRect>,
    monitor_rect: PhysicalRect,
}
struct PaintState {
    preferences: ValidatedPreferences,
    worst_case: WorstCase,
    appearance: SystemAppearance,
}

pub struct NativePlatform {
    host: HWND,
    started: Instant,
    // Overlays first: windows are destroyed before the class guard unregisters.
    overlays: HashMap<TaskbarKey, OverlayGroup>,
    info: HashMap<TaskbarKey, TaskbarInfo>,
    /// Which taskbars were docked when last looked at.
    docked: HashMap<TaskbarKey, bool>,
    notifications: Option<Notifications>,
    app_bar: Option<AppBar>,
    tray: Option<Tray>,
    /// The clock is part of another program.
    contained: bool,
    clock_click: Option<ClockClickOverride>,
    normal_click_help: &'static str,
    current_click_help: &'static str,
    worker: DiscoveryWorker,
    renderer: Renderer,
    _class: OverlayClass,
    shell: Option<ShellIdentity>,
    paint_state: Option<PaintState>,
    repaint_epoch: u64,
    overlay_failures: Vec<(TaskbarKey, Reason)>,
    /// Where each overlay was last put, for its layout and the sample regions.
    placements: HashMap<TaskbarKey, OverlayPlacement>,
    /// The calendar pop-up, only while it is open.
    popup: Option<CalendarPopup>,
    /// The menu offers the changes of an update.
    update_announced: bool,
    /// Reading Windows' names failed once, which the log already says.
    date_names_failed: bool,
    /// The rules of the clock's second zone, while something shows it.
    second_zone: Option<time_zone::native::Rules>,
    /// The zone Settings last asked about, with its rules if the PC has it.
    settings_zone: Option<(String, Option<time_zone::native::Rules>)>,
    /// The open pop-up's theme, so that its file is read once.
    popup_theme: OpeningTheme,
}

/// The visible clock, the one at the other end of the taskbar, and the
/// Windows-clock cover when no clock is in the Windows clock's place.
struct OverlayGroup {
    clock: Overlay,
    second: Option<Overlay>,
    cover: Option<Overlay>,
    /// What the windows were last painted with, for repaints.
    colors: Option<TaskbarColors>,
}
impl OverlayGroup {
    fn windows(&self) -> impl Iterator<Item = &Overlay> {
        std::iter::once(&self.clock)
            .chain(&self.second)
            .chain(&self.cover)
    }
    fn windows_mut(&mut self) -> impl Iterator<Item = &mut Overlay> {
        std::iter::once(&mut self.clock)
            .chain(&mut self.second)
            .chain(&mut self.cover)
    }
    /// The visible clocks, each with whether it is the second one.
    fn clocks_mut(&mut self) -> impl Iterator<Item = (bool, &mut Overlay)> {
        std::iter::once((false, &mut self.clock))
            .chain(self.second.iter_mut().map(|second| (true, second)))
    }
}

fn strip(placed: Placed, vertical: bool) -> Option<Strip> {
    placed.1.map(|(from, to)| Strip { from, to, vertical })
}

/// Create the hidden windows of one placement.
fn create_group(
    renderer: &Renderer,
    taskbar: HWND,
    placed: OverlayPlacement,
) -> windows_core::Result<OverlayGroup> {
    let pinned = placed.layer == Layer::Desktop;
    let clock = |at: Placed| {
        let strip = strip(at, placed.vertical);
        Overlay::create(renderer, taskbar, at.0, strip, pinned)
    };
    Ok(OverlayGroup {
        clock: clock(placed.clock)?,
        second: placed.second.map(clock).transpose()?,
        cover: placed
            .native_cover
            .map(|at| Overlay::create_cover(renderer, taskbar, at.0, strip(at, placed.vertical)))
            .transpose()?,
        colors: None,
    })
}

impl NativePlatform {
    fn taskbar_window(&self, key: TaskbarKey) -> Option<HWND> {
        let hwnd = self.worker.handle_for(key)? as usize as *mut _;
        // The handle came from another process' report: revalidate that it is
        // still a taskbar owned by the current shell before every use.
        let mut pid = 0;
        // SAFETY: read-only queries on a possibly stale handle.
        let valid = unsafe {
            IsWindow(Some(hwnd)).as_bool() && {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                true
            }
        };
        (valid && is_taskbar_class(hwnd) && self.shell.is_some_and(|s| s.pid == pid))
            .then_some(hwnd)
    }

    /// Before a menu or calendar opens, however it was asked for.
    fn dismiss_tooltips(&self) {
        self.overlays
            .values()
            .flat_map(OverlayGroup::windows)
            .for_each(Overlay::dismiss_tooltip);
    }

    /// The overlay a click or UIA Invoke named, if it still exists. Window ids are
    /// compared by value: a destroyed overlay's id simply matches nothing.
    fn key_for_window(&self, window: u64) -> Option<(TaskbarKey, ClockSlot)> {
        self.overlays.iter().find_map(|(key, group)| {
            [
                (ClockSlot::Clock, Some(&group.clock)),
                (ClockSlot::Second, group.second.as_ref()),
                (ClockSlot::Cover, group.cover.as_ref()),
            ]
            .into_iter()
            .find_map(|(slot, overlay)| (overlay?.window_id() == window).then_some((*key, slot)))
        })
    }

    /// Act on what the pop-up's window procedure queued. Returns why it closed,
    /// for the runtime to release it.
    fn service_popup(&mut self) -> Option<CloseCause> {
        match self.popup.as_mut()?.service(&self.renderer) {
            Ok(cause) => cause,
            Err(error) => {
                logging::log(&format!("calendar pop-up could not draw: {error}"));
                Some(CloseCause::Requested)
            }
        }
    }

    fn popup_style(&mut self, look: &PopupLook) -> CalendarStyle {
        self.popup_theme.style(
            &look.calendar_theme,
            look.appearance,
            |name| {
                let folder = themes::folder()
                    .map_err(|error| themes::ThemeError::Unreadable(error.kind()))?;
                themes::load(&folder, name)
            },
            logging::log,
        )
    }

    fn remember(&mut self, context: &PaintContext<'_>) {
        let unchanged = self.paint_state.as_ref().is_some_and(|s| {
            s.preferences == *context.preferences
                && s.appearance == context.appearance
                && s.worst_case.fingerprint() == context.worst_case.fingerprint()
        });
        if !unchanged {
            self.paint_state = Some(PaintState {
                preferences: context.preferences.clone(),
                worst_case: context.worst_case.clone(),
                appearance: context.appearance,
            });
        }
    }

    /// Pixels were invalidated by Windows (uncovered, DPI or display change):
    /// redraw every shown overlay from its last text, with no reducer involvement.
    fn repaint_invalidated(&mut self) {
        let epoch = REPAINT_EPOCH.load(Ordering::Relaxed);
        if epoch == self.repaint_epoch {
            return;
        }
        self.repaint_epoch = epoch;
        self.redraw_shown(false);
    }

    /// Redraw shown overlays from their last text, with no reducer involvement.
    /// An overlay minimized from outside is restored hidden, repainted and only
    /// then shown again; minimizing also invalidates it, so this runs first.
    /// With `minimized_only`, the others are left alone.
    fn redraw_shown(&mut self, minimized_only: bool) {
        let Some(state) = &self.paint_state else {
            return;
        };
        let keys: Vec<_> = self.overlays.keys().copied().collect();
        for key in keys {
            let layouts = [self.layout(key, false), self.layout(key, true)];
            let vertical = self.placements.get(&key).is_some_and(|p| p.vertical);
            let Some(dpi) = self.info.get(&key).map(|info| info.dpi) else {
                continue;
            };
            let Some(group) = self.overlays.get_mut(&key) else {
                continue;
            };
            let Some(text) = group.clock.last_text.clone() else {
                continue;
            };
            let minimized = group
                .windows()
                .any(|overlay| overlay.is_shown() && overlay.is_minimized());
            if !group.clock.is_shown() || (minimized_only && !minimized) {
                continue;
            }
            let colors = group.colors;
            let (palette, edge) = theme::taskbar_palette(state.appearance, colors);
            let mut restored = false;
            let mut failure = None;
            for overlay in group.windows_mut() {
                match overlay.restore_if_minimized() {
                    Ok(did) => restored |= did,
                    Err(error) => {
                        failure = Some(Reason::RenderFailed(format!("restore: {error}")));
                        break;
                    }
                }
            }
            if failure.is_none()
                && let Some(cover) = &mut group.cover
            {
                cover.surface.mark_dirty();
                if let Err(error) = cover.fill(&self.renderer, palette, edge.filter(|_| !vertical))
                {
                    failure = Some(Reason::RenderFailed(error.to_string()));
                }
            }
            if failure.is_none() {
                for (second, overlay) in group.clocks_mut() {
                    overlay.surface.mark_dirty();
                    let request = paint_request(
                        &text,
                        &state.worst_case,
                        &state.preferences,
                        state.appearance,
                        dpi,
                        layouts[usize::from(second)],
                        colors,
                    );
                    failure = match overlay.paint(&self.renderer, &request) {
                        Ok(PaintOutcome::Painted | PaintOutcome::Unchanged) => None,
                        Ok(PaintOutcome::Overflow(overflow)) => Some(Reason::Overflow(overflow)),
                        Err(error) => Some(Reason::RenderFailed(error.to_string())),
                    };
                    if failure.is_some() {
                        break;
                    }
                }
            }
            if failure.is_none() && (restored || !group_shown(group)) {
                failure = show_group(group)
                    .err()
                    .map(|error| Reason::RenderFailed(format!("placement: {error}")));
            }
            if let Some(reason) = failure {
                hide_group(group);
                self.overlay_failures.push((key, reason));
            }
        }
    }
}

/// Bottom to top: the cover, the clock, the second clock. Pinned clocks sit on
/// the desktop, apart from a cover on the taskbar.
fn show_group(group: &mut OverlayGroup) -> windows_core::Result<()> {
    if let Some(cover) = &mut group.cover {
        cover.show_anchored()?;
    }
    if group.clock.is_pinned() {
        group.clock.show_anchored()?;
        if let Some(second) = &mut group.second {
            second.show_anchored()?;
        }
        return Ok(());
    }
    match &group.cover {
        Some(cover) => group.clock.show_above(cover.hwnd())?,
        None => group.clock.show_anchored()?,
    }
    if let Some(second) = &mut group.second {
        second.show_above(group.clock.hwnd())?;
    }
    Ok(())
}

fn hide_group(group: &mut OverlayGroup) {
    group.windows_mut().for_each(Overlay::hide);
}

fn group_shown(group: &OverlayGroup) -> bool {
    group.windows().all(Overlay::is_shown)
}

fn group_anchored(group: &OverlayGroup) -> bool {
    if group
        .cover
        .as_ref()
        .is_some_and(|cover| !cover.is_anchored())
    {
        return false;
    }
    if group.clock.is_pinned() {
        return group.clock.is_anchored() && group.second.as_ref().is_none_or(Overlay::is_anchored);
    }
    // The second clock sits between the clock and whatever was above it.
    let below = group.cover.as_ref().map(Overlay::hwnd);
    let clock = match below {
        Some(cover) => group.clock.is_immediately_above(cover),
        None => group.clock.is_anchored(),
    };
    clock
        && group
            .second
            .as_ref()
            .is_none_or(|second| second.is_immediately_above(group.clock.hwnd()))
}

fn paint_request<'a>(
    text: &'a ClockText,
    worst_case: &'a WorstCase,
    preferences: &ValidatedPreferences,
    appearance: SystemAppearance,
    dpi: u32,
    layout: OverlayLayout,
    colors: Option<TaskbarColors>,
) -> PaintRequest<'a> {
    let (palette, edge) = theme::clock_palette(
        appearance,
        colors,
        preferences.background_color().map(Into::into),
    );
    // The sampled line is the top of a horizontal taskbar.
    let edge = edge.filter(|_| !layout.off_taskbar && !layout.vertical);
    PaintRequest {
        text,
        worst_case,
        dpi,
        font_pt: preferences.font_size_pt(),
        style: preferences.text_style(),
        font_color: preferences.font_color(),
        palette,
        edge,
        text_area: layout.text_area,
        divider: layout.divider,
        vertical: layout.vertical,
    }
}

impl NativePlatform {
    fn layout(&self, key: TaskbarKey, second: bool) -> OverlayLayout {
        let clock = self.info.get(&key).and_then(|info| info.clock_rect);
        match (clock, self.placements.get(&key)) {
            (Some(clock), Some(placed)) => content_layout(clock, placed, second),
            _ => OverlayLayout::default(),
        }
    }

    /// The first usable read of a free piece of this taskbar beside our windows.
    fn sample_free_pieces(&self, key: TaskbarKey) -> Option<TaskbarSample> {
        let taskbar = self.taskbar_window(key)?;
        let rect = window_rect(taskbar)?;
        let info = self.info.get(&key)?;
        let placed = self.placements.get(&key)?;
        let windows: Vec<_> = [Some(placed.clock), placed.second, placed.native_cover]
            .into_iter()
            .flatten()
            .map(|window| window.0)
            .collect();
        matching::free_regions(
            rect,
            info.monitor_rect,
            &windows,
            info.clock_rect,
            info.show_desktop,
            info.dpi,
        )
        .into_iter()
        .find_map(|region| read_region(taskbar, region, matching::FREE_SHARE))
    }

    /// Hide this taskbar's windows for a moment and read the Windows clock's own
    /// place, when no free piece could be read. Only for a first read and after an
    /// announced change, never for the regular check.
    fn sample_covered(&mut self, key: TaskbarKey) -> Option<TaskbarSample> {
        let taskbar = self.taskbar_window(key)?;
        let placed = self.placements.get(&key).copied()?;
        let clock = self.info.get(&key).and_then(|info| info.clock_rect);
        // A clock off the taskbar would read whatever is behind it; the Windows
        // clock's own place is always taskbar.
        let rect = match (clock, placed.native_cover) {
            (Some(clock), _) if placed.layer != Layer::Taskbar => clock,
            (Some(clock), Some(cover)) if cover.0.left() <= clock.left() => cover.0,
            _ => placed.clock.0,
        };
        let region = SampleRegion {
            rect,
            skip_rows: 0,
            edge: !placed.vertical
                && window_rect(taskbar).is_some_and(|bar| bar.top() == rect.top()),
        };
        let group = self.overlays.get_mut(&key)?;
        let shown = group_shown(group);
        if shown {
            hide_group(group);
            std::thread::sleep(Duration::from_millis(24));
        }
        let sample = read_region(taskbar, region, matching::COVERED_SHARE);
        if shown
            && let Some(group) = self.overlays.get_mut(&key)
            && let Err(error) = show_group(group)
        {
            // Let the recovery loop rebuild it at authoritative bounds.
            self.overlay_failures
                .push((key, Reason::PlacementFailed(error.to_string())));
        }
        sample
    }
}

/// Capture and read one region, unless something else is over it: a menu, a
/// tooltip or another program's window would give its own color.
pub(crate) fn read_region(
    taskbar: HWND,
    region: SampleRegion,
    share: usize,
) -> Option<TaskbarSample> {
    let rect = region.rect;
    let on_taskbar = |x, y| {
        // SAFETY: read-only hit tests of screen points.
        unsafe {
            let hit = WindowFromPoint(POINT { x, y });
            !hit.is_invalid() && GetAncestor(hit, GA_ROOT as u32) == taskbar
        }
    };
    let y = rect.bottom() - 1;
    if !on_taskbar(rect.left(), y) || !on_taskbar(rect.right() - 1, y) {
        return None;
    }
    matching::read(&sampler::capture(rect)?, region, share)
}

impl Platform for NativePlatform {
    fn monotonic(&mut self) -> Duration {
        self.started.elapsed()
    }
    fn local_now(&mut self) -> OffsetDateTime {
        clock_time::local_now()
    }
    fn system_appearance(&mut self) -> SystemAppearance {
        theme::system_appearance()
    }
    fn date_names(&mut self) -> Names {
        if let Some(names) = date_names::read(None) {
            return names.into();
        }
        if !std::mem::replace(&mut self.date_names_failed, true) {
            logging::log("Windows gave no day and month names; English ones are shown");
        }
        Names::default()
    }
    fn refresh_fonts(&mut self) -> bool {
        self.renderer.refresh_system_font()
    }
    fn set_font_family(&mut self, family: Option<&str>) -> bool {
        self.renderer.set_font_family(family)
    }
    fn set_click_action(&mut self, action: &ClickAction) {
        self.normal_click_help = click_help(action);
        self.refresh_click_help();
    }
    fn activate_container_shortcut(&mut self) -> bool {
        if let Some(shortcut) = self.clock_click.as_ref().filter(|s| (s.available)()) {
            (shortcut.activate)();
            return true;
        }
        false
    }
    fn set_tooltip(&mut self, format: Option<&CompiledFormat>) {
        self.dismiss_tooltips();
        tooltip::set_format(format);
    }
    fn set_second_zone(&mut self, zone: Option<&str>) -> bool {
        self.second_zone = zone.and_then(time_zone::native::rules);
        // Settings may have read rules that have changed since.
        self.settings_zone = None;
        tooltip::set_zone(self.second_zone);
        self.second_zone.is_some()
    }
    fn second_time(&mut self, at: OffsetDateTime) -> Option<OffsetDateTime> {
        self.second_zone?.at(at)
    }
    fn zone_time(&mut self, zone: &str, at: OffsetDateTime) -> Option<OffsetDateTime> {
        if self
            .settings_zone
            .as_ref()
            .is_none_or(|(key, _)| key != zone)
        {
            self.settings_zone = Some((zone.to_owned(), time_zone::native::rules(zone)));
        }
        self.settings_zone.as_ref()?.1?.at(at)
    }
    fn time_zones(&mut self) -> Vec<time_zone::Zone> {
        time_zone::native::list()
    }
    fn font_family_exists(&mut self, family: &str) -> bool {
        crate::render::font_family_exists(family)
    }
    fn shell_identity(&mut self) -> Option<ShellIdentity> {
        current_shell().map(|(pid, started)| ShellIdentity { pid, started })
    }
    fn shell_changed(&mut self, shell: Option<ShellIdentity>) {
        self.shell = shell;
        if let Some(notifications) = &mut self.notifications {
            notifications.retarget(shell.map_or(0, |s| s.pid));
        }
        if let (Some(_), Some(app_bar)) = (shell, &mut self.app_bar) {
            app_bar.register();
        }
    }
    fn discovery_health(&self) -> crate::taskbar::health::Health {
        self.worker.stats().health()
    }
    fn request_discovery(&mut self, generation: ShellGeneration) {
        self.worker.request(generation);
    }
    fn note_taskbars(&mut self, snapshots: &[TaskbarSnapshot]) {
        self.info = snapshots
            .iter()
            .map(|s| {
                (
                    s.key,
                    TaskbarInfo {
                        dpi: s.dpi,
                        clock_rect: s.clock_rect,
                        show_desktop: s.show_desktop,
                        monitor_rect: s.monitor_rect,
                    },
                )
            })
            .collect();
        self.docked.retain(|key, _| self.info.contains_key(key));
    }
    fn taskbar_inventory_changed(&mut self) -> bool {
        let mut known: Vec<_> = self
            .info
            .keys()
            .filter_map(|key| self.worker.handle_for(*key))
            .collect();
        known.sort_unstable();
        let shell = self.shell.map(|shell| shell.pid);
        let differs = || {
            taskbar_handles(shell).is_ok_and(|handles| {
                !handles
                    .iter()
                    .map(|hwnd| *hwnd as usize as u64)
                    .eq(known.iter().copied())
            })
        };
        // A window that moves in the z-order during the search can hide a taskbar from
        // it, so a difference only counts when a second search finds one too.
        differs() && differs()
    }
    fn observe(&mut self, taskbar: &TaskbarSnapshot) -> Observation {
        let Some(hwnd) = self.taskbar_window(taskbar.key) else {
            self.docked.remove(&taskbar.key);
            return Observation::GONE;
        };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: read-only queries; the monitor handle is used immediately.
        let (monitor_rect, dpi, visible) = unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL as u32);
            let rect = (!monitor.is_invalid() && GetMonitorInfoW(monitor, &mut info).as_bool())
                .then(|| physical_rect(info.rcMonitor))
                .flatten();
            (rect, GetDpiForWindow(hwnd), IsWindowVisible(hwnd).as_bool())
        };
        let (front, front_exempt) = foreground();
        let rect = window_rect(hwnd);
        let docked = rect
            .zip(monitor_rect)
            .zip(physical_rect(info.rcWork))
            .is_some_and(|((taskbar, monitor), work)| is_docked(taskbar, monitor, work));
        self.docked.insert(taskbar.key, docked);
        Observation {
            exists: true,
            visible,
            rect,
            dpi,
            monitor_rect,
            fullscreen: monitor_rect
                .is_some_and(|monitor| covers_monitor(front, front_exempt, monitor)),
            tray: rect.and_then(|taskbar| tray_rect(hwnd, taskbar)),
        }
    }
    fn create_overlay(&mut self, key: TaskbarKey, placed: OverlayPlacement) -> Result<(), String> {
        let taskbar = self
            .taskbar_window(key)
            .ok_or_else(|| "taskbar window is no longer current".to_string())?;
        let group = create_group(&self.renderer, taskbar, placed).map_err(|e| e.to_string())?;
        self.placements.insert(key, placed);
        self.overlays.insert(key, group);
        Ok(())
    }
    fn set_bounds(&mut self, key: TaskbarKey, placed: OverlayPlacement) -> Result<(), String> {
        let taskbar = self
            .taskbar_window(key)
            .ok_or_else(|| "taskbar window is no longer current".to_string())?;
        self.placements.insert(key, placed);
        let group = self
            .overlays
            .get_mut(&key)
            .ok_or_else(|| "no overlay window".to_string())?;
        // Windows may ignore a later promotion to the taskbar's band (#23), so a
        // change of pinning gets new windows, born where they belong.
        if group.clock.is_pinned() != (placed.layer == Layer::Desktop) {
            let text = group.clock.last_text.clone();
            let mut rebuilt =
                create_group(&self.renderer, taskbar, placed).map_err(|e| e.to_string())?;
            if let Some(text) = &text {
                rebuilt
                    .clocks_mut()
                    .for_each(|(_, clock)| clock.remember_text(text));
            }
            rebuilt.colors = group.colors;
            if let Some(state) = &self.paint_state {
                rebuilt
                    .windows_mut()
                    .for_each(|overlay| overlay.dress_tooltip(state.appearance));
            }
            *group = rebuilt;
            return Ok(());
        }
        let error = |e: windows_core::Error| e.to_string();
        group
            .clock
            .set_bounds(placed.clock.0, strip(placed.clock, placed.vertical))
            .map_err(error)?;
        match (placed.second, group.second.as_mut()) {
            (Some(at), Some(second)) => second
                .set_bounds(at.0, strip(at, placed.vertical))
                .map_err(error)?,
            (Some(at), None) => {
                let mut second = Overlay::create(
                    &self.renderer,
                    taskbar,
                    at.0,
                    strip(at, placed.vertical),
                    group.clock.is_pinned(),
                )
                .map_err(error)?;
                if let Some(text) = &group.clock.last_text {
                    second.remember_text(text);
                }
                if let Some(state) = &self.paint_state {
                    second.dress_tooltip(state.appearance);
                }
                group.second = Some(second);
            }
            (None, _) => group.second = None,
        }
        match (placed.native_cover, group.cover.as_mut()) {
            (Some(at), Some(cover)) => cover
                .set_bounds(at.0, strip(at, placed.vertical))
                .map_err(error)?,
            (Some(at), None) => {
                group.cover = Some(
                    Overlay::create_cover(
                        &self.renderer,
                        taskbar,
                        at.0,
                        strip(at, placed.vertical),
                    )
                    .map_err(error)?,
                );
            }
            (None, _) => group.cover = None,
        }
        Ok(())
    }
    fn destroy_overlay(&mut self, key: TaskbarKey) {
        self.overlays.remove(&key);
        self.placements.remove(&key);
    }
    fn paint(&mut self, key: TaskbarKey, context: &PaintContext<'_>) -> PaintResult {
        let layouts = [self.layout(key, false), self.layout(key, true)];
        let Some(dpi) = self.info.get(&key).map(|i| i.dpi) else {
            return PaintResult::Failed("taskbar metadata unavailable".into());
        };
        let vertical = self.placements.get(&key).is_some_and(|p| p.vertical);
        let Some(group) = self.overlays.get_mut(&key) else {
            return PaintResult::Failed("no overlay window".into());
        };
        let restored = group
            .windows_mut()
            .try_for_each(|overlay| overlay.restore_if_minimized().map(drop));
        if let Err(error) = restored {
            hide_group(group);
            return PaintResult::Failed(format!("restore: {error}"));
        }
        group.colors = context.colors;
        group
            .windows_mut()
            .for_each(|overlay| overlay.dress_tooltip(context.appearance));
        let (palette, edge) = theme::taskbar_palette(context.appearance, context.colors);
        if let Some(cover) = &mut group.cover {
            match cover.fill(&self.renderer, palette, edge.filter(|_| !vertical)) {
                Ok(PaintOutcome::Overflow(overflow)) => {
                    hide_group(group);
                    self.remember(context);
                    return PaintResult::Overflow(overflow);
                }
                Err(error) => {
                    hide_group(group);
                    self.remember(context);
                    return PaintResult::Failed(error.to_string());
                }
                Ok(PaintOutcome::Painted | PaintOutcome::Unchanged) => {}
            }
        }
        // Either clock failing hides all of them: the Windows clock must show.
        let mut failed = None;
        for (second, overlay) in group.clocks_mut() {
            let request = paint_request(
                context.text,
                context.worst_case,
                context.preferences,
                context.appearance,
                dpi,
                layouts[usize::from(second)],
                context.colors,
            );
            match overlay.paint(&self.renderer, &request) {
                Ok(PaintOutcome::Painted | PaintOutcome::Unchanged) => {
                    overlay.remember_text(context.text);
                }
                Ok(PaintOutcome::Overflow(overflow)) => {
                    failed = Some(PaintResult::Overflow(overflow));
                }
                Err(error) => failed = Some(PaintResult::Failed(error.to_string())),
            }
            if failed.is_some() {
                break;
            }
        }
        let result = if let Some(failed) = failed {
            hide_group(group);
            failed
        } else if !group_shown(group) || !group_anchored(group) {
            // Expose only after correct pixels exist; re-anchor if needed.
            match show_group(group) {
                Ok(()) => PaintResult::Painted,
                Err(error) => PaintResult::Failed(format!("placement: {error}")),
            }
        } else {
            PaintResult::Painted
        };
        self.remember(context);
        result
    }
    fn sample_taskbar(&mut self, key: TaskbarKey, may_hide: bool) -> Option<TaskbarSample> {
        self.sample_free_pieces(key)
            .or_else(|| may_hide.then(|| self.sample_covered(key)).flatten())
    }
    fn hide(&mut self, key: TaskbarKey) {
        if let Some(group) = self.overlays.get_mut(&key) {
            hide_group(group);
        }
    }
    fn plan_fit(
        &mut self,
        current: &ClockText,
        worst_case: &WorstCase,
        region: PixelSize,
        dpi: u32,
        font_pt: u8,
        style: TextStyle,
        family: Option<&str>,
    ) -> Option<Result<Fit, RenderError>> {
        Some(
            self.renderer
                .plan_fit_for(family, current, worst_case, region, dpi, font_pt, style),
        )
    }
    fn open_calendar(&mut self, _key: TaskbarKey) -> CalendarOutcome {
        // One keystroke batch on the UI thread, no COM, no retry (hosted-desktop evidence).
        self.dismiss_tooltips();
        interaction::send_win_n()
    }
    fn calendar_place(&mut self) -> Option<PhysicalRect> {
        crate::calendar::default_anchor().ok()
    }
    fn open_popup(&mut self, anchor: PhysicalRect, look: &PopupLook) -> Result<(), String> {
        self.dismiss_tooltips();
        // Its window class is registered per pop-up, so the old one goes first.
        self.popup = None;
        self.popup_theme = OpeningTheme::default();
        let style = self.popup_style(look);
        let popup = CalendarPopup::open(
            &self.renderer,
            anchor,
            look.today,
            style,
            look.calendar_options,
            &look.format,
        )
        .map_err(|error| error.to_string())?;
        if !popup.is_open() {
            return Err("it was closed while opening".into());
        }
        if !popup.focused() {
            logging::log("calendar pop-up opened without the keyboard: Windows refused the focus");
        }
        self.popup = Some(popup);
        tooltip::set_suppressed(true);
        Ok(())
    }
    fn update_popup(&mut self, look: &PopupLook) -> Result<(), String> {
        if self.popup.is_none() {
            return Ok(());
        }
        let style = self.popup_style(look);
        match &mut self.popup {
            Some(popup) => popup
                .update(
                    &self.renderer,
                    look.today,
                    style,
                    look.calendar_options,
                    &look.format,
                )
                .map_err(|error| error.to_string()),
            None => Ok(()),
        }
    }
    fn close_popup(&mut self) {
        self.popup = None;
        tooltip::set_suppressed(false);
    }
    fn launch_program(&mut self, path: &str) -> bool {
        let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let _com = crate::apartment::Apartment::enter();
        // SAFETY: the owned NUL-terminated buffer lives through the synchronous
        // shell call; `"open"` is a static literal.
        let result = unsafe {
            crate::bindings::ShellExecuteW(
                None,
                windows_core::w!("open"),
                windows_core::PCWSTR(wide.as_ptr()),
                None,
                None,
                crate::bindings::SW_SHOWNORMAL,
            )
        };
        let ok = result as isize > 32;
        if !ok && let Some(tray) = &mut self.tray {
            tray.notify_launch_failed();
        }
        ok
    }
    fn show_menu(&mut self, anchor: Option<ScreenPoint>, paused: bool) -> Option<MenuCommand> {
        let news = self
            .update_announced
            .then(|| format!("What's new in {}", whats_new::NOTES_VERSION));
        self.dismiss_tooltips();
        interaction::show_menu(self.host, anchor, paused, news.as_deref(), self.contained)
    }
    fn open_settings(&mut self) {
        // Handled by the loop after the current input, which owns the window.
        SHOW_SETTINGS.set(true);
    }
    fn set_update_announced(&mut self, announced: bool) {
        self.update_announced = announced;
    }
    fn open_release_notes(&mut self) {
        SHOW_RELEASE_NOTES.set(true);
    }
    fn can_notify(&mut self) -> bool {
        self.tray.as_ref().is_some_and(Tray::is_registered) && user_present()
    }
    fn user_present(&mut self) -> bool {
        user_present()
    }
    fn show_update_notification(&mut self) -> bool {
        self.tray
            .as_mut()
            .is_some_and(|tray| tray.notify_whats_new(whats_new::RELEASE.running))
    }
    fn restore_tray(&mut self) {
        if let Some(tray) = &mut self.tray {
            tray.restore();
        }
    }
    fn tray_missing(&mut self) -> bool {
        self.tray.as_ref().is_some_and(|tray| !tray.is_registered())
    }
    fn paused_changed(&mut self, paused: bool) {
        if let Some(tray) = &mut self.tray {
            tray.set_paused(paused);
        }
    }
    fn maintain(&mut self) {
        // Re-anchoring cannot bring back a minimized overlay (SWP_SHOWWINDOW does
        // not restore it), and a date-only clock may not repaint for hours.
        if self.overlays.values().any(|group| {
            group
                .windows()
                .any(|overlay| overlay.is_shown() && overlay.is_minimized())
        }) {
            self.redraw_shown(true);
        }
        for (&key, group) in &mut self.overlays {
            if group_shown(group)
                && !group_anchored(group)
                && let Err(error) = show_group(group)
            {
                hide_group(group);
                self.overlay_failures
                    .push((key, Reason::RenderFailed(format!("placement: {error}"))));
            }
            for overlay in group.windows_mut() {
                overlay.confirm_exposure();
            }
        }
        // Also while no taskbar is known yet.
        let sliding = self.info.is_empty()
            || self
                .info
                .keys()
                .any(|key| self.docked.get(key) != Some(&true));
        if let Some(notifications) = &mut self.notifications {
            notifications.watch_moves(sliding);
        }
    }
    fn take_overlay_failures(&mut self) -> Vec<(TaskbarKey, Reason)> {
        std::mem::take(&mut self.overlay_failures)
    }
    fn arm_update_timer(&mut self, delay: Option<Duration>) {
        // SAFETY: removes only this host window's private update timer.
        unsafe {
            let _ = KillTimer(Some(self.host), TIMER_UPDATE);
        }
        if let Some(delay) = delay {
            set_timer(self.host, TIMER_UPDATE, delay);
        }
    }
    fn notify_unverified_taskbar(&mut self) {
        if let Some(tray) = &mut self.tray {
            tray.notify_unverified_taskbar();
        }
    }
    fn notify_settings_failed(&mut self) {
        if let Some(tray) = &mut self.tray {
            tray.notify_settings_failed();
        }
    }

    fn notify_update(&mut self, version: &str, url: &str) {
        if let Some(tray) = &mut self.tray {
            tray.notify_update(version, url);
        }
    }
    fn arm_timer(&mut self, delay: Duration) {
        set_timer(self.host, TIMER_CLOCK, delay);
    }
    fn arm_poll(&mut self, delay: Duration) {
        set_timer(self.host, TIMER_POLL, delay);
    }
    fn release_free_memory(&mut self) {
        let information = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
            Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION as u32,
            Flags: 0,
        };
        // SAFETY: a live structure of the length given, which is only read, and the
        // process heap, which always exists. A refusal leaves the heap as it is.
        unsafe {
            let _ = HeapSetInformation(
                Some(GetProcessHeap()),
                HeapOptimizeResources,
                Some((&raw const information).cast_mut().cast()),
                size_of_val(&information) as _,
            );
        }
    }
    fn stop(&mut self) {
        // SAFETY: kills this window's own timers.
        unsafe {
            let _ = KillTimer(Some(self.host), TIMER_CLOCK);
            let _ = KillTimer(Some(self.host), TIMER_POLL);
            let _ = KillTimer(Some(self.host), TIMER_UPDATE);
        }
        self.popup = None;
        self.overlays.clear();
        self.tray = None;
        self.notifications = None;
        self.app_bar = None;
        self.worker.shutdown(TEARDOWN_LIMIT * 2);
    }
}

fn set_timer(host: HWND, id: usize, delay: Duration) {
    // USER timers are 1 ms..~24 days; the minimum also bounds how tight a loop a
    // boundary-aligned wait can become.
    let millis = delay.as_millis().clamp(1, 0x7FFF_FFFF) as u32;
    // SAFETY: replaces this window's timer with the same id.
    let armed = unsafe { SetTimer(Some(host), id, millis, None) } != 0;
    if armed {
        UNARMED.with_borrow_mut(|unarmed| unarmed.remove(&id));
        return;
    }
    // Without a timer no `Tick` or poll arrives: the clock would freeze unnoticed.
    let error = windows_core::Error::from_thread();
    let first = UNARMED.with_borrow_mut(|unarmed| unarmed.insert(id, delay).is_none());
    if first {
        logging::log(&format!(
            "timer {id} could not be set ({:#010x}); trying again after the next message",
            error.code().0
        ));
    }
}

/// Try the timers that `SetTimer` refused earlier. Called once per message.
fn retry_unarmed_timers(host: HWND) {
    let pending: Vec<_> =
        UNARMED.with_borrow(|unarmed| unarmed.iter().map(|(&id, &d)| (id, d)).collect());
    for (id, delay) in pending {
        set_timer(host, id, delay);
        if UNARMED.with_borrow(|unarmed| !unarmed.contains_key(&id)) {
            logging::log(&format!("timer {id} set after an earlier failure"));
        }
    }
}

fn guard(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        m if m == WM_COPYDATA as u32 => {
            // SAFETY: WM_COPYDATA is a synchronous system-marshalled message.
            // Windows supplies the structure/payload during this callback only.
            // Bound before copying; only an owned validated template is queued.
            let accepted = unsafe {
                if lparam == 0 {
                    false
                } else {
                    let data = &*(lparam as *const COPYDATASTRUCT);
                    if data.dwData != crate::instance::TEMPLATE_MESSAGE_TAG
                        || data.lpData.is_null()
                        || data.cbData as usize > clock_core::template::MAX_LINK_BYTES
                        || data.cbData == 0
                    {
                        false
                    } else {
                        let bytes = std::slice::from_raw_parts(
                            data.lpData.cast::<u8>(),
                            data.cbData as usize,
                        );
                        std::str::from_utf8(bytes)
                            .ok()
                            .and_then(|link| clock_core::design::SharedDesign::from_link(link).ok())
                            .is_some_and(|design| {
                                if !crate::templates::try_receive(design) {
                                    return false;
                                }
                                SHOW_SETTINGS.set(true);
                                // A synchronous sent message does not itself make
                                // GetMessage return. Wake the ordinary pump even
                                // if the earlier focus signal was already consumed.
                                let _ = PostMessageW(Some(hwnd), WM_SHOW_SETTINGS, 0, 0);
                                true
                            })
                    }
                }
            };
            isize::from(accepted)
        }
        m if m == WM_TIMER as u32 => {
            // One-shot semantics on top of the periodic USER timer.
            // SAFETY: kills this window's own timer.
            unsafe {
                let _ = KillTimer(Some(hwnd), wparam);
            }
            match wparam {
                TIMER_UPDATE => UPDATE_TIMER.set(true),
                TIMER_CLOCK => CLOCK_TIMER.set(true),
                TIMER_POLL => POLL_TIMER.set(true),
                _ => {}
            }
            0
        }
        WM_DISCOVERY => {
            DISCOVERY_READY.set(true);
            0
        }
        WM_SHOW_SETTINGS => {
            let page = wparam.checked_sub(1).and_then(|at| u8::try_from(at).ok());
            let field = lparam.checked_sub(1).and_then(|id| u16::try_from(id).ok());
            if let Some(page) = page {
                SHOW_PAGE.set(Some((page, field)));
            } else {
                SHOW_SETTINGS.set(true);
            }
            0
        }
        WM_SHOW_GUIDE => {
            SHOW_GUIDE.set(true);
            0
        }
        WM_SHOW_CLOCK_SETTINGS => {
            SHOW_CLOCK_SETTINGS.set(true);
            0
        }
        WM_SHOW_CALENDAR => {
            SHOW_CALENDAR.set(true);
            0
        }
        WM_SHOW_CLOCK => {
            SHOW_CLOCK.set(Some(wparam != 0));
            0
        }
        WM_WAKE | WM_INTERACTION => 0,
        // Notification-area icon (version 4 callback): mouse selection, keyboard
        // selection and the context-menu key all queue the same fixed menu.
        WM_TRAYICON => {
            if crate::tray::notification_clicked(lparam) {
                BALLOON_CLICK.set(true);
            }
            if let Some(menu) = interaction_for_message(wparam, lparam) {
                interaction::post_interaction(menu);
            }
            0
        }
        m if m == WM_QUERYENDSESSION as u32 => 1,
        // A polite external close (taskkill without /f) is an Exit request.
        m if m == WM_CLOSE as u32 => {
            request_exit();
            0
        }
        m if is_full_screen_notice(m, wparam) => {
            events::enqueue(Signal::Shell(ShellEvent::TaskbarChanged));
            0
        }
        _ => {
            if events::handle_window_message(message, wparam, lparam) {
                0
            } else {
                // SAFETY: default handling for our own window.
                unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
            }
        }
    }
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Never unwind through the system's frames: a panic becomes a clean shutdown.
    ui_guard::run(0, || guard(hwnd, message, wparam, lparam))
}

struct HostWindow {
    hwnd: HWND,
    instance: crate::bindings::HINSTANCE,
}
impl HostWindow {
    fn create(title: &str) -> windows_core::Result<Self> {
        // SAFETY: registers a class and creates a hidden top-level (not
        // message-only) window, so broadcast messages reach it. Never shown.
        unsafe {
            let instance: crate::bindings::HINSTANCE = GetModuleHandleW(None).ok()?;
            // The class name must outlive RegisterClassW, so bind it first.
            let class_name = HSTRING::from(HOST_CLASS);
            let class = WNDCLASSW {
                lpfnWndProc: Some(host_proc),
                hInstance: instance,
                lpszClassName: windows_core::PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows_core::Error::from_thread());
            }
            let hwnd = CreateWindowExW(
                (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as u32,
                &HSTRING::from(HOST_CLASS),
                &HSTRING::from(title),
                WS_OVERLAPPED as u32,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            );
            match hwnd.ok() {
                Ok(hwnd) => Ok(Self { hwnd, instance }),
                Err(error) => {
                    let _ = UnregisterClassW(&HSTRING::from(HOST_CLASS), Some(instance));
                    Err(error)
                }
            }
        }
    }
}
impl Drop for HostWindow {
    fn drop(&mut self) {
        // SAFETY: destroys our window, then releases its class registration.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(&HSTRING::from(HOST_CLASS), Some(self.instance));
        }
    }
}

/// The application icon at notification-area size; shared, so nothing to free.
fn tray_icon() -> HICON {
    // SAFETY: resource 102 is the app icon compiled into this executable (the same
    // id Settings uses); LR_SHARED icons are owned by the system. Failure falls
    // back to the stock application icon, which is also shared.
    unsafe {
        let loaded = GetModuleHandleW(None).valid().and_then(|module| {
            LoadImageW(
                Some(module),
                PCWSTR(102_usize as *const u16),
                IMAGE_ICON as u32,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED as u32,
            )
            .valid()
        });
        match loaded {
            Some(handle) => handle.cast(),
            None => LoadIconW(None, IDI_APPLICATION),
        }
    }
}

fn start_error(error: windows_core::Error) -> PlatformError {
    PlatformError::new("ElevenClock-rs could not start its clock", error)
}

/// False while the screen is locked, a screen saver runs or another user is active.
/// The session may have been locked before this process started, which no message
/// tells.
fn user_present() -> bool {
    let mut state = 0;
    // SAFETY: fills one live integer.
    let known = unsafe { SHQueryUserNotificationState(&mut state) }.is_ok();
    !known || state != QUNS_NOT_PRESENT
}

/// A shortcut supplied by a program that contains the clock. Both callbacks
/// run on the clock thread. Availability must be cheap; activation must queue
/// work without opening a window or blocking that thread.
pub struct ClockClickOverride {
    pub available: Box<dyn Fn() -> bool>,
    pub activate: Box<dyn Fn()>,
    pub help: &'static str,
}

impl NativePlatform {
    fn refresh_click_help(&mut self) {
        let help = self
            .clock_click
            .as_ref()
            .filter(|s| (s.available)())
            .map_or(self.normal_click_help, |s| s.help);
        if help != self.current_click_help {
            self.current_click_help = help;
            crate::accessibility::set_help_text(help);
        }
    }
}

/// What a program that contains the clock can change about it.
pub struct RunOptions {
    /// Show the clock's own notification-area icon. Without it the program offers its
    /// own way to Settings and Exit (`WM_SHOW_SETTINGS` and `WM_CLOSE` on the host
    /// window), and notifications, which belong to the icon, are not shown.
    pub tray_icon: bool,
    /// Start with the clock on. With it off the Windows clock stays, Settings opens at
    /// once, and closing it ends the run with [`ExitAction::Idle`] unless the clock was
    /// turned on meanwhile (`instance::WM_SHOW_CLOCK`).
    pub clock: bool,
    /// Open the calendar at once, and with the clock off not Settings. The run then also
    /// lasts until the calendar is closed.
    pub calendar: bool,
    /// The program itself, for its name and its pages in Settings.
    pub container: Option<Box<dyn Container>>,
    pub clock_click: Option<ClockClickOverride>,
}
impl Default for RunOptions {
    fn default() -> Self {
        Self {
            tray_icon: true,
            clock: true,
            calendar: false,
            container: None,
            clock_click: None,
        }
    }
}

/// Run the application until Exit. Returns after every overlay, hook, timer,
/// helper and window has been released; the native clock is untouched throughout.
pub fn run<S: PreferencesStore>(
    session: PreferenceSession<S>,
    launch: LaunchMode,
    instance: &InstanceGuard,
) -> Result<ExitAction, PlatformError> {
    run_with(session, launch, instance, RunOptions::default())
}

/// [`run`] inside another program. To run the clock again in the same process, use a
/// new thread: an earlier run can leave messages and flags on its own.
pub fn run_with<S: PreferencesStore>(
    session: PreferenceSession<S>,
    launch: LaunchMode,
    instance: &InstanceGuard,
    options: RunOptions,
) -> Result<ExitAction, PlatformError> {
    RESTART.set(false);
    // The runtime starts from the saved value; Settings keeps the session so that
    // Apply persists through it.
    let initial = session.active().clone();
    let contained = options.container.is_some();
    let mut settings = Settings::new(session, options.container);
    if launch == LaunchMode::Startup {
        settings.quiet_start();
    }
    let host = HostWindow::create(&instance.names().window_title).map_err(start_error)?;
    let renderer = Renderer::new().map_err(|e| start_error(render_error(e)))?;
    let class = OverlayClass::register().map_err(start_error)?;
    let notifications = Notifications::install(host.hwnd).map_err(start_error)?;
    let target = host.hwnd as usize;
    let factory = same_executable().map_err(|e| start_error(e.into()))?;
    let worker = DiscoveryWorker::spawn(
        factory,
        DEADLINE,
        Box::new(move || {
            // SAFETY: posting to the host window from the worker thread is the
            // documented thread-safe way to wake a UI thread; failure only delays
            // delivery until the next poll.
            unsafe {
                let _ = PostMessageW(Some(target as *mut _), WM_DISCOVERY, 0, 0);
            }
        }),
    )
    .map_err(|e| start_error(e.into()))?;
    interaction::set_host(host.hwnd);
    let tray = options.tray_icon.then(|| Tray::new(host.hwnd, tray_icon()));
    let platform = NativePlatform {
        host: host.hwnd,
        started: Instant::now(),
        overlays: HashMap::new(),
        info: HashMap::new(),
        docked: HashMap::new(),
        notifications: Some(notifications),
        app_bar: Some(AppBar::new(host.hwnd)),
        tray,
        contained,
        clock_click: options.clock_click,
        normal_click_help: "",
        current_click_help: "",
        worker,
        renderer,
        _class: class,
        shell: None,
        paint_state: None,
        overlay_failures: Vec::new(),
        placements: HashMap::new(),
        popup: None,
        update_announced: false,
        date_names_failed: false,
        second_zone: None,
        settings_zone: None,
        popup_theme: OpeningTheme::default(),
        repaint_epoch: REPAINT_EPOCH.load(Ordering::Relaxed),
    };
    let mut runtime = Runtime::new(platform, initial);
    runtime
        .platform_mut()
        .set_update_announced(settings.announces_update());
    let mut shown = options.clock;
    runtime.show_clock(shown);
    runtime.start();
    settings.service_updates(&mut runtime);
    if options.calendar {
        runtime.show_calendar();
    }
    if launch == LaunchMode::Interactive || !shown && !runtime.calendar_is_open() {
        settings.show_or_focus(&mut runtime);
    }
    if let Some(design) = crate::templates::take_incoming() {
        settings.receive_template(&mut runtime, &design);
    }

    let mut message = MSG::default();
    let mut idle = false;
    let result = loop {
        if !shown && !settings.is_open() && !runtime.calendar_is_open() {
            idle = true;
            break Ok(());
        }
        // SAFETY: standard loop on the thread that owns every window.
        let status = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if status.0 == -1 {
            // An error, not WM_QUIT: report it as a failure rather than a normal stop.
            let error = windows_core::Error::from_thread();
            logging::log(&format!("message loop failed ({:#010x})", error.code().0));
            break Err(PlatformError::new(
                "ElevenClock-rs's message loop failed",
                error,
            ));
        }
        if status.0 == 0 {
            break Ok(());
        }
        if !settings.handle_message(&mut runtime, &message) {
            // SAFETY: dispatches to our window procedures on this thread.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        retry_unarmed_timers(host.hwnd);
        if let Err(error) = pump(&mut runtime, &mut settings) {
            break Err(error);
        }
        if runtime.is_finished() {
            break Ok(());
        }
        if let Some(show) = SHOW_CLOCK.take() {
            shown = show;
            runtime.show_clock(shown);
        }
    };

    // Teardown order matters: overlays and hooks go before their window/class,
    // and the helper is reaped. This runs on every exit path.
    runtime.handle(Input::Quit);
    settings.shutdown();
    drop(runtime);
    interaction::clear_host();
    drop(host);
    let restart = RESTART.take();
    result.map(|()| {
        if restart {
            ExitAction::Restart
        } else if idle {
            ExitAction::Idle
        } else {
            ExitAction::Stop
        }
    })
}

/// Convert recorded flags and queued signals into runtime inputs, outside any
/// callback. Returns an error only for an internal fault (a panic in a callback).
fn pump<S: PreferencesStore>(
    runtime: &mut Runtime<NativePlatform>,
    settings: &mut Settings<S>,
) -> Result<(), PlatformError> {
    if ui_guard::take_panic() {
        // Fail closed: the clock overlay is removed, the native clock remains.
        request_exit();
        return Err(start_error(windows_core::Error::new(
            windows_core::HRESULT(0x80004005u32 as i32),
            "An internal error occurred; ElevenClock-rs stopped and the Windows clock is shown.",
        )));
    }
    // Settings first: its Exit button sets the flag handled just below.
    settings.service(runtime);
    runtime.platform_mut().refresh_click_help();
    if EXIT.take() {
        runtime.handle(Input::Quit);
        return Ok(());
    }
    if DISCOVERY_READY.take() {
        for report in runtime.platform().worker.take_reports() {
            runtime.handle(Input::Discovery(report));
        }
    }
    if CLOCK_TIMER.take() {
        runtime.handle(Input::Timer);
    }
    if POLL_TIMER.take() {
        runtime.handle(Input::Poll);
    }
    for signal in events::drain() {
        runtime.handle(Input::Signal(signal));
    }
    // Before the clicks: a click elsewhere has taken the focus by now.
    if let Some(cause) = runtime.platform_mut().service_popup() {
        runtime.handle(Input::PopupClosed(cause));
    }
    // Clicks, Invoke requests and menu requests queued by window procedures and
    // the UIA provider. They run here, never inside a callback: the menu is modal
    // and the calendar action sends input.
    for interaction in interaction::take_interactions() {
        match interaction {
            Interaction::Activate { window } => {
                if let Some((key, slot)) = runtime.platform().key_for_window(window) {
                    runtime.handle(Input::Action(UserAction::Activate(key, slot)));
                }
            }
            Interaction::Notifications { window } => {
                if let Some((key, _)) = runtime.platform().key_for_window(window) {
                    runtime.handle(Input::Action(UserAction::Notifications(key)));
                }
            }
            Interaction::Menu { anchor } => {
                runtime.handle(Input::Action(UserAction::ShowMenu(anchor)));
            }
        }
    }
    if runtime.is_finished() {
        return Ok(());
    }
    if UPDATE_TIMER.take() {
        settings.update_timer_fired();
    }
    settings.service_updates(runtime);
    if BALLOON_CLICK.take()
        && runtime
            .platform()
            .tray
            .as_ref()
            .is_some_and(Tray::notification_clicked)
    {
        SHOW_RELEASE_NOTES.set(true);
    }
    runtime.platform_mut().repaint_invalidated();
    runtime.sync_overlay_failures();
    if SHOW_SETTINGS.take() {
        if let Some(design) = crate::templates::take_incoming() {
            settings.receive_template(runtime, &design);
        } else {
            settings.show_or_focus(runtime);
        }
    }
    if let Some((page, field)) = SHOW_PAGE.take() {
        settings.show_container_page(runtime, page, field);
    }
    if SHOW_CLOCK_SETTINGS.take() {
        settings.show_clock_page(runtime);
    }
    if SHOW_GUIDE.take() {
        settings.show_guide(runtime);
    }
    if SHOW_CALENDAR.take() {
        runtime.show_calendar();
    }
    if SHOW_RELEASE_NOTES.take() {
        settings.open_release_notes(runtime);
    }
    // Once a clock is up after an update worth it.
    settings.service_update_notification(runtime);
    // Last, so the open window shows what the work above just changed.
    settings.refresh(runtime);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        events::WM_WAKE,
        instance::{WM_SHOW_CALENDAR, WM_SHOW_CLOCK, WM_SHOW_GUIDE, WM_SHOW_SETTINGS},
    };

    /// Every private message the host window understands must be distinct, or one
    /// feature would silently be handled as another.
    #[test]
    fn host_window_messages_are_distinct_application_messages() {
        let all = [
            WM_WAKE,
            events::WM_APP_BAR,
            WM_SHOW_SETTINGS,
            WM_DISCOVERY,
            WM_INTERACTION,
            WM_TRAYICON,
            WM_SHOW_CLOCK,
            WM_SHOW_CLOCK_SETTINGS,
            WM_SHOW_CALENDAR,
            WM_SHOW_GUIDE,
        ];
        for (i, a) in all.iter().enumerate() {
            assert!(*a >= WM_APP as u32, "{a:#x}");
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }
}
