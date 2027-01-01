//! Deterministic coordinator tests. No test sleeps, reads live time or touches
//! the OS: every platform answer is scripted, so each rule is checked on any host.
use super::*;
use crate::matching::{CHECK_INTERVAL, SETTLE};
use crate::settings_model::FitQuery;
use crate::{
    calendar::CloseCause,
    events::{ShellEvent, Signal},
    interaction::{ACTIVATION_COOLDOWN, CalendarOutcome, MenuCommand, ScreenPoint},
    render::PixelSize,
};
use clock_core::{
    ClickAction, ClockLocation, DiscoveryStrategy, MonitorId, Monitors, Preferences, TaskbarId,
    TextStyle,
};
use std::collections::{BTreeMap, HashSet};
use time::format_description::well_known::Rfc3339;

fn wall(value: &str) -> OffsetDateTime {
    OffsetDateTime::parse(value, &Rfc3339).unwrap()
}
fn rect(l: i32, t: i32, w: i32, h: i32) -> PhysicalRect {
    PhysicalRect::new(l, t, w, h).unwrap()
}
fn prefs(monitors: Monitors) -> ValidatedPreferences {
    Preferences {
        monitors,
        ..Preferences::default()
    }
    .validate()
    .unwrap()
}
fn key(generation: u64, id: u64) -> TaskbarKey {
    TaskbarKey {
        generation: ShellGeneration(generation),
        id: TaskbarId(id),
    }
}
/// id 1: primary at the origin; id 2: secondary left of it (negative coordinates).
fn bar(generation: u64, id: u64, clock: bool) -> TaskbarSnapshot {
    let (left, primary) = if id == 1 { (0, true) } else { (-1920, false) };
    TaskbarSnapshot {
        key: key(generation, id),
        taskbar_rect: rect(left, 1032, 1920, 48),
        clock_rect: clock.then(|| rect(left + 1800, 1032, 100, 48)),
        show_desktop: None,
        monitor: MonitorId(id),
        monitor_rect: rect(left, 0, 1920, 1080),
        dpi: if id == 1 { 96 } else { 144 },
        primary,
        visibility: TaskbarVisibility::Visible,
        strategy: DiscoveryStrategy::NativeChildren,
    }
}
/// The monitor under a taskbar at the bottom of a 1080p screen.
fn monitor() -> PhysicalRect {
    rect(0, 0, 1920, 1080)
}
fn shell(pid: u32, started: u64) -> Option<ShellIdentity> {
    Some(ShellIdentity { pid, started })
}

#[derive(Clone, Debug, PartialEq)]
enum Call {
    UnverifiedTaskbarNotification,
    RequestDiscovery(u64),
    Create(TaskbarKey),
    SetBounds(TaskbarKey),
    Destroy(TaskbarKey),
    Paint(TaskbarKey, Vec<String>),
    Hide(TaskbarKey),
    Timer(Duration),
    Poll(Duration),
    ReleaseFreeMemory,
    ShellChanged(Option<ShellIdentity>),
    OpenCalendar(TaskbarKey),
    ContainerShortcut,
    OpenPopup(PhysicalRect),
    UpdatePopup(PopupLook),
    ClosePopup,
    Launch(String),
    ShowMenu(Option<ScreenPoint>, bool),
    OpenSettings,
    OpenReleaseNotes,
    RestoreTray,
    PausedChanged(bool),
    Stop,
}

pub(crate) struct Fake {
    health: Health,
    calls: Vec<Call>,
    mono: Duration,
    now: OffsetDateTime,
    appearance: SystemAppearance,
    font_changed: bool,
    /// Windows' names, and how often they were read.
    date_names: Names,
    name_reads: u32,
    /// What each taskbar reads as, and every read asked for with whether the
    /// clock could be hidden for it.
    taskbar_colors: BTreeMap<u64, u8>,
    reads: Vec<(u64, bool)>,
    /// The colors each taskbar was last painted with.
    painted_colors: BTreeMap<u64, Option<TaskbarColors>>,
    /// Every family override handed to the renderer.
    families: Vec<Option<String>>,
    inventory_changed: bool,
    user_away: bool,
    shell: Option<ShellIdentity>,
    observations: BTreeMap<u64, Observation>,
    overlays: HashSet<TaskbarKey>,
    paint_result: BTreeMap<u64, PaintResult>,
    created_bounds: Vec<PhysicalRect>,
    created_covers: Vec<Option<PhysicalRect>>,
    bounds_changes: Vec<PhysicalRect>,
    cover_changes: Vec<Option<PhysicalRect>>,
    /// Every whole placement handed over by a move.
    moves: Vec<OverlayPlacement>,
    create_error: bool,
    bounds_error: bool,
    overlay_failures: Vec<(TaskbarKey, Reason)>,
    calendar: CalendarOutcome,
    /// Every click action announced for the help text.
    click_actions: Vec<ClickAction>,
    container_shortcut: bool,
    /// The zones of this PC by key name: the offset in seconds before an
    /// instant and the one from it on.
    zones: BTreeMap<&'static str, (OffsetDateTime, i32, i32)>,
    /// Every zone whose rules were asked for, and the one in use.
    zone_loads: Vec<Option<String>>,
    zone: Option<(OffsetDateTime, i32, i32)>,
    /// How often a time in that zone was asked for.
    zone_reads: u32,
    /// The tooltip formats handed to the platform.
    tooltips: Vec<Option<CompiledFormat>>,
    /// Opening or redrawing the calendar pop-up fails.
    popup_fails: bool,
    /// Whether the next launch request is accepted by the shell.
    launch_ok: bool,
    menu_choice: Option<MenuCommand>,
    /// Slot width the fake renderer needs; `None` means it cannot measure.
    fit_needs_width: Option<i32>,
    /// Measuring fails (a transient native error) instead of answering.
    fit_error: bool,
    fit_calls: Vec<(PixelSize, u32, u8)>,
    /// Styles the fit check measured, in order.
    fit_styles: Vec<TextStyle>,
    /// The tray icon is registered; a restore sets it to `tray_restore_succeeds`.
    tray_registered: bool,
    tray_restore_succeeds: bool,
}
impl Fake {
    fn new() -> Self {
        Self {
            health: Health::default(),
            calls: Vec::new(),
            mono: Duration::from_secs(100),
            now: wall("2026-10-14T12:00:30+00:00"),
            appearance: SystemAppearance::Light,
            font_changed: false,
            date_names: crate::test_names::dutch(),
            name_reads: 0,
            taskbar_colors: BTreeMap::new(),
            reads: Vec::new(),
            painted_colors: BTreeMap::new(),
            families: Vec::new(),
            inventory_changed: false,
            user_away: false,
            shell: shell(10, 1),
            observations: BTreeMap::new(),
            overlays: HashSet::new(),
            paint_result: BTreeMap::new(),
            created_bounds: Vec::new(),
            created_covers: Vec::new(),
            bounds_changes: Vec::new(),
            cover_changes: Vec::new(),
            moves: Vec::new(),
            create_error: false,
            bounds_error: false,
            overlay_failures: Vec::new(),
            calendar: CalendarOutcome::Sent,
            click_actions: Vec::new(),
            container_shortcut: false,
            tooltips: Vec::new(),
            popup_fails: false,
            launch_ok: false,
            menu_choice: None,
            fit_needs_width: None,
            fit_error: false,
            fit_calls: Vec::new(),
            fit_styles: Vec::new(),
            tray_registered: true,
            tray_restore_succeeds: true,
            zones: {
                let never = OffsetDateTime::UNIX_EPOCH;
                // New York changes to summer time on 8 March 2026.
                let spring = wall("2026-03-08T07:00:00Z");
                BTreeMap::from([
                    ("India Standard Time", (never, 19_800, 19_800)),
                    ("Nepal Standard Time", (never, 20_700, 20_700)),
                    ("Eastern Standard Time", (spring, -18_000, -14_400)),
                ])
            },
            zone_loads: Vec::new(),
            zone: None,
            zone_reads: 0,
        }
    }
}
impl Platform for Fake {
    fn set_second_zone(&mut self, zone: Option<&str>) -> bool {
        self.zone_loads.push(zone.map(str::to_owned));
        self.zone = zone.and_then(|zone| self.zones.get(zone).copied());
        self.zone.is_some()
    }
    fn second_time(&mut self, at: OffsetDateTime) -> Option<OffsetDateTime> {
        self.zone_reads += 1;
        let (change, before, after) = self.zone?;
        let offset = if at < change { before } else { after };
        Some(at.to_offset(time::UtcOffset::from_whole_seconds(offset).unwrap()))
    }
    fn monotonic(&mut self) -> Duration {
        self.mono
    }
    fn local_now(&mut self) -> OffsetDateTime {
        self.now
    }
    fn system_appearance(&mut self) -> SystemAppearance {
        self.appearance
    }
    fn date_names(&mut self) -> Names {
        self.name_reads += 1;
        self.date_names.clone()
    }
    fn refresh_fonts(&mut self) -> bool {
        std::mem::take(&mut self.font_changed)
    }
    fn set_font_family(&mut self, family: Option<&str>) -> bool {
        self.families.push(family.map(str::to_owned));
        true
    }
    fn set_tooltip(&mut self, format: Option<&CompiledFormat>) {
        self.tooltips.push(format.cloned());
    }
    fn set_click_action(&mut self, action: &ClickAction) {
        self.click_actions.push(action.clone());
    }
    fn shell_identity(&mut self) -> Option<ShellIdentity> {
        self.shell
    }
    fn shell_changed(&mut self, shell: Option<ShellIdentity>) {
        self.calls.push(Call::ShellChanged(shell));
    }
    fn discovery_health(&self) -> Health {
        self.health.clone()
    }
    fn request_discovery(&mut self, generation: ShellGeneration) {
        self.calls.push(Call::RequestDiscovery(generation.0));
    }
    fn note_taskbars(&mut self, _: &[TaskbarSnapshot]) {}
    fn taskbar_inventory_changed(&mut self) -> bool {
        self.inventory_changed
    }
    fn observe(&mut self, taskbar: &TaskbarSnapshot) -> Observation {
        // Unscripted taskbars look exactly as discovered.
        self.observations
            .get(&taskbar.key.id.0)
            .copied()
            .unwrap_or(Observation {
                exists: true,
                visible: true,
                rect: Some(taskbar.taskbar_rect),
                dpi: taskbar.dpi,
                monitor_rect: Some(taskbar.monitor_rect),
                fullscreen: false,
                tray: None,
            })
    }
    fn create_overlay(&mut self, key: TaskbarKey, placed: OverlayPlacement) -> Result<(), String> {
        self.calls.push(Call::Create(key));
        self.created_bounds.push(placed.clock.0);
        self.created_covers
            .push(placed.native_cover.map(|cover| cover.0));
        if self.create_error {
            return Err("CreateWindowExW failed".into());
        }
        self.overlays.insert(key);
        Ok(())
    }
    fn set_bounds(&mut self, key: TaskbarKey, placed: OverlayPlacement) -> Result<(), String> {
        self.calls.push(Call::SetBounds(key));
        self.bounds_changes.push(placed.clock.0);
        self.moves.push(placed);
        self.cover_changes
            .push(placed.native_cover.map(|cover| cover.0));
        if self.bounds_error {
            return Err("SetWindowPos failed".into());
        }
        Ok(())
    }
    fn destroy_overlay(&mut self, key: TaskbarKey) {
        self.calls.push(Call::Destroy(key));
        self.overlays.remove(&key);
    }
    fn paint(&mut self, key: TaskbarKey, context: &PaintContext<'_>) -> PaintResult {
        self.calls
            .push(Call::Paint(key, context.text.lines.clone()));
        self.painted_colors.insert(key.id.0, context.colors);
        self.paint_result
            .get(&key.id.0)
            .cloned()
            .unwrap_or(PaintResult::Painted)
    }
    fn sample_taskbar(&mut self, key: TaskbarKey, may_hide: bool) -> Option<TaskbarSample> {
        self.reads.push((key.id.0, may_hide));
        let value = *self.taskbar_colors.get(&key.id.0)?;
        let color = crate::theme::Rgb::new(value, value, value);
        Some(TaskbarSample {
            background: color,
            edge: color,
        })
    }
    fn hide(&mut self, key: TaskbarKey) {
        self.calls.push(Call::Hide(key));
    }
    fn plan_fit(
        &mut self,
        _: &ClockText,
        _: &WorstCase,
        region: PixelSize,
        dpi: u32,
        font_pt: u8,
        style: TextStyle,
        _: Option<&str>,
    ) -> Option<Result<Fit, RenderError>> {
        let needs = self.fit_needs_width?;
        self.fit_calls.push((region, dpi, font_pt));
        self.fit_styles.push(style);
        if self.fit_error {
            return Some(Err(RenderError::InvalidMeasurement));
        }
        let required = PixelSize {
            width: needs,
            height: region.height,
        };
        Some(Ok(if needs > region.width {
            Fit::Overflow(Overflow {
                required,
                available: region,
            })
        } else {
            Fit::Fits(crate::render::Layout {
                font_px: 12.0,
                padding_px: 4,
                region,
                required,
            })
        }))
    }
    fn open_calendar(&mut self, key: TaskbarKey) -> CalendarOutcome {
        self.calls.push(Call::OpenCalendar(key));
        self.calendar.clone()
    }
    fn activate_container_shortcut(&mut self) -> bool {
        if self.container_shortcut {
            self.calls.push(Call::ContainerShortcut);
        }
        self.container_shortcut
    }
    fn open_popup(&mut self, anchor: PhysicalRect, _: &PopupLook) -> Result<(), String> {
        self.calls.push(Call::OpenPopup(anchor));
        if self.popup_fails {
            return Err("CreateWindowExW failed".into());
        }
        Ok(())
    }
    fn calendar_place(&mut self) -> Option<PhysicalRect> {
        PhysicalRect::new(1800, 1032, 76, 48).ok()
    }
    fn update_popup(&mut self, look: &PopupLook) -> Result<(), String> {
        self.calls.push(Call::UpdatePopup(look.clone()));
        if self.popup_fails {
            return Err("EndDraw failed".into());
        }
        Ok(())
    }
    fn close_popup(&mut self) {
        self.calls.push(Call::ClosePopup);
    }
    fn launch_program(&mut self, path: &str) -> bool {
        self.calls.push(Call::Launch(path.into()));
        self.launch_ok
    }
    fn notify_unverified_taskbar(&mut self) {
        self.calls.push(Call::UnverifiedTaskbarNotification);
    }

    fn show_menu(&mut self, anchor: Option<ScreenPoint>, paused: bool) -> Option<MenuCommand> {
        self.calls.push(Call::ShowMenu(anchor, paused));
        self.menu_choice.take()
    }
    fn open_settings(&mut self) {
        self.calls.push(Call::OpenSettings);
    }
    fn open_release_notes(&mut self) {
        self.calls.push(Call::OpenReleaseNotes);
    }
    fn can_notify(&mut self) -> bool {
        !self.user_away
    }
    fn user_present(&mut self) -> bool {
        !self.user_away
    }
    fn restore_tray(&mut self) {
        self.calls.push(Call::RestoreTray);
        self.tray_registered = self.tray_restore_succeeds;
    }
    fn tray_missing(&mut self) -> bool {
        !self.tray_registered
    }
    fn paused_changed(&mut self, paused: bool) {
        self.calls.push(Call::PausedChanged(paused));
    }
    fn take_overlay_failures(&mut self) -> Vec<(TaskbarKey, Reason)> {
        std::mem::take(&mut self.overlay_failures)
    }
    fn arm_timer(&mut self, delay: Duration) {
        self.calls.push(Call::Timer(delay));
    }
    fn arm_poll(&mut self, delay: Duration) {
        self.calls.push(Call::Poll(delay));
    }
    fn release_free_memory(&mut self) {
        self.calls.push(Call::ReleaseFreeMemory);
    }
    fn stop(&mut self) {
        self.calls.push(Call::Stop);
    }
}

pub(crate) fn runtime(monitors: Monitors) -> Runtime<Fake> {
    let mut runtime = Runtime::new(Fake::new(), prefs(monitors));
    runtime.start();
    runtime
}
fn report(runtime: &Runtime<Fake>, generation: u64, snapshots: Vec<TaskbarSnapshot>) -> Input {
    Input::Discovery(DiscoveryReport {
        inspections: BTreeMap::new(),
        generation: ShellGeneration(generation),
        shell: runtime.shell,
        outcome: Ok(snapshots),
    })
}
fn discover(runtime: &mut Runtime<Fake>, generation: u64, snapshots: Vec<TaskbarSnapshot>) {
    let input = report(runtime, generation, snapshots);
    runtime.handle(input);
}
fn take(runtime: &mut Runtime<Fake>) -> Vec<Call> {
    std::mem::take(&mut runtime.platform.calls)
}
fn advance(runtime: &mut Runtime<Fake>, by: Duration) {
    runtime.platform.mono += by;
    runtime.handle(Input::Poll);
}
fn requests(calls: &[Call]) -> Vec<u64> {
    calls
        .iter()
        .filter_map(|c| match c {
            Call::RequestDiscovery(g) => Some(*g),
            _ => None,
        })
        .collect()
}
fn paints(calls: &[Call]) -> usize {
    calls
        .iter()
        .filter(|c| matches!(c, Call::Paint(..)))
        .count()
}

#[test]
fn start_reads_time_once_requests_discovery_and_arms_both_timers() {
    let mut runtime = Runtime::new(Fake::new(), prefs(Monitors::All));
    runtime.start();
    let calls = take(&mut runtime);
    assert_eq!(
        calls,
        vec![
            Call::ShellChanged(shell(10, 1)),
            Call::RestoreTray,
            // 12:00:30 with a minute cadence: next boundary in 30 s.
            Call::Timer(Duration::from_secs(30)),
            Call::RequestDiscovery(0),
            Call::Poll(RECOVERY_POLL),
        ]
    );
}

#[test]
fn discovery_creates_and_paints_every_selected_monitor_without_restart() {
    let mut runtime = runtime(Monitors::All);
    take(&mut runtime);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Create(key(0, 1))));
    assert!(calls.contains(&Call::Create(key(0, 2))));
    assert_eq!(paints(&calls), 2);
    assert_eq!(
        runtime.state().overlay_state(key(0, 2)),
        OverlayState::Visible
    );
    let diagnostics = runtime.diagnostics();
    assert!(diagnostics.taskbars.iter().all(|t| t.reason.is_none()));
}

#[test]
fn primary_mode_paints_only_the_primary_and_explains_the_other() {
    let mut runtime = runtime(Monitors::Primary);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    assert!(runtime.platform.overlays.contains(&key(0, 1)));
    assert!(!runtime.platform.overlays.contains(&key(0, 2)));
    let secondary = &runtime.diagnostics().taskbars[1];
    assert_eq!(
        secondary.state,
        OverlayState::Hidden(clock_core::HiddenReason::NotSelected)
    );
    assert_eq!(secondary.reason, Some(Reason::NotShown));
}

#[test]
fn timer_takes_one_fresh_snapshot_and_repaints_only_changed_text() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    // Same minute: nothing changes visually but the one-shot is re-armed.
    runtime.platform.now = wall("2026-10-14T12:00:59+00:00");
    runtime.handle(Input::Timer);
    let calls = take(&mut runtime);
    assert_eq!(paints(&calls), 0);
    assert_eq!(calls, vec![Call::Timer(Duration::from_secs(1))]);
    runtime.platform.now = wall("2026-10-14T12:01:00+00:00");
    runtime.handle(Input::Timer);
    let calls = take(&mut runtime);
    assert_eq!(paints(&calls), 2);
    assert!(calls.contains(&Call::Timer(Duration::from_secs(60))));
}

#[test]
fn clock_changes_and_resume_take_fresh_time_instead_of_extrapolating() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    // Manual change backwards by a day (also covers time zone / DST edits).
    runtime.platform.now = wall("2026-10-13T08:15:00+01:00");
    runtime.handle(Input::Signal(Signal::TimeChanged));
    let calls = take(&mut runtime);
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, Call::Paint(_, lines) if lines[0] == "08:15"))
    );
    assert!(calls.contains(&Call::Timer(Duration::from_secs(60))));
    // Resume: time, then topology (after the settle window), appearance and shell.
    runtime.platform.now = wall("2026-10-14T09:00:00+02:00");
    runtime.handle(Input::Signal(Signal::Resumed));
    let calls = take(&mut runtime);
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, Call::Paint(_, lines) if lines[0] == "09:00"))
    );
    assert!(
        requests(&calls).is_empty(),
        "topology waits for the settle window"
    );
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
}

#[test]
fn topology_bursts_settle_into_one_discovery_and_follow_up_after_an_in_flight_one() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    for _ in 0..5 {
        runtime.handle(Input::Signal(Signal::TopologyChanged));
    }
    assert!(requests(&take(&mut runtime)).is_empty());
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    // Another change while that discovery is running requires a second refresh,
    // because the in-flight answer may predate it.
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    assert!(runtime.platform.overlays.contains(&key(0, 2)));
}

#[test]
fn taskbar_created_replaces_the_generation_and_rejects_old_discovery_results() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    runtime.platform.shell = shell(77, 5);
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Destroy(key(0, 1))));
    assert!(calls.contains(&Call::Destroy(key(0, 2))));
    assert_eq!(requests(&calls), vec![1]);
    assert!(calls.contains(&Call::ShellChanged(shell(77, 5))));
    assert!(runtime.platform.overlays.is_empty());
    // A late result from the old Explorer must not resurrect anything.
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    assert!(
        take(&mut runtime)
            .iter()
            .all(|c| !matches!(c, Call::Create(_)))
    );
    assert!(runtime.platform.overlays.is_empty());
    runtime.platform.shell = shell(77, 5);
    discover(&mut runtime, 1, vec![bar(1, 1, true), bar(1, 2, true)]);
    assert!(runtime.platform.overlays.contains(&key(1, 1)));
    assert!(runtime.platform.overlays.contains(&key(1, 2)));
}

#[test]
fn a_reused_pid_with_a_new_creation_time_is_a_new_shell() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.platform.shell = shell(10, 999);
    advance(&mut runtime, RECOVERY_POLL);
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Destroy(key(0, 1))));
    assert_eq!(requests(&calls), vec![1]);
}

#[test]
fn a_missing_explorer_removes_overlays_and_recovers_when_it_returns() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.platform.shell = None;
    advance(&mut runtime, RECOVERY_POLL);
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Destroy(key(0, 1))));
    assert_eq!(requests(&calls), vec![1]);
    // No Explorer: an empty batch is legitimate and not retried as a failure.
    discover(&mut runtime, 1, vec![]);
    assert_eq!(runtime.diagnostics().consecutive_failures, 0);
    runtime.platform.shell = shell(88, 9);
    advance(&mut runtime, RECOVERY_POLL);
    assert_eq!(requests(&take(&mut runtime)), vec![2]);
    discover(&mut runtime, 2, vec![bar(2, 1, true)]);
    assert!(runtime.platform.overlays.contains(&key(2, 1)));
}

#[test]
fn a_result_for_a_replaced_shell_is_rejected_even_if_the_generation_matches() {
    let mut runtime = runtime(Monitors::All);
    take(&mut runtime);
    runtime.platform.shell = shell(10, 1);
    let input = Input::Discovery(DiscoveryReport {
        inspections: BTreeMap::new(),
        generation: ShellGeneration(0),
        shell: shell(4, 4), // helper saw some other Explorer
        outcome: Ok(vec![bar(0, 1, true)]),
    });
    runtime.handle(input);
    assert!(runtime.platform.overlays.is_empty());
    assert!(matches!(
        runtime.diagnostics().last_discovery_failure,
        Some(DiscoveryFailure::Rejected(_))
    ));
}

#[test]
fn failed_discovery_fails_closed_then_retries_with_bounded_backoff() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    // Topology refresh whose helper hits the deadline.
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    take(&mut runtime);
    let fail = |runtime: &mut Runtime<Fake>, failure| {
        let generation = runtime.state().generation().0;
        runtime.handle(Input::Discovery(DiscoveryReport {
            inspections: BTreeMap::new(),
            generation: ShellGeneration(generation),
            shell: runtime.shell,
            outcome: Err(failure),
        }));
    };
    fail(&mut runtime, DiscoveryFailure::Deadline);
    let calls = take(&mut runtime);
    assert!(
        calls.contains(&Call::Destroy(key(0, 1))),
        "partial output is discarded"
    );
    assert!(runtime.platform.overlays.is_empty());
    // First retry after 2 s, then 4 s, 8 s ... capped at 60 s.
    let mut waits = Vec::new();
    for _ in 0..8 {
        let before = runtime.platform.mono;
        loop {
            advance(&mut runtime, Duration::from_millis(500));
            if !requests(&take(&mut runtime)).is_empty() {
                break;
            }
        }
        waits.push((runtime.platform.mono - before).as_secs_f32());
        fail(&mut runtime, DiscoveryFailure::HelperExit(Some(1)));
        take(&mut runtime);
    }
    assert_eq!(runtime.diagnostics().consecutive_failures, 9);
    assert!(waits[0] >= 2.0 && waits[0] < 2.6, "{waits:?}");
    assert!(waits[1] >= 4.0 && waits[1] < 4.6, "{waits:?}");
    assert!(waits[2] >= 8.0 && waits[2] < 8.6, "{waits:?}");
    assert!(waits.iter().all(|w| *w <= 60.6), "{waits:?}");
    assert!(waits[7] >= 60.0, "backoff reaches its cap: {waits:?}");
    // Recovery clears the failure state and restores the overlay.
    let generation = runtime.state().generation().0;
    loop {
        advance(&mut runtime, Duration::from_millis(500));
        if !requests(&take(&mut runtime)).is_empty() {
            break;
        }
    }
    discover(&mut runtime, generation, vec![bar(generation, 1, true)]);
    assert_eq!(runtime.diagnostics().consecutive_failures, 0);
    assert!(runtime.platform.overlays.contains(&key(generation, 1)));
}

#[test]
fn a_failed_helper_teardown_holds_discovery_without_further_requests() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    take(&mut runtime);
    runtime.handle(Input::Discovery(DiscoveryReport {
        inspections: BTreeMap::new(),
        generation: ShellGeneration(0),
        shell: runtime.shell,
        outcome: Err(DiscoveryFailure::TeardownFailed),
    }));
    assert!(runtime.diagnostics().discovery_disabled);
    assert!(
        runtime.platform.overlays.is_empty(),
        "native clock restored"
    );
    take(&mut runtime);
    // No signal or poll can start another helper, but Explorer loss still
    // resolves the reducer without one.
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    for _ in 0..10 {
        advance(&mut runtime, Duration::from_secs(30));
    }
    runtime.platform.shell = shell(5, 5);
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    assert!(requests(&take(&mut runtime)).is_empty());
}

#[test]
fn discovery_resumes_with_backoff_once_a_slow_helper_has_stopped() {
    let mut runtime = runtime(Monitors::All);
    // Explorer is replaced while on hold, so the reports carry an old generation.
    fail_discovery(&mut runtime, DiscoveryFailure::TeardownFailed);
    take(&mut runtime);
    runtime.platform.shell = shell(5, 5);
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    advance(&mut runtime, RETRY_CAP);
    assert!(requests(&take(&mut runtime)).is_empty());
    let delayed = || {
        Input::Discovery(DiscoveryReport {
            inspections: BTreeMap::new(),
            generation: ShellGeneration(0),
            shell: None,
            outcome: Err(DiscoveryFailure::TeardownDelayed),
        })
    };
    runtime.handle(delayed());
    assert!(!runtime.diagnostics().discovery_disabled);
    assert!(requests(&take(&mut runtime)).is_empty(), "not at once");
    advance(&mut runtime, RECOVERY_POLL);
    assert_eq!(requests(&take(&mut runtime)), vec![1]);
    // Slow again: the wait doubles.
    fail_discovery(&mut runtime, DiscoveryFailure::TeardownFailed);
    runtime.handle(delayed());
    advance(&mut runtime, RECOVERY_POLL);
    assert!(requests(&take(&mut runtime)).is_empty());
    advance(&mut runtime, RECOVERY_POLL);
    assert_eq!(requests(&take(&mut runtime)), vec![1]);
    discover(&mut runtime, 1, vec![bar(1, 1, true)]);
    assert_eq!(runtime.platform.overlays.len(), 1);
    assert_eq!(runtime.diagnostics().last_discovery_failure, None);
}

#[test]
fn teardown_failure_for_a_superseded_generation_still_releases_the_reducer() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.platform.shell = shell(5, 5);
    runtime.handle(Input::Signal(Signal::TaskbarCreated)); // generation 1 requested
    take(&mut runtime);
    // The worker could not reap generation 0's helper in time.
    runtime.handle(Input::Discovery(DiscoveryReport {
        inspections: BTreeMap::new(),
        generation: ShellGeneration(0),
        shell: None,
        outcome: Err(DiscoveryFailure::TeardownFailed),
    }));
    assert!(runtime.diagnostics().discovery_disabled);
    // The outstanding generation-1 request was answered locally: a later
    // Explorer loss therefore starts no helper and still completes cleanly.
    runtime.platform.shell = shell(6, 6);
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    assert!(requests(&take(&mut runtime)).is_empty());
    assert!(runtime.platform.overlays.is_empty());
}

#[test]
fn an_empty_batch_with_a_running_shell_is_retried_not_trusted() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![]);
    assert_eq!(
        runtime.diagnostics().last_discovery_failure,
        Some(DiscoveryFailure::NoTaskbar)
    );
    take(&mut runtime);
    advance(&mut runtime, RECOVERY_POLL);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
}

#[test]
fn auto_hide_hides_and_restores_each_monitor_independently() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    let sliding = Observation {
        rect: Some(rect(0, 1070, 1920, 48)),
        ..runtime.platform.observe(&bar(0, 1, true))
    };
    runtime.platform.observations.insert(1, sliding);
    runtime.handle(Input::Signal(Signal::Shell(ShellEvent::TaskbarChanged)));
    let calls = take(&mut runtime);
    assert_eq!(
        calls,
        vec![
            Call::Hide(key(0, 1)),
            Call::Poll(crate::events::TRANSITION_POLL)
        ]
    );
    assert_eq!(
        runtime.state().overlay_state(key(0, 2)),
        OverlayState::Visible
    );
    // The slide finishes: shown again, which needs a repaint of the hidden window.
    runtime.platform.observations.remove(&1);
    advance(&mut runtime, Duration::from_millis(100));
    let calls = take(&mut runtime);
    assert_eq!(paints(&calls), 1);
    assert!(!calls.iter().any(|c| matches!(c, Call::Create(_))));
}

#[test]
fn transition_polling_is_short_and_bounded() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.handle(Input::Signal(Signal::Shell(ShellEvent::TaskbarChanged)));
    assert!(take(&mut runtime).contains(&Call::Poll(crate::events::TRANSITION_POLL)));
    // Nothing changes: after two stable polls the cadence relaxes to two seconds.
    let mut delays = Vec::new();
    for _ in 0..4 {
        advance(&mut runtime, Duration::from_millis(100));
        delays.extend(take(&mut runtime).into_iter().filter_map(|c| match c {
            Call::Poll(d) => Some(d),
            _ => None,
        }));
    }
    assert_eq!(*delays.last().unwrap(), RECOVERY_POLL, "{delays:?}");
    assert!(delays.contains(&crate::events::TRANSITION_POLL));
}

#[test]
fn clock_ticks_cannot_postpone_the_recovery_poll() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    for second in 1..30 {
        runtime.platform.now = wall(&format!("2026-10-14T12:00:{second:02}+00:00"));
        runtime.handle(Input::Timer);
    }
    assert!(
        take(&mut runtime)
            .iter()
            .all(|c| !matches!(c, Call::Poll(_))),
        "the armed poll timer is reused"
    );
}

#[test]
fn parked_discovery_recovers_both_displays_as_they_reveal_independently() {
    let mut runtime = runtime(Monitors::All);
    let parked = |id| {
        let mut snapshot = bar(0, id, false);
        snapshot.taskbar_rect = rect(snapshot.monitor_rect.left(), 1078, 1920, 48);
        snapshot
    };
    discover(&mut runtime, 0, vec![parked(1), parked(2)]);
    assert!(runtime.platform.overlays.is_empty());
    assert!(
        runtime
            .reported
            .values()
            .all(|r| r.0 == TaskbarVisibility::Hidden)
    );
    take(&mut runtime);

    // Primary reveals while secondary remains parked; only primary is measured.
    let primary = runtime.platform.observe(&bar(0, 1, true));
    runtime.platform.observations.insert(1, primary);
    runtime.handle(Input::Signal(Signal::Shell(ShellEvent::TaskbarChanged)));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    discover(&mut runtime, 0, vec![bar(0, 1, true), parked(2)]);
    assert!(runtime.platform.overlays.contains(&key(0, 1)));
    assert!(!runtime.platform.overlays.contains(&key(0, 2)));
    take(&mut runtime);

    // No event is required for the secondary: recovery polling sees its reveal.
    let secondary = runtime.platform.observe(&bar(0, 2, true));
    runtime.platform.observations.insert(2, secondary);
    advance(&mut runtime, RECOVERY_POLL);
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    assert_eq!(runtime.platform.overlays.len(), 2);
    assert_eq!(
        runtime.state().overlay_state(key(0, 2)),
        OverlayState::Visible
    );
}

#[test]
fn an_unverified_clock_is_remeasured_on_reveal_even_with_unchanged_bounds() {
    let mut runtime = runtime(Monitors::All);
    let mut hidden = bar(0, 2, false);
    hidden.visibility = TaskbarVisibility::Hidden;
    let observation = runtime.platform.observe(&hidden);
    runtime.platform.observations.insert(
        2,
        Observation {
            visible: false,
            ..observation
        },
    );
    discover(&mut runtime, 0, vec![hidden]);
    take(&mut runtime);
    runtime.platform.observations.remove(&2);
    runtime.handle(Input::Signal(Signal::Shell(ShellEvent::TaskbarChanged)));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    discover(&mut runtime, 0, vec![bar(0, 2, true)]);
    assert_eq!(
        runtime.state().overlay_state(key(0, 2)),
        OverlayState::Visible
    );
}

#[test]
fn late_secondary_taskbar_after_explorer_restart_is_discovered_without_an_event() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    discover(&mut runtime, 1, vec![bar(1, 1, true)]);
    take(&mut runtime);
    runtime.platform.inventory_changed = true;
    advance(&mut runtime, RECOVERY_POLL);
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![1]);
    runtime.platform.inventory_changed = false;
    discover(&mut runtime, 1, vec![bar(1, 1, true), bar(1, 2, true)]);
    assert_eq!(runtime.platform.overlays.len(), 2);
    take(&mut runtime);
    for _ in 0..4 {
        advance(&mut runtime, RECOVERY_POLL);
    }
    assert!(requests(&take(&mut runtime)).is_empty());
}

#[test]
fn visible_unverified_clock_after_explorer_startup_recovers_without_an_event() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    discover(&mut runtime, 1, vec![bar(1, 1, true), bar(1, 2, false)]);
    take(&mut runtime);
    advance(&mut runtime, RECOVERY_POLL);
    assert_eq!(requests(&take(&mut runtime)), vec![1]);
    discover(&mut runtime, 1, vec![bar(1, 1, true), bar(1, 2, true)]);
    assert_eq!(
        runtime.state().overlay_state(key(1, 2)),
        OverlayState::Visible
    );
    assert!(runtime.unverified_retry.due.is_none());
    take(&mut runtime);
    for _ in 0..5 {
        advance(&mut runtime, RECOVERY_POLL);
    }
    assert!(requests(&take(&mut runtime)).is_empty());
}

#[test]
fn fatal_worker_shutdown_cancels_a_pending_unverified_retry() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, false)]);
    assert!(runtime.unverified_retry.due.is_some());
    runtime.topology_changed();
    advance(&mut runtime, TOPOLOGY_SETTLE);
    runtime.handle(Input::Discovery(DiscoveryReport {
        inspections: BTreeMap::new(),
        generation: ShellGeneration(0),
        shell: runtime.shell,
        outcome: Err(DiscoveryFailure::TeardownFailed),
    }));
    assert!(runtime.unverified_retry.due.is_none());
    take(&mut runtime);
    advance(&mut runtime, RETRY_CAP);
    let calls = take(&mut runtime);
    assert!(requests(&calls).is_empty());
    assert!(calls.contains(&Call::Poll(RECOVERY_POLL)));
}

#[test]
fn unsupported_visible_clocks_have_only_four_settling_retries() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, false)]);
    take(&mut runtime);
    for attempt in 0..UNVERIFIED_RETRIES {
        let delay = RECOVERY_POLL * (1 << attempt);
        let due = runtime.unverified_retry.due.unwrap();
        assert_eq!(due - runtime.platform.mono, delay);
        advance(&mut runtime, delay);
        assert_eq!(requests(&take(&mut runtime)), vec![0]);
        discover(&mut runtime, 0, vec![bar(0, 1, false)]);
        assert!(runtime.platform.overlays.is_empty());
        take(&mut runtime);
    }
    assert!(runtime.unverified_retry.due.is_none());
    for _ in 0..5 {
        advance(&mut runtime, RETRY_CAP);
    }
    assert!(requests(&take(&mut runtime)).is_empty());
}

#[test]
fn parked_or_unselected_unverified_clocks_do_not_start_settling_retries() {
    let mut runtime = runtime(Monitors::Primary);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, false)]);
    assert!(runtime.unverified_retry.due.is_none());
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    let mut parked = bar(0, 1, false);
    parked.taskbar_rect = rect(0, 1078, 1920, 48);
    discover(&mut runtime, 0, vec![parked]);
    assert!(runtime.unverified_retry.due.is_none());
}

#[test]
fn inventory_mismatch_after_failed_discovery_respects_backoff() {
    let mut runtime = runtime(Monitors::All);
    runtime.platform.inventory_changed = true;
    for attempt in 0..3 {
        runtime.handle(Input::Discovery(DiscoveryReport {
            inspections: BTreeMap::new(),
            generation: ShellGeneration(0),
            shell: runtime.shell,
            outcome: Err(DiscoveryFailure::Deadline),
        }));
        take(&mut runtime);
        let due = runtime.retry.due.unwrap();
        advance(&mut runtime, TOPOLOGY_SETTLE);
        assert!(requests(&take(&mut runtime)).is_empty());
        assert_eq!(runtime.retry.due, Some(due));
        runtime.platform.mono = due;
        runtime.handle(Input::Poll);
        assert_eq!(requests(&take(&mut runtime)), vec![0], "attempt {attempt}");
        assert!(runtime.settle_due.is_none());
    }
}

#[test]
fn dpi_change_hides_old_cover_before_discovery_finishes() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    let old = runtime.platform.observe(&bar(0, 2, true));
    runtime
        .platform
        .observations
        .insert(2, Observation { dpi: 96, ..old });
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    assert!(take(&mut runtime).contains(&Call::Destroy(key(0, 2))));
    assert_eq!(
        runtime.state().overlay_state(key(0, 1)),
        OverlayState::Visible
    );
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    let mut scaled = bar(0, 2, true);
    scaled.dpi = 96;
    discover(&mut runtime, 0, vec![bar(0, 1, true), scaled]);
    assert_eq!(
        runtime.state().overlay_state(key(0, 2)),
        OverlayState::Visible
    );
}

#[test]
fn a_moved_or_resized_taskbar_triggers_one_rediscovery_not_a_loop() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    let moved = Observation {
        rect: Some(rect(0, 1000, 1920, 80)),
        ..runtime.platform.observe(&bar(0, 1, true))
    };
    runtime.platform.observations.insert(1, moved);
    advance(&mut runtime, RECOVERY_POLL);
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    // Discovery returns the same snapshot (the shell still reports the odd rect):
    // the same rectangle must not cause another request.
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    for _ in 0..5 {
        advance(&mut runtime, RECOVERY_POLL);
    }
    assert!(requests(&take(&mut runtime)).is_empty());
    // A *different* odd rectangle is a new fact.
    let again = Observation {
        rect: Some(rect(0, 990, 1920, 90)),
        ..moved
    };
    runtime.platform.observations.insert(1, again);
    advance(&mut runtime, RECOVERY_POLL);
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
}

#[test]
fn a_tray_relayout_rediscovers_once_and_keeps_the_overlay_meanwhile() {
    // 26300.9711: enabling do-not-disturb adds a bell button right of the clock
    // and moves the clock left inside an unmoved taskbar (#46).
    let mut runtime = runtime(Monitors::All);
    let base = runtime.platform.observe(&bar(0, 1, true));
    let tray = |left| Observation {
        tray: Some(rect(left, 0, 1920 - left, 80)),
        ..base
    };
    runtime.platform.observations.insert(1, tray(1255));
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);

    runtime.platform.observations.insert(1, tray(1220));
    advance(&mut runtime, RECOVERY_POLL);
    let calls = take(&mut runtime);
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, Call::Hide(_) | Call::Destroy(_)))
    );
    assert_eq!(
        runtime.state().overlay_state(key(0, 1)),
        OverlayState::Visible
    );
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);

    // The request recorded the new layout: no loop while it stays that way.
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    for _ in 0..5 {
        advance(&mut runtime, RECOVERY_POLL);
    }
    assert!(requests(&take(&mut runtime)).is_empty());

    // Turning do-not-disturb off again is another move.
    runtime.platform.observations.insert(1, tray(1255));
    advance(&mut runtime, RECOVERY_POLL);
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
}

#[test]
fn a_tray_change_during_discovery_asks_again_afterwards() {
    let mut runtime = runtime(Monitors::All);
    let base = runtime.platform.observe(&bar(0, 1, true));
    let tray = |left| Observation {
        tray: Some(rect(left, 0, 1920 - left, 80)),
        ..base
    };
    runtime.platform.observations.insert(1, tray(1255));
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    // The layout changes while the helper runs; its answer may predate that.
    runtime.platform.observations.insert(1, tray(1220));
    advance(&mut runtime, RECOVERY_POLL);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
}

#[test]
fn a_dpi_change_or_unplugged_monitor_rediscovers() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    let unplugged = Observation::GONE;
    runtime.platform.observations.insert(2, unplugged);
    advance(&mut runtime, RECOVERY_POLL);
    assert!(take(&mut runtime).contains(&Call::Destroy(key(0, 2))));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    // The new batch drops the removed monitor; its overlay was already released.
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    assert!(!runtime.platform.overlays.contains(&key(0, 2)));
    // Primary swap: the other taskbar becomes primary under "primary only".
    runtime.handle(Input::Preferences(prefs(Monitors::Primary)));
    let mut swapped_secondary = bar(0, 2, true);
    swapped_secondary.primary = true;
    let mut former_primary = bar(0, 1, true);
    former_primary.primary = false;
    runtime.platform.observations.remove(&2); // monitor is attached again
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    take(&mut runtime);
    discover(&mut runtime, 0, vec![former_primary, swapped_secondary]);
    assert_eq!(
        runtime.state().overlay_state(key(0, 2)),
        OverlayState::Visible
    );
    assert_eq!(
        runtime.state().overlay_state(key(0, 1)),
        OverlayState::Hidden(clock_core::HiddenReason::NotSelected)
    );
}

#[test]
fn fullscreen_hides_only_the_covered_monitor_and_restores_it() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    let covered = Observation {
        fullscreen: true,
        ..runtime.platform.observe(&bar(0, 2, true))
    };
    runtime.platform.observations.insert(2, covered);
    runtime.handle(Input::Signal(Signal::Shell(ShellEvent::ForegroundChanged)));
    assert_eq!(take(&mut runtime), vec![Call::Hide(key(0, 2))]);
    assert_eq!(
        runtime.state().overlay_state(key(0, 1)),
        OverlayState::Visible
    );
    runtime.platform.observations.remove(&2);
    runtime.handle(Input::Signal(Signal::Shell(ShellEvent::ForegroundChanged)));
    assert_eq!(paints(&take(&mut runtime)), 1);
}

#[test]
fn a_new_taskbar_that_starts_under_a_fullscreen_window_is_hidden_immediately() {
    let mut runtime = runtime(Monitors::All);
    runtime.platform.observations.insert(
        1,
        Observation {
            fullscreen: true,
            exists: true,
            visible: true,
            rect: Some(bar(0, 1, true).taskbar_rect),
            dpi: 96,
            monitor_rect: Some(bar(0, 1, true).monitor_rect),
            tray: None,
        },
    );
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    assert_eq!(
        runtime.state().overlay_state(key(0, 1)),
        OverlayState::Hidden(clock_core::HiddenReason::Fullscreen)
    );
}

#[test]
fn lock_hides_and_unlock_refreshes_time_and_discovery_before_showing() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.handle(Input::Signal(Signal::SessionLocked));
    assert_eq!(
        take(&mut runtime),
        vec![Call::Hide(key(0, 1)), Call::Poll(LOCKED_POLL)]
    );
    runtime.platform.now = wall("2026-10-14T18:30:00+00:00");
    runtime.handle(Input::Signal(Signal::SessionUnlocked));
    let calls = take(&mut runtime);
    assert_eq!(requests(&calls), vec![0]);
    assert_eq!(paints(&calls), 0, "no pre-lock geometry is shown");
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    let calls = take(&mut runtime);
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, Call::Paint(_, lines) if lines[0] == "18:30"))
    );
}

/// The waits asked for, clock timer first.
fn waits(calls: &[Call]) -> (Vec<Duration>, Vec<Duration>) {
    let mut waits = (Vec::new(), Vec::new());
    for call in calls {
        match call {
            Call::Timer(delay) => waits.0.push(*delay),
            Call::Poll(delay) => waits.1.push(*delay),
            _ => {}
        }
    }
    waits
}

/// A clock with seconds behind the lock screen, its last armed tick and poll done.
fn locked() -> Runtime<Fake> {
    let format = Preferences {
        format: "%H:%M:%S".into(),
        ..Preferences::default()
    };
    let mut runtime = Runtime::new(Fake::new(), format.validate().unwrap());
    runtime.start();
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.platform.user_away = true;
    runtime.handle(Input::Signal(Signal::SessionLocked));
    advance(&mut runtime, LOCKED_POLL);
    take(&mut runtime);
    runtime
}

/// After `runtime` was unlocked: both timers run at once and the clock is right.
#[track_caller]
fn assert_back(runtime: &mut Runtime<Fake>, generation: u64) {
    let calls = take(runtime);
    let (ticks, polls) = waits(&calls);
    assert_eq!(ticks.last(), Some(&Duration::from_secs(1)));
    assert!(polls.last().is_some_and(|delay| *delay <= RECOVERY_POLL));
    assert_eq!(requests(&calls).last(), Some(&generation));
    assert_eq!(paints(&calls), 0, "no pre-lock geometry is shown");
    discover(runtime, generation, vec![bar(generation, 1, true)]);
    assert!(take(runtime).contains(&Call::Paint(
        key(generation, 1),
        vec!["18:30:07".to_owned()]
    )));
}

#[test]
fn a_locked_session_only_polls_and_only_once_a_minute() {
    let mut runtime = locked();
    runtime.handle(Input::Timer);
    runtime.handle(Input::Signal(Signal::TimeChanged));
    runtime.handle(Input::Signal(Signal::Shell(ShellEvent::TaskbarChanged)));
    assert_eq!(waits(&take(&mut runtime)), (vec![], vec![]));
    advance(&mut runtime, LOCKED_POLL);
    assert_eq!(waits(&take(&mut runtime)), (vec![], vec![LOCKED_POLL]));

    // Work that is due keeps its own, shorter wait.
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    assert_eq!(waits(&take(&mut runtime)).1, [TOPOLOGY_SETTLE]);
}

#[test]
fn unlocking_starts_both_timers_whatever_happened_meanwhile() {
    type Meanwhile = (&'static str, u64, fn(&mut Runtime<Fake>));
    let cases: [Meanwhile; 5] = [
        ("nothing", 0, |_| {}),
        (
            "sleep: the poll looks overdue, but its timer slept too",
            0,
            |r| {
                r.platform.mono += Duration::from_secs(3600);
            },
        ),
        ("sleep with a notice", 0, |r| {
            r.handle(Input::Signal(Signal::Suspended));
            r.platform.mono += Duration::from_secs(3600);
            r.handle(Input::Signal(Signal::Resumed));
            assert_eq!(waits(&take(r)), (vec![], vec![TOPOLOGY_SETTLE]));
        }),
        ("another Explorer, unannounced", 1, |r| {
            r.platform.shell = shell(11, 2);
        }),
        ("another Explorer, announced", 1, |r| {
            r.platform.shell = shell(11, 2);
            r.handle(Input::Signal(Signal::TaskbarCreated));
        }),
    ];
    for (name, generation, meanwhile) in cases {
        println!("{name}");
        let mut runtime = locked();
        meanwhile(&mut runtime);
        runtime.platform.now = wall("2026-10-14T18:30:07+00:00");
        runtime.platform.user_away = false;
        runtime.handle(Input::Signal(Signal::SessionUnlocked));
        assert_back(&mut runtime, generation);
    }
}

#[test]
fn a_lost_unlock_notice_is_noticed_by_the_poll() {
    let mut runtime = locked();
    runtime.platform.now = wall("2026-10-14T18:30:07+00:00");
    runtime.platform.user_away = false;
    advance(&mut runtime, LOCKED_POLL);
    assert_back(&mut runtime, 0);
    // The notice after all: the clock stays while the taskbars are looked at again.
    runtime.handle(Input::Signal(Signal::SessionUnlocked));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    let calls = take(&mut runtime);
    assert_eq!(requests(&calls), [0]);
    assert!(!calls.contains(&Call::Hide(key(0, 1))));
}

#[test]
fn an_unlock_without_a_known_lock_does_not_wait_out_the_backoff() {
    let mut runtime = runtime(Monitors::All);
    for _ in 0..8 {
        let failed = Input::Discovery(DiscoveryReport {
            inspections: BTreeMap::new(),
            generation: ShellGeneration(0),
            shell: runtime.shell,
            outcome: Err(DiscoveryFailure::Deadline),
        });
        runtime.handle(failed);
        advance(&mut runtime, RETRY_CAP);
    }
    take(&mut runtime);
    runtime.handle(Input::Discovery(DiscoveryReport {
        inspections: BTreeMap::new(),
        generation: ShellGeneration(0),
        shell: runtime.shell,
        outcome: Err(DiscoveryFailure::Deadline),
    }));
    runtime.handle(Input::Signal(Signal::SessionUnlocked));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), [0]);
}

#[test]
fn appearance_changes_repaint_live_and_unrelated_setting_changes_do_not() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
    assert_eq!(paints(&take(&mut runtime)), 0, "same appearance");
    runtime.platform.appearance = SystemAppearance::Dark;
    runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
    assert_eq!(paints(&take(&mut runtime)), 1);
    for background in [
        crate::theme::Rgb::new(12, 34, 56),
        crate::theme::Rgb::new(78, 90, 12),
    ] {
        runtime.platform.appearance = SystemAppearance::Accent { background };
        runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
        assert_eq!(paints(&take(&mut runtime)), 1, "accent change");
        runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
        assert_eq!(paints(&take(&mut runtime)), 0, "unchanged accent");
    }
    runtime.platform.font_changed = true;
    runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
    assert_eq!(paints(&take(&mut runtime)), 1, "system font change");
}

#[test]
fn preference_changes_apply_to_the_running_clock() {
    let mut runtime = runtime(Monitors::Primary);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    let format = Preferences {
        format: "%Y".into(),
        monitors: Monitors::All,
        ..Preferences::default()
    }
    .validate()
    .unwrap();
    runtime.handle(Input::Preferences(format));
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Create(key(0, 2))), "all monitors");
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, Call::Paint(_, lines) if lines == &vec!["2026".to_string()]))
    );
    assert_eq!(runtime.worst_case.fingerprint(), {
        WorstCase::for_format(runtime.state().preferences().format()).fingerprint()
    });
}

#[test]
fn overflow_and_render_failure_hide_only_the_affected_overlay_with_a_reason() {
    let mut runtime = runtime(Monitors::All);
    let overflow = Overflow {
        required: PixelSize {
            width: 140,
            height: 40,
        },
        available: PixelSize {
            width: 100,
            height: 48,
        },
    };
    runtime
        .platform
        .paint_result
        .insert(2, PaintResult::Overflow(overflow));
    runtime
        .platform
        .paint_result
        .insert(3, PaintResult::Failed("device lost".into()));
    let mut third = bar(0, 1, true);
    third.key.id = TaskbarId(3);
    third.primary = false;
    discover(
        &mut runtime,
        0,
        vec![bar(0, 1, true), bar(0, 2, true), third],
    );
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Hide(key(0, 2))));
    assert!(calls.contains(&Call::Hide(key(0, 3))));
    assert!(!calls.contains(&Call::Hide(key(0, 1))));
    let diagnostics = runtime.diagnostics();
    assert_eq!(diagnostics.taskbars[0].reason, None);
    assert_eq!(
        diagnostics.taskbars[1].reason,
        Some(Reason::Overflow(overflow))
    );
    assert_eq!(
        diagnostics.taskbars[2].reason,
        Some(Reason::RenderFailed("device lost".into()))
    );
    // Fixing the cause (shorter text) clears the reason on the next paint.
    runtime.platform.paint_result.clear();
    runtime.handle(Input::Preferences(
        Preferences {
            format: "%H".into(),
            monitors: Monitors::All,
            ..Preferences::default()
        }
        .validate()
        .unwrap(),
    ));
    assert!(
        runtime
            .diagnostics()
            .taskbars
            .iter()
            .all(|t| t.reason.is_none())
    );
}

#[test]
fn transient_overflow_recovers_without_a_text_change_or_another_apply() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    let overflow = Overflow {
        required: PixelSize {
            width: 70,
            height: 16,
        },
        available: PixelSize {
            width: 1,
            height: 48,
        },
    };
    runtime
        .platform
        .paint_result
        .insert(1, PaintResult::Overflow(overflow));
    runtime.handle(Input::Preferences(
        Preferences {
            format: "%g%V.%u".into(),
            monitors: Monitors::All,
            ..Preferences::default()
        }
        .validate()
        .unwrap(),
    ));
    assert_eq!(
        runtime.diagnostics().taskbars[0].reason,
        Some(Reason::Overflow(overflow))
    );
    take(&mut runtime);
    runtime.platform.paint_result.clear();
    // ISO week text stays identical across ticks and rediscovery. Neither
    // causes the reducer to repaint a frame it already considers painted.
    runtime.handle(Input::Timer);
    assert_eq!(paints(&take(&mut runtime)), 0);
    advance(&mut runtime, RECOVERY_POLL);
    let calls = take(&mut runtime);
    assert_eq!(paints(&calls), 1, "retry only the affected taskbar");
    assert!(
        calls
            .iter()
            .any(|call| matches!(call, Call::Paint(k, _) if *k == key(0, 1)))
    );
    assert!(
        runtime
            .diagnostics()
            .taskbars
            .iter()
            .all(|bar| bar.reason.is_none())
    );
}

#[test]
fn persistent_overflow_retries_are_bounded_and_respect_visibility() {
    for hidden in [
        Event::SetPaused(true),
        Event::SessionLocked,
        Event::FullscreenChanged {
            key: key(0, 1),
            fullscreen: true,
        },
        Event::VisibilityChanged {
            key: key(0, 1),
            visibility: TaskbarVisibility::Hidden,
        },
        Event::VisibilityChanged {
            key: key(0, 1),
            visibility: TaskbarVisibility::Unknown,
        },
    ] {
        let mut runtime = runtime(Monitors::All);
        runtime.platform.paint_result.insert(
            1,
            PaintResult::Overflow(Overflow {
                required: PixelSize {
                    width: 140,
                    height: 16,
                },
                available: PixelSize {
                    width: 100,
                    height: 48,
                },
            }),
        );
        discover(&mut runtime, 0, vec![bar(0, 1, true)]);
        take(&mut runtime);
        advance(&mut runtime, RECOVERY_POLL);
        assert_eq!(paints(&take(&mut runtime)), 1);
        advance(&mut runtime, Duration::from_millis(100));
        assert_eq!(paints(&take(&mut runtime)), 0, "fast transition poll");
        advance(&mut runtime, RECOVERY_POLL);
        assert_eq!(
            paints(&take(&mut runtime)),
            1,
            "persistent overflow is retried"
        );
        assert!(matches!(
            runtime.diagnostics().taskbars[0].reason,
            Some(Reason::Overflow(_))
        ));
        runtime.dispatch(hidden);
        take(&mut runtime);
        // Exercise the retry independently of observation, which would replace
        // a directly scripted visibility event with the fake's live values.
        runtime.retry_overlays(runtime.platform.mono + RECOVERY_POLL);
        assert_eq!(
            paints(&take(&mut runtime)),
            0,
            "ineligible clock stays hidden"
        );
    }
}

#[test]
fn overlay_creation_failure_is_reported_and_hides_the_overlay() {
    let mut runtime = runtime(Monitors::All);
    runtime.platform.create_error = true;
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    assert_eq!(
        runtime.diagnostics().taskbars[0].reason,
        Some(Reason::PlacementFailed("CreateWindowExW failed".into()))
    );
}

#[test]
fn quit_destroys_overlays_stops_the_platform_once_and_ignores_late_input() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    runtime.handle(Input::Quit);
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Destroy(key(0, 1))));
    assert!(calls.contains(&Call::Destroy(key(0, 2))));
    assert_eq!(calls.iter().filter(|c| **c == Call::Stop).count(), 1);
    assert!(runtime.is_finished());
    // Late timers, polls, signals and results are inert: no resurrected overlay.
    runtime.handle(Input::Timer);
    runtime.handle(Input::Poll);
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.handle(Input::Quit);
    assert!(take(&mut runtime).is_empty());
    assert!(runtime.platform.overlays.is_empty());
}

#[test]
fn end_session_quits_like_exit() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.handle(Input::Signal(Signal::EndSession));
    assert!(runtime.is_finished());
    assert!(runtime.platform.overlays.is_empty());
}

#[test]
fn repeated_explorer_failures_never_accumulate_overlays_or_requests() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    let mut live = HashSet::new();
    for round in 1..=50u64 {
        runtime.platform.shell = shell(100 + round as u32, round);
        runtime.handle(Input::Signal(Signal::TaskbarCreated));
        // The previous generation's helper reports late, then the new one answers.
        discover(&mut runtime, round - 1, vec![bar(round - 1, 1, true)]);
        discover(
            &mut runtime,
            round,
            vec![bar(round, 1, true), bar(round, 2, true)],
        );
        live = runtime.platform.overlays.clone();
        assert_eq!(live.len(), 2, "round {round}");
        assert!(live.iter().all(|k| k.generation.0 == round));
    }
    assert_eq!(live.len(), 2);
}

// ---- Clock actions, menu, pause and tray ------------------------------

fn shown(monitors: Monitors) -> Runtime<Fake> {
    let mut runtime = runtime(monitors);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    runtime
}
fn click(runtime: &mut Runtime<Fake>, id: u64) {
    runtime.handle(Input::Action(UserAction::Activate(
        key(0, id),
        ClockSlot::Clock,
    )));
}
fn opens(calls: &[Call]) -> usize {
    calls
        .iter()
        .filter(|c| matches!(c, Call::OpenCalendar(_)))
        .count()
}

#[test]
fn one_click_sends_one_calendar_action_for_the_clicked_taskbar() {
    let mut runtime = shown(Monitors::All);
    click(&mut runtime, 2);
    assert_eq!(take(&mut runtime), vec![Call::OpenCalendar(key(0, 2))]);
}

#[test]
fn a_container_shortcut_handles_clock_clicks_only_while_available() {
    let mut runtime = shown(Monitors::All);
    runtime.platform.container_shortcut = true;
    click(&mut runtime, 1);
    assert_eq!(take(&mut runtime), [Call::ContainerShortcut]);
    click(&mut runtime, 1);
    assert!(take(&mut runtime).is_empty());

    runtime.platform.mono += ACTIVATION_COOLDOWN;
    runtime.handle(Input::Action(UserAction::Notifications(key(0, 1))));
    assert_eq!(take(&mut runtime), [Call::OpenCalendar(key(0, 1))]);

    runtime.platform.container_shortcut = false;
    runtime.platform.mono += ACTIVATION_COOLDOWN;
    click(&mut runtime, 1);
    assert_eq!(take(&mut runtime), [Call::OpenCalendar(key(0, 1))]);
}

#[test]
fn a_launch_click_action_replaces_the_calendar_action() {
    let mut runtime = shown(Monitors::All);
    runtime.handle(Input::Preferences(
        Preferences {
            click_action: ClickAction::Launch("C:\\Tools\\clock.bat".into()),
            monitors: Monitors::All,
            ..Preferences::default()
        }
        .validate()
        .unwrap(),
    ));
    take(&mut runtime);

    // The default shell answer is "unavailable": the click is reported, the
    // calendar is never sent, and the overlays stay (the native clock was not
    // involved in the failed launch).
    click(&mut runtime, 1);
    let calls = take(&mut runtime);
    assert_eq!(calls, vec![Call::Launch("C:\\Tools\\clock.bat".into())]);
    assert!(
        runtime
            .diagnostics()
            .taskbars
            .iter()
            .all(|t| t.reason.is_none())
    );

    // A successful launch consumes the activation cooldown like the calendar does.
    runtime.platform.launch_ok = true;
    runtime.platform.mono += ACTIVATION_COOLDOWN;
    click(&mut runtime, 1);
    assert_eq!(
        take(&mut runtime),
        vec![Call::Launch("C:\\Tools\\clock.bat".into())]
    );
    click(&mut runtime, 1);
    assert!(take(&mut runtime).is_empty(), "the cooldown coalesces");
}

#[test]
fn rapid_repeat_clicks_coalesce_but_a_later_deliberate_click_works() {
    let mut runtime = shown(Monitors::All);
    click(&mut runtime, 1);
    click(&mut runtime, 1);
    click(&mut runtime, 2);
    assert_eq!(opens(&take(&mut runtime)), 1, "double click is one action");
    runtime.platform.mono += ACTIVATION_COOLDOWN;
    click(&mut runtime, 1);
    assert_eq!(opens(&take(&mut runtime)), 1);
}

#[test]
fn a_click_that_is_stale_hidden_or_unknown_does_nothing() {
    let mut runtime = shown(Monitors::Primary);
    // Not shown by design (other monitor), and a key from another generation.
    click(&mut runtime, 2);
    runtime.handle(Input::Action(UserAction::Activate(
        key(7, 1),
        ClockSlot::Clock,
    )));
    assert_eq!(opens(&take(&mut runtime)), 0);

    // Fullscreen hides the overlay; a click queued before that is ignored.
    let mut runtime = shown(Monitors::All);
    runtime.platform.observations.insert(
        1,
        Observation {
            fullscreen: true,
            ..Observation {
                exists: true,
                visible: true,
                rect: Some(bar(0, 1, true).taskbar_rect),
                dpi: 96,
                monitor_rect: Some(bar(0, 1, true).monitor_rect),
                fullscreen: false,
                tray: None,
            }
        },
    );
    runtime.handle(Input::Poll);
    take(&mut runtime);
    click(&mut runtime, 1);
    assert_eq!(opens(&take(&mut runtime)), 0);
}

#[test]
fn held_modifiers_send_nothing_and_do_not_consume_the_cooldown_or_remove_overlays() {
    let mut runtime = shown(Monitors::All);
    runtime.platform.calendar = CalendarOutcome::ModifiersHeld;
    click(&mut runtime, 1);
    // The user lets go: the very next click works immediately.
    runtime.platform.calendar = CalendarOutcome::Sent;
    click(&mut runtime, 1);
    let calls = take(&mut runtime);
    assert_eq!(opens(&calls), 2);
    assert!(!calls.iter().any(|c| matches!(c, Call::Hide(_))));
    assert!(
        runtime
            .diagnostics()
            .taskbars
            .iter()
            .all(|t| t.reason.is_none())
    );
}

#[test]
fn an_unknown_calendar_failure_removes_every_overlay_records_why_and_never_retries() {
    let mut runtime = shown(Monitors::All);
    runtime.platform.calendar = CalendarOutcome::Failed("input blocked".into());
    click(&mut runtime, 1);
    let calls = take(&mut runtime);
    assert_eq!(opens(&calls), 1, "no retry of the failed action");
    assert!(calls.contains(&Call::Hide(key(0, 1))));
    assert!(calls.contains(&Call::Hide(key(0, 2))));
    for taskbar in runtime.diagnostics().taskbars {
        assert_eq!(
            taskbar.reason,
            Some(Reason::ActionFailed("input blocked".into()))
        );
    }
    // Further clicks on a removed overlay do nothing, and ticks do not bring it back.
    click(&mut runtime, 1);
    runtime.platform.now = wall("2026-10-14T12:05:00+00:00");
    runtime.handle(Input::Timer);
    let calls = take(&mut runtime);
    assert_eq!(opens(&calls), 0);
    assert_eq!(paints(&calls), 0);
}

#[test]
fn pause_then_resume_gives_a_failed_overlay_another_chance() {
    let mut runtime = shown(Monitors::All);
    runtime.platform.calendar = CalendarOutcome::Failed("x".into());
    click(&mut runtime, 1);
    take(&mut runtime);
    runtime.platform.menu_choice = Some(MenuCommand::TogglePause);
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    assert!(runtime.diagnostics().paused);
    runtime.platform.mono += ACTIVATION_COOLDOWN;
    runtime.platform.menu_choice = Some(MenuCommand::TogglePause);
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    let calls = take(&mut runtime);
    assert_eq!(paints(&calls), 2, "resume repaints both clocks");
    assert!(
        runtime
            .diagnostics()
            .taskbars
            .iter()
            .all(|t| t.reason.is_none())
    );
}

#[test]
fn the_menu_reports_the_current_mode_and_dispatches_exactly_the_chosen_command() {
    let mut runtime = shown(Monitors::All);
    let at = Some(ScreenPoint { x: -100, y: 1040 });
    runtime.handle(Input::Action(UserAction::ShowMenu(at)));
    assert_eq!(take(&mut runtime), vec![Call::ShowMenu(at, false)]);

    runtime.platform.mono += ACTIVATION_COOLDOWN;
    runtime.platform.menu_choice = Some(MenuCommand::Settings);
    runtime.handle(Input::Action(UserAction::ShowMenu(at)));
    assert_eq!(
        take(&mut runtime),
        vec![Call::ShowMenu(at, false), Call::OpenSettings]
    );
    assert!(!runtime.is_finished());

    runtime.platform.mono += ACTIVATION_COOLDOWN;
    runtime.platform.menu_choice = Some(MenuCommand::WhatsNew);
    runtime.handle(Input::Action(UserAction::ShowMenu(at)));
    assert_eq!(
        take(&mut runtime),
        vec![Call::ShowMenu(at, false), Call::OpenReleaseNotes]
    );
}

#[test]
fn an_update_is_notified_only_with_a_clock_up_and_the_user_there() {
    let mut runtime = runtime(Monitors::All);
    assert!(!runtime.update_notification_due(), "no clock yet");
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    assert!(runtime.update_notification_due());
    runtime.platform.user_away = true;
    assert!(
        !runtime.update_notification_due(),
        "locked before the start"
    );
    runtime.platform.user_away = false;
    runtime.handle(Input::Signal(Signal::SessionLocked));
    assert!(!runtime.update_notification_due());
    runtime.handle(Input::Signal(Signal::SessionUnlocked));
    // Unlocking looks at the taskbars again before a clock returns.
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    assert!(runtime.update_notification_due());
    runtime.platform.menu_choice = Some(MenuCommand::TogglePause);
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    assert!(!runtime.update_notification_due(), "paused: no clock up");
}

#[test]
fn pause_hides_every_overlay_so_the_native_clock_shows_and_resume_restores_them() {
    let mut runtime = shown(Monitors::All);
    runtime.platform.menu_choice = Some(MenuCommand::TogglePause);
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Hide(key(0, 1))));
    assert!(calls.contains(&Call::Hide(key(0, 2))));
    assert!(calls.contains(&Call::PausedChanged(true)));
    let diagnostics = runtime.diagnostics();
    assert!(diagnostics.paused);
    assert!(diagnostics.taskbars.iter().all(|t| matches!(
        t.state,
        OverlayState::Hidden(clock_core::HiddenReason::Paused)
    )));

    // Ticks, rediscovery and a click while paused never show or act.
    runtime.platform.now = wall("2026-10-14T12:01:00+00:00");
    runtime.handle(Input::Timer);
    click(&mut runtime, 1);
    let calls = take(&mut runtime);
    assert_eq!(paints(&calls) + opens(&calls), 0);

    // The menu now offers Resume.
    runtime.platform.mono += ACTIVATION_COOLDOWN;
    runtime.platform.menu_choice = Some(MenuCommand::TogglePause);
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    let calls = take(&mut runtime);
    assert_eq!(calls[0], Call::ShowMenu(None, true));
    assert_eq!(paints(&calls), 2);
    assert!(calls.contains(&Call::PausedChanged(false)));
    assert!(!runtime.diagnostics().paused);
}

#[test]
fn a_clock_switched_off_before_the_start_shows_once_it_is_switched_on() {
    let mut runtime = Runtime::new(Fake::new(), prefs(Monitors::All));
    runtime.show_clock(false);
    runtime.start();
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    assert_eq!(paints(&take(&mut runtime)), 0);
    runtime.show_clock(true);
    assert_eq!(paints(&take(&mut runtime)), 2);
    runtime.show_clock(false);
    assert!(take(&mut runtime).contains(&Call::Hide(key(0, 1))));
    assert!(!runtime.is_finished());
}

#[test]
fn exit_from_the_menu_quits_like_any_other_exit() {
    let mut runtime = shown(Monitors::All);
    runtime.platform.menu_choice = Some(MenuCommand::Exit);
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Destroy(key(0, 1))));
    assert_eq!(calls.iter().filter(|c| **c == Call::Stop).count(), 1);
    assert!(runtime.is_finished());
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    assert!(take(&mut runtime).is_empty());
}

#[test]
fn mouse_and_keyboard_tray_events_for_one_gesture_open_one_menu() {
    let mut runtime = shown(Monitors::All);
    // NIN_SELECT and NIN_KEYSELECT can both arrive for one activation.
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    let menus = take(&mut runtime)
        .iter()
        .filter(|c| matches!(c, Call::ShowMenu(..)))
        .count();
    assert_eq!(menus, 1);
}

#[test]
fn explorer_restart_re_registers_the_tray_from_the_existing_recovery_path_only() {
    let mut runtime = shown(Monitors::All);
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    let calls = take(&mut runtime);
    assert_eq!(calls.iter().filter(|c| **c == Call::RestoreTray).count(), 1);

    // A new Explorer process noticed by the poll is the same single path.
    runtime.platform.shell = shell(11, 2);
    advance(&mut runtime, RECOVERY_POLL);
    let calls = take(&mut runtime);
    assert_eq!(calls.iter().filter(|c| **c == Call::RestoreTray).count(), 1);

    // Steady state never touches the tray: no second recovery loop.
    for _ in 0..5 {
        advance(&mut runtime, RECOVERY_POLL);
    }
    assert!(!take(&mut runtime).contains(&Call::RestoreTray));
}

#[test]
fn a_failed_tray_registration_is_retried_from_the_recovery_poll_until_it_works() {
    let mut runtime = Runtime::new(Fake::new(), prefs(Monitors::All));
    // The first attempt fails while Explorer's identity stays the same.
    runtime.platform.tray_restore_succeeds = false;
    runtime.start();
    assert!(take(&mut runtime).contains(&Call::RestoreTray));

    for _ in 0..3 {
        advance(&mut runtime, RECOVERY_POLL);
        let calls = take(&mut runtime);
        assert_eq!(calls.iter().filter(|c| **c == Call::RestoreTray).count(), 1);
    }

    runtime.platform.tray_restore_succeeds = true;
    advance(&mut runtime, RECOVERY_POLL);
    assert!(take(&mut runtime).contains(&Call::RestoreTray));
    // Registered now: no further attempts.
    for _ in 0..3 {
        advance(&mut runtime, RECOVERY_POLL);
    }
    assert!(!take(&mut runtime).contains(&Call::RestoreTray));
}

#[test]
fn the_tray_is_not_retried_without_a_running_shell_or_twice_in_one_poll() {
    let mut runtime = Runtime::new(Fake::new(), prefs(Monitors::All));
    runtime.platform.tray_restore_succeeds = false;
    runtime.start();
    take(&mut runtime);

    // A replaced shell restores once from the shell path, not again from the poll.
    runtime.platform.shell = shell(11, 2);
    advance(&mut runtime, RECOVERY_POLL);
    let calls = take(&mut runtime);
    assert_eq!(calls.iter().filter(|c| **c == Call::RestoreTray).count(), 1);

    // No shell, nothing to register on.
    runtime.platform.shell = None;
    advance(&mut runtime, RECOVERY_POLL);
    take(&mut runtime);
    advance(&mut runtime, RECOVERY_POLL);
    assert!(!take(&mut runtime).contains(&Call::RestoreTray));
}

#[test]
fn pause_survives_explorer_restart() {
    let mut runtime = shown(Monitors::All);
    runtime.platform.menu_choice = Some(MenuCommand::TogglePause);
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    discover(&mut runtime, 1, vec![bar(1, 1, true), bar(1, 2, true)]);
    assert!(runtime.diagnostics().paused);
    assert!(
        runtime
            .platform
            .overlays
            .iter()
            .all(|k| k.generation.0 == 0)
    );
}

// ---- Settings fit checks -------------------------------------------

fn fit_format() -> CompiledFormat {
    CompiledFormat::parse("%H:%M\n%g%V.%u").unwrap()
}

#[test]
fn settings_fit_check_measures_only_selected_taskbars_with_a_known_clock_slot() {
    let mut runtime = runtime(Monitors::All);
    // id 3 has no proven clock rectangle, so there is nothing to measure there.
    let mut unknown = bar(0, 2, false);
    unknown.key = key(0, 3);
    discover(
        &mut runtime,
        0,
        vec![bar(0, 1, true), bar(0, 2, true), unknown],
    );
    runtime.platform.fit_needs_width = Some(150);
    let now = wall("2026-10-13T09:15:00+02:00");

    let primary = runtime.check(
        &fit_format(),
        9,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::Primary,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(primary.len(), 1);
    assert!(primary[0].primary);
    assert_eq!(primary[0].overflow.required.width, 150);
    assert_eq!(primary[0].overflow.available.width, 100);

    let all = runtime.check(
        &fit_format(),
        14,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::All,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(
        all.iter().map(|p| p.primary).collect::<Vec<_>>(),
        [true, false]
    );
    // Each taskbar is measured at its own DPI and with the draft's font size.
    let calls = &runtime.platform.fit_calls;
    assert_eq!(
        calls[1..],
        [
            (
                PixelSize {
                    width: 100,
                    height: 48
                },
                96,
                14
            ),
            (
                PixelSize {
                    width: 100,
                    height: 48
                },
                144,
                14
            )
        ]
    );
}

#[test]
fn settings_fit_check_reports_nothing_when_it_fits_or_cannot_measure() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    let now = wall("2026-10-13T09:15:00+02:00");
    // A platform that cannot measure never blocks Apply.
    assert!(
        runtime
            .check(
                &fit_format(),
                9,
                TextStyle::default(),
                None,
                FitQuery {
                    monitors: Monitors::All,
                    extra_width_dip: 0,
                    x_offset_dip: 0,
                    cover_notifications: false,
                    clock_on_left: false,
                    cover_windows_clock: true,
                    second_clock: false,
                    location: ClockLocation::Taskbar,
                    y_offset_dip: 0,
                },
                now.into()
            )
            .is_empty()
    );
    runtime.platform.fit_needs_width = Some(100);
    assert!(
        runtime
            .check(
                &fit_format(),
                9,
                TextStyle::default(),
                None,
                FitQuery {
                    monitors: Monitors::All,
                    extra_width_dip: 0,
                    x_offset_dip: 0,
                    cover_notifications: false,
                    clock_on_left: false,
                    cover_windows_clock: true,
                    second_clock: false,
                    location: ClockLocation::Taskbar,
                    y_offset_dip: 0,
                },
                now.into()
            )
            .is_empty()
    );
    // Before discovery there are no slots at all.
    let mut fresh = Runtime::new(Fake::new(), prefs(Monitors::All));
    fresh.platform.fit_needs_width = Some(1_000);
    assert!(
        fresh
            .check(
                &fit_format(),
                9,
                TextStyle::default(),
                None,
                FitQuery {
                    monitors: Monitors::All,
                    extra_width_dip: 0,
                    x_offset_dip: 0,
                    cover_notifications: false,
                    clock_on_left: false,
                    cover_windows_clock: true,
                    second_clock: false,
                    location: ClockLocation::Taskbar,
                    y_offset_dip: 0,
                },
                now.into()
            )
            .is_empty()
    );
    assert!(fresh.platform.fit_calls.is_empty());
}

#[test]
fn settings_fit_check_remeasures_when_the_style_changes() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    let now = wall("2026-10-13T09:15:00+02:00");
    runtime.platform.fit_needs_width = Some(150);
    let bold = TextStyle {
        bold: true,
        italic: false,
        ..TextStyle::default()
    };
    // The draft's style reaches the measurement, and the cached verdict only
    // serves identical inputs.
    runtime.check(
        &fit_format(),
        9,
        bold,
        None,
        FitQuery {
            monitors: Monitors::All,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(runtime.platform.fit_styles, [bold]);
    runtime.check(
        &fit_format(),
        9,
        bold,
        None,
        FitQuery {
            monitors: Monitors::All,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(runtime.platform.fit_styles.len(), 1);
    runtime.check(
        &fit_format(),
        9,
        TextStyle {
            bold: false,
            italic: true,
            ..TextStyle::default()
        },
        None,
        FitQuery {
            monitors: Monitors::All,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(runtime.platform.fit_styles.len(), 2);
}

// ---- Performance guards: repeated work ------------------------------------
//
// These count operations, not time: measurements, sampling sweeps, paints and
// discovery requests. Each pairs an unchanged input that must do no new work with
// a genuinely changed one that must, so a guard cannot pass by never recomputing.
// Measured CPU and memory on a real desktop are a separate procedure
// (docs/contributing.md, "Performance and resource guards").

fn measured(runtime: &Runtime<Fake>) -> usize {
    runtime.platform.fit_calls.len()
}

#[test]
fn settings_fit_checks_on_several_displays_sample_and_measure_only_what_changed() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    runtime.platform.fit_needs_width = Some(150);
    let now = wall("2026-10-13T09:15:00+02:00");
    // Not the clock's own format, whose sweep is shared.
    let format = CompiledFormat::parse("%H:%M\n%d/%m/%Y").unwrap();
    let builds = WorstCase::builds();

    let first = runtime.check(
        &format,
        9,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::All,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(first.len(), 2);
    assert_eq!(
        measured(&runtime),
        2,
        "one measurement per selected display"
    );
    assert_eq!(WorstCase::builds(), builds + 1, "one sampling sweep");
    // Every Settings refresh and the Apply after it repeat the same question.
    for seconds in [0, 1, 30, 45] {
        let later = now + time::Duration::seconds(seconds);
        assert_eq!(
            runtime.check(
                &format,
                9,
                TextStyle::default(),
                None,
                FitQuery {
                    monitors: Monitors::All,
                    extra_width_dip: 0,
                    x_offset_dip: 0,
                    cover_notifications: false,
                    clock_on_left: false,
                    cover_windows_clock: true,
                    second_clock: false,
                    location: ClockLocation::Taskbar,
                    y_offset_dip: 0,
                },
                later.into()
            ),
            first
        );
    }
    assert_eq!(measured(&runtime), 2);
    assert_eq!(WorstCase::builds(), builds + 1);

    // Changing which displays are selected measures that set, not the old one.
    runtime.check(
        &format,
        9,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::Primary,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(measured(&runtime), 3);
    // Only the second display's slot changes: both are measured again.
    runtime.snapshots.get_mut(&2).unwrap().clock_rect = Some(rect(-120, 1032, 120, 48));
    runtime.check(
        &format,
        9,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::All,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(measured(&runtime), 5);
    assert_eq!(
        WorstCase::builds(),
        builds + 1,
        "the sweep outlives all of it"
    );

    // A different format replaces the sweep and the verdict.
    let other = CompiledFormat::parse("%H:%M").unwrap();
    runtime.check(
        &other,
        9,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::All,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(measured(&runtime), 7);
    assert_eq!(WorstCase::builds(), builds + 2);
}

#[test]
fn a_transient_measurement_failure_is_retried_not_held_as_a_fit() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    runtime.platform.fit_needs_width = Some(150);
    runtime.platform.fit_error = true;
    let now = wall("2026-10-13T09:15:00+02:00");
    let format = fit_format();
    for round in 1..=3 {
        assert!(
            runtime
                .check(
                    &format,
                    9,
                    TextStyle::default(),
                    None,
                    FitQuery {
                        monitors: Monitors::All,
                        extra_width_dip: 0,
                        x_offset_dip: 0,
                        cover_notifications: false,
                        clock_on_left: false,
                        cover_windows_clock: true,
                        second_clock: false,
                        location: ClockLocation::Taskbar,
                        y_offset_dip: 0,
                    },
                    now.into()
                )
                .is_empty()
        );
        assert_eq!(measured(&runtime), 2 * round, "measured again each time");
    }
    runtime.platform.fit_error = false;
    assert_eq!(
        runtime
            .check(
                &format,
                9,
                TextStyle::default(),
                None,
                FitQuery {
                    monitors: Monitors::All,
                    extra_width_dip: 0,
                    x_offset_dip: 0,
                    cover_notifications: false,
                    clock_on_left: false,
                    cover_windows_clock: true,
                    second_clock: false,
                    location: ClockLocation::Taskbar,
                    y_offset_dip: 0,
                },
                now.into()
            )
            .len(),
        2
    );
    assert_eq!(measured(&runtime), 8);
    runtime.check(
        &format,
        9,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::All,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(measured(&runtime), 8, "the success is held");
}

/// Ask whether `format` fits every taskbar, as Settings does for its draft.
fn check_fit(runtime: &mut Runtime<Fake>, format: &CompiledFormat) -> Vec<FitProblem> {
    let query = FitQuery {
        monitors: Monitors::All,
        extra_width_dip: 0,
        x_offset_dip: 0,
        cover_notifications: false,
        clock_on_left: false,
        cover_windows_clock: true,
        second_clock: false,
        location: ClockLocation::Taskbar,
        y_offset_dip: 0,
    };
    let now = runtime.platform.now;
    runtime.check(format, 9, TextStyle::default(), None, query, now.into())
}

/// For `settings_app`: check a draft, and say if its dates had to be sampled.
#[cfg(windows)]
pub(crate) fn a_draft_is_sampled(runtime: &mut Runtime<Fake>) -> bool {
    if runtime.snapshots.is_empty() {
        discover(runtime, 0, vec![bar(0, 1, true)]);
    }
    let builds = WorstCase::builds();
    check_fit(runtime, &CompiledFormat::parse("%A").unwrap());
    WorstCase::builds() > builds
}

#[test]
fn the_clock_and_the_fit_check_share_the_dates_of_one_format() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.platform.fit_needs_width = Some(150);
    let shared = |runtime: &Runtime<Fake>| {
        let cache = runtime.fit_cache.as_ref().unwrap();
        cache.worst_case.is_shared_with(&runtime.worst_case)
    };
    let shown = runtime.state().preferences().format().clone();
    let builds = WorstCase::builds();
    assert_eq!(check_fit(&mut runtime, &shown).len(), 1);
    assert_eq!(WorstCase::builds(), builds, "the clock's own dates");
    assert!(shared(&runtime));

    let draft = Preferences {
        format: "%A %d %B".into(),
        ..all_monitors()
    };
    let format = CompiledFormat::parse(&draft.format).unwrap();
    check_fit(&mut runtime, &format);
    assert_eq!(WorstCase::builds(), builds + 1);
    assert!(!shared(&runtime));
    assert!(
        runtime.worst_case == WorstCase::for_format(&shown),
        "a draft leaves the clock's dates alone"
    );
    let builds = WorstCase::builds();
    apply(&mut runtime, draft);
    let calls = measured(&runtime);
    check_fit(&mut runtime, &format);
    assert_eq!(WorstCase::builds(), builds, "Apply takes the draft's dates");
    assert_eq!(measured(&runtime), calls, "and the verdict stands");
    assert!(shared(&runtime));

    // Closing Settings leaves the clock its dates; the next check measures again.
    runtime.forget_fit();
    assert!(runtime.fit_cache.is_none());
    assert_eq!(check_fit(&mut runtime, &format).len(), 1);
    assert_eq!(WorstCase::builds(), builds);
    assert_eq!(measured(&runtime), calls + 1);
    assert!(runtime.worst_case == WorstCase::for_format(&format));
}

#[test]
fn shared_dates_are_never_those_of_other_names() {
    let mut runtime = Runtime::new(Fake::new(), named(true).validate().unwrap());
    runtime.start();
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.platform.fit_needs_width = Some(150);
    let plain = CompiledFormat::parse("%A %d %B").unwrap();
    let dutch = plain.clone().with_names(crate::test_names::dutch());
    let checked = |runtime: &mut Runtime<Fake>, format: &CompiledFormat| {
        check_fit(runtime, format);
        runtime.fit_cache.as_ref().unwrap().worst_case.clone()
    };
    assert!(checked(&mut runtime, &dutch).is_shared_with(&runtime.worst_case));
    // The same text in a draft that turns the names of Windows off.
    assert!(checked(&mut runtime, &plain) == WorstCase::for_format(&plain));
    assert!(runtime.worst_case == WorstCase::for_format(&dutch));

    // Windows' names change while the check still has those of before.
    checked(&mut runtime, &dutch);
    runtime.platform.date_names = Names::default();
    region_changed(&mut runtime);
    assert!(runtime.worst_case == WorstCase::for_format(&plain));
    assert!(checked(&mut runtime, &plain).is_shared_with(&runtime.worst_case));
}

#[test]
fn only_a_changed_format_source_resamples_the_worst_case() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    let apply = |runtime: &mut Runtime<Fake>, format: &str, font_size_pt: u8, bold: bool| {
        let preferences = Preferences {
            update_check_enabled: false,
            format: format.into(),
            font_size_pt,
            monitors: Monitors::All,
            font_color: None,
            text_style: TextStyle {
                bold,
                ..TextStyle::default()
            },
            font_family: None,
            cover_notifications: false,
            click_action: ClickAction::default(),
            extra_width_dip: 0,
            x_offset_dip: 0,
            clock_on_left: false,
            cover_windows_clock: true,
            ..Preferences::default()
        }
        .validate()
        .unwrap();
        runtime.handle(Input::Preferences(preferences));
    };
    apply(&mut runtime, "%H:%M", 9, false);
    take(&mut runtime);
    let builds = WorstCase::builds();

    apply(&mut runtime, "%H:%M", 9, false);
    assert_eq!(paints(&take(&mut runtime)), 0, "identical preferences");
    apply(&mut runtime, "%H:%M", 12, true);
    assert_eq!(paints(&take(&mut runtime)), 2, "one repaint per display");
    assert_eq!(WorstCase::builds(), builds, "font and style keep the sweep");
    apply(&mut runtime, "%H:%M:%S", 12, true);
    assert_eq!(paints(&take(&mut runtime)), 2);
    assert_eq!(
        WorstCase::builds(),
        builds + 1,
        "a new format resamples once"
    );
    apply(&mut runtime, "%H:%M:%S", 12, true);
    assert_eq!(paints(&take(&mut runtime)), 0);
    assert_eq!(WorstCase::builds(), builds + 1);
}

#[test]
fn an_idle_clock_with_unchanged_observations_does_no_native_work() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    // Let the transition and settling polls finish before measuring idleness.
    for _ in 0..20 {
        advance(&mut runtime, RECOVERY_POLL);
    }
    take(&mut runtime);
    for _ in 0..30 {
        advance(&mut runtime, RECOVERY_POLL);
        runtime.handle(Input::Signal(Signal::Shell(ShellEvent::ForegroundChanged)));
        runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
    }
    let calls = take(&mut runtime);
    let work: Vec<_> = calls
        .iter()
        .filter(|call| !matches!(call, Call::Poll(_)))
        .collect();
    assert!(work.is_empty(), "idle polls only re-arm the poll: {work:?}");

    // A redelivered, identical discovery answer creates, moves and paints nothing.
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    let calls = take(&mut runtime);
    assert!(
        !calls.iter().any(|call| matches!(
            call,
            Call::Create(_) | Call::Destroy(_) | Call::SetBounds(_) | Call::Paint(..)
        )),
        "{calls:?}"
    );
    assert!(requests(&calls).is_empty());
}

// ---- Support: Refresh status, report data and the transition log ----------

use crate::support::{Progress, REFRESH_LIMIT, RefreshWatch, Replacement};

fn fail_discovery(runtime: &mut Runtime<Fake>, failure: DiscoveryFailure) {
    let generation = runtime.state().generation().0;
    runtime.handle(Input::Discovery(DiscoveryReport {
        inspections: BTreeMap::new(),
        generation: ShellGeneration(generation),
        shell: runtime.shell,
        outcome: Err(failure),
    }));
}

#[test]
fn diagnostics_carry_monitor_bounds_dpi_and_strategy_for_the_report() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, false)]);
    let d = runtime.diagnostics();
    assert!(d.shell_running && !d.discovery_pending);
    assert_eq!(d.discovery_completed, 1);
    let [primary, secondary] = &d.taskbars[..] else {
        panic!("two taskbars")
    };
    assert_eq!(primary.monitor_rect, rect(0, 0, 1920, 1080));
    assert_eq!((primary.dpi, secondary.dpi), (96, 144));
    assert_eq!(primary.strategy, DiscoveryStrategy::NativeChildren);
    assert!(primary.clock_rect.is_some() && secondary.clock_rect.is_none());
    assert_eq!(secondary.monitor_rect, rect(-1920, 0, 1920, 1080));
}

#[test]
fn refresh_status_runs_one_bounded_discovery_and_reports_the_answer() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    let watch = RefreshWatch::start(&runtime.diagnostics());
    runtime.refresh_status();
    runtime.refresh_status(); // a second click while one is queued adds nothing
    let d = runtime.diagnostics();
    assert!(d.discovery_pending);
    assert_eq!(watch.progress(&d, Duration::ZERO), Progress::Waiting);
    assert!(requests(&take(&mut runtime)).is_empty(), "settles first");
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    // Nothing has answered yet: still waiting, and the UI thread is not blocked.
    let d = runtime.diagnostics();
    assert_eq!(
        watch.progress(&d, Duration::from_secs(1)),
        Progress::Waiting
    );
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    let d = runtime.diagnostics();
    assert!(!d.discovery_pending);
    assert_eq!(watch.progress(&d, Duration::from_secs(2)), Progress::Done);
    assert_eq!(
        crate::support::status(&d).replacement,
        Replacement::Active,
        "a successful refresh shows the clock as active"
    );
}

#[test]
fn menu_check_notifies_once_when_the_clock_is_still_unverified() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, false)]);
    assert!(!take(&mut runtime).contains(&Call::UnverifiedTaskbarNotification));

    runtime.command(MenuCommand::CheckTaskbars);
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert_eq!(requests(&take(&mut runtime)), vec![0]);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, false)]);
    assert!(take(&mut runtime).contains(&Call::UnverifiedTaskbarNotification));

    runtime.refresh_status();
    advance(&mut runtime, TOPOLOGY_SETTLE);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, false)]);
    assert!(!take(&mut runtime).contains(&Call::UnverifiedTaskbarNotification));
}

#[test]
fn a_refresh_that_times_out_in_the_helper_still_completes_with_the_reason() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    let watch = RefreshWatch::start(&runtime.diagnostics());
    runtime.refresh_status();
    advance(&mut runtime, TOPOLOGY_SETTLE);
    take(&mut runtime);
    // The UI Automation helper hit its deadline: a failure report, not a hang.
    fail_discovery(&mut runtime, DiscoveryFailure::Deadline);
    let d = runtime.diagnostics();
    assert_eq!(watch.progress(&d, Duration::from_secs(5)), Progress::Done);
    assert_eq!(d.last_discovery_failure, Some(DiscoveryFailure::Deadline));
    let status = crate::support::status(&d);
    assert_eq!(status.replacement, Replacement::NativeClock);
    assert!(status.explanation.contains("did not finish in time"));
}

#[test]
fn a_helper_that_never_answers_cannot_keep_refresh_waiting_forever() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    let watch = RefreshWatch::start(&runtime.diagnostics());
    runtime.refresh_status();
    advance(&mut runtime, TOPOLOGY_SETTLE);
    let d = runtime.diagnostics();
    assert!(d.discovery_pending);
    assert_eq!(watch.progress(&d, REFRESH_LIMIT), Progress::TimedOut);
}

#[test]
fn refresh_is_a_no_op_when_discovery_is_off_or_the_app_is_finished() {
    let mut runtime = runtime(Monitors::All);
    runtime.discovery_disabled = true;
    take(&mut runtime);
    runtime.refresh_status();
    advance(&mut runtime, TOPOLOGY_SETTLE);
    assert!(requests(&take(&mut runtime)).is_empty());
    let watch = RefreshWatch::start(&runtime.diagnostics());
    assert_eq!(
        watch.progress(&runtime.diagnostics(), Duration::ZERO),
        Progress::Done
    );
    runtime.handle(Input::Quit);
    take(&mut runtime);
    runtime.refresh_status();
    assert!(take(&mut runtime).is_empty());
}

#[test]
fn overflow_transition_logs_dimensions_once_without_clock_text() {
    let mut runtime = runtime(Monitors::Primary);
    runtime.platform.paint_result.insert(
        1,
        PaintResult::Overflow(Overflow {
            required: PixelSize {
                width: 70,
                height: 16,
            },
            available: PixelSize {
                width: 1,
                height: 48,
            },
        }),
    );
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    let lines = runtime.transition_lines();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        lines[1],
        "taskbar 1 overflow: required=70x16px, available=1x48px, discovered slot=100x48px, DPI=96, font=9pt"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("12:00") || line.contains("%g"))
    );
    advance(&mut runtime, RECOVERY_POLL);
    assert!(
        runtime.transition_lines().is_empty(),
        "persistent retries stay quiet"
    );
    runtime.platform.paint_result.clear();
    advance(&mut runtime, RECOVERY_POLL);
    assert_eq!(
        runtime.transition_lines(),
        vec!["primary taskbar 1: clock replaced"]
    );
}

#[test]
fn only_state_transitions_are_logged_never_repaints_or_ticks() {
    let mut runtime = runtime(Monitors::All);
    assert!(runtime.transition_lines().is_empty());
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, false)]);
    let lines = runtime.transition_lines();
    assert_eq!(
        lines,
        vec![
            "primary taskbar 1: clock replaced".to_owned(),
            "secondary taskbar 2: Windows clock in use: ElevenClock-rs could not verify where \
             the Windows clock is on this taskbar, so it leaves the Windows clock alone. Choose \
             Check taskbars again from the clock or tray menu to retry. If it persists, go to Settings → Support → Copy diagnostics"
                .to_owned(),
        ]
    );
    // A minute of ticks, repaints and a repeat of the same state: silence.
    for _ in 0..5 {
        runtime.platform.now += time::Duration::seconds(1);
        runtime.handle(Input::Timer);
        assert!(runtime.transition_lines().is_empty());
    }
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, false)]);
    assert!(runtime.transition_lines().is_empty());
    // Failure, recovery, pause and removal each log once.
    runtime.refresh_status();
    advance(&mut runtime, TOPOLOGY_SETTLE);
    fail_discovery(&mut runtime, DiscoveryFailure::NoTaskbar);
    let lines = runtime.transition_lines();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("taskbar discovery failed (1 in a row)")),
        "{lines:?}"
    );
    assert!(lines.contains(&"taskbar 1: gone".to_owned()), "{lines:?}");
    assert!(runtime.transition_lines().is_empty());
}

#[test]
fn a_failure_keeps_what_was_last_seen_for_the_report() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    assert!(runtime.diagnostics().last_seen.is_empty());
    runtime.refresh_status();
    advance(&mut runtime, TOPOLOGY_SETTLE);
    fail_discovery(&mut runtime, DiscoveryFailure::Deadline);
    let d = runtime.diagnostics();
    assert!(d.taskbars.is_empty());
    assert_eq!(d.last_seen.len(), 1);
    assert!(d.last_seen[0].clock_rect.is_some());
    assert_eq!(d.last_seen[0].state, OverlayState::Visible);
}

#[test]
fn a_stopped_helper_is_logged_when_stopped_and_again_when_it_exits() {
    use crate::taskbar::health::{Stage, StopReason};
    let mut runtime = runtime(Monitors::All);
    runtime.transition_lines();
    runtime.platform.health.record_stop(Stop {
        at: OffsetDateTime::UNIX_EPOCH,
        reason: StopReason::Deadline,
        stage: Stage::Starting,
        ran: Duration::from_secs(5),
        terminate_error: None,
        exited_after: None,
    });
    let line =
        "taskbar discovery helper timed out after 5.00 s while starting; termination accepted;";
    assert_eq!(
        runtime.transition_lines(),
        [format!("{line} has not exited")]
    );
    assert!(runtime.transition_lines().is_empty());
    runtime
        .platform
        .health
        .record_late_exit(Duration::from_secs(3));
    assert_eq!(
        runtime.transition_lines(),
        [format!("{line} exited 3.00 s later")]
    );
}

#[test]
fn failed_move_hides_immediately_and_recreates_at_latest_bounds() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.platform.bounds_error = true;
    let bounds = rect(1790, 1032, 100, 48);
    runtime.snapshots.get_mut(&1).unwrap().clock_rect = Some(bounds);
    let text = runtime
        .state()
        .preferences()
        .format()
        .render(runtime.platform.now)
        .unwrap();
    runtime.apply(vec![
        Effect::SetBounds {
            key: key(0, 1),
            bounds,
        },
        Effect::Paint {
            key: key(0, 1),
            text,
        },
    ]);
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::Hide(key(0, 1))));
    assert_eq!(
        paints(&calls),
        0,
        "failed move must not expose stale bounds"
    );
    assert!(matches!(
        runtime.diagnostics().taskbars[0].reason,
        Some(Reason::PlacementFailed(_))
    ));
    runtime.platform.bounds_error = false;
    runtime.retry_overlays(runtime.platform.mono);
    let calls = take(&mut runtime);
    assert_eq!(
        &calls[..2],
        &[Call::Destroy(key(0, 1)), Call::Create(key(0, 1))]
    );
    assert_eq!(paints(&calls), 1);
    assert_eq!(
        runtime.platform.created_bounds.last(),
        Some(&grow_placement(bounds, false, None, rect(0, 1032, 1920, 48)).0)
    );
    assert_eq!(runtime.diagnostics().taskbars[0].reason, None);
}

#[test]
fn toggling_the_cover_replaces_overlay_bounds_without_a_restart() {
    let mut runtime = runtime(Monitors::Primary);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    // Cover off: the sliver only.
    assert_eq!(
        runtime.platform.created_bounds.last(),
        Some(&rect(1797, 1032, 106, 48))
    );
    let mut prefs = Preferences {
        cover_notifications: true,
        ..Preferences::default()
    };
    prefs.monitors = Monitors::Primary;
    runtime.handle(Input::Preferences(prefs.validate().unwrap()));
    // Cover on: grown right to the taskbar edge (the fixture has no
    // Show Desktop button), live, with no restart.
    assert_eq!(
        runtime.platform.bounds_changes.last(),
        Some(&rect(1797, 1032, 123, 48))
    );
}

#[test]
fn placement_grows_slivers_and_optionally_covers_the_notification_area() {
    let taskbar = rect(0, 1032, 1920, 48);
    let clock = rect(1700, 1032, 100, 48);
    let show_desktop = rect(1900, 1032, 20, 48);

    // 5c: slivers on both sides; nothing click-through while the cover is off.
    let (bounds, strip) = grow_placement(clock, false, Some(show_desktop), taskbar);
    assert_eq!((bounds.left(), bounds.right()), (1697, 1803));
    assert_eq!(strip, None);

    // 5b: the cover grows right to Show Desktop's left edge, and the strip is
    // exactly that span (click-through; Show Desktop itself stays visible).
    let (bounds, strip) = grow_placement(clock, true, Some(show_desktop), taskbar);
    assert_eq!((bounds.left(), bounds.right()), (1697, 1900));
    assert_eq!(strip, Some((1800, 1900)));

    // No Show Desktop (secondary taskbar): the cover reaches the taskbar edge.
    let (bounds, strip) = grow_placement(clock, true, None, taskbar);
    assert_eq!((bounds.right(), strip), (1920, Some((1800, 1920))));

    // A clock flush to the taskbar edge cannot grow outward past it.
    let edge = rect(1820, 1032, 100, 48);
    let (bounds, _) = grow_placement(edge, false, None, taskbar);
    assert_eq!((bounds.left(), bounds.right()), (1817, 1920));
}

fn cover_prefs(cover: bool) -> ValidatedPreferences {
    Preferences {
        cover_notifications: cover,
        ..Preferences::default()
    }
    .validate()
    .unwrap()
}

#[test]
fn a_saved_font_family_reaches_the_renderer_before_the_first_paint() {
    let saved = Preferences {
        font_family: Some("Courier New".into()),
        ..Preferences::default()
    }
    .validate()
    .unwrap();
    let runtime = Runtime::new(Fake::new(), saved);
    assert_eq!(
        runtime.platform.families,
        vec![Some("Courier New".to_owned())]
    );
}

#[test]
fn toggling_the_cover_never_paints_a_hidden_overlay() {
    let mut runtime = runtime(Monitors::Primary);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.handle(Input::Signal(Signal::SessionLocked));
    take(&mut runtime);
    runtime.handle(Input::Preferences(cover_prefs(true)));
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::SetBounds(key(0, 1))));
    assert_eq!(paints(&calls), 0);
}

#[test]
fn a_moved_show_desktop_button_replaces_the_overlay_while_the_clock_stays() {
    let mut runtime = runtime(Monitors::Primary);
    runtime.handle(Input::Preferences(cover_prefs(true)));
    let mut taskbar = bar(0, 1, true);
    taskbar.show_desktop = Some(rect(1910, 1032, 10, 48));
    discover(&mut runtime, 0, vec![taskbar.clone()]);
    take(&mut runtime);

    taskbar.show_desktop = Some(rect(1905, 1032, 15, 48));
    runtime.handle(Input::Signal(Signal::TopologyChanged));
    advance(&mut runtime, Duration::from_secs(5));
    discover(&mut runtime, 0, vec![taskbar]);
    assert_eq!(
        runtime.platform.bounds_changes.last(),
        Some(&rect(1797, 1032, 108, 48))
    );
    assert_eq!(paints(&take(&mut runtime)), 1);
}

#[test]
fn slivers_and_the_cover_never_reach_show_desktop_on_either_side() {
    let taskbar = rect(0, 1032, 1920, 48);
    let clock = rect(1805, 1032, 100, 48);
    // A merged clock ends where Show Desktop starts, cover on or off.
    let adjacent = rect(1905, 1032, 15, 48);
    for cover in [false, true] {
        let (bounds, strip) = grow_placement(clock, cover, Some(adjacent), taskbar);
        assert_eq!((bounds.left(), bounds.right(), strip), (1802, 1905, None));
    }
    // Mirrored taskbar: the button is before the clock, so nothing is covered.
    let clock = rect(15, 1032, 100, 48);
    let (bounds, strip) = grow_placement(clock, true, Some(rect(0, 1032, 15, 48)), taskbar);
    assert_eq!((bounds.left(), bounds.right(), strip), (15, 118, None));
}

#[test]
fn text_stays_on_the_clock_when_the_overlay_covers_the_notification_area() {
    let clock = rect(1700, 1032, 100, 48);
    let taskbar = rect(0, 1032, 1920, 48);
    let desktop = Some(rect(1900, 1032, 20, 48));
    let plain = overlay_layout(clock, grow_placement(clock, false, desktop, taskbar));
    assert_eq!((plain.text_area, plain.divider), (Some((3, 100)), None));
    let covered = overlay_layout(clock, grow_placement(clock, true, desktop, taskbar));
    assert_eq!(
        (covered.text_area, covered.divider),
        (Some((3, 100)), Some(103))
    );
}

#[test]
fn extra_width_and_offset_keep_the_native_clock_covered() {
    let taskbar = rect(0, 1032, 1920, 48);
    let clock = rect(1700, 1032, 100, 48);
    let show_desktop = Some(rect(1900, 1032, 20, 48));

    let (plain, _) = place_overlay(clock, false, show_desktop, taskbar, 96, 0, 0);
    assert_eq!(plain, grow_placement(clock, false, show_desktop, taskbar).0);

    let (wider, _) = place_overlay(clock, false, show_desktop, taskbar, 96, 40, 0);
    assert_eq!((wider.left(), wider.right()), (1657, 1803));
    assert!(wider.left() <= clock.left() && wider.right() >= clock.right());
    let layout = overlay_layout(clock, (wider, None));
    assert_eq!(layout.text_area, Some((0, 146)));

    let (shifted, _) = place_overlay(clock, false, show_desktop, taskbar, 96, 40, -20);
    assert!(shifted.left() <= clock.left() && shifted.right() >= clock.right());
    assert!(shifted.right() <= 1900);

    let (right, _) = place_overlay(clock, false, show_desktop, taskbar, 96, 0, 20);
    assert!(right.left() <= clock.left() && right.right() >= clock.right());
    assert!(right.right() <= 1900);

    // Cover stays pinned to Show Desktop; extra width still grows left.
    let (covered, strip) = place_overlay(clock, true, show_desktop, taskbar, 96, 40, 0);
    assert_eq!((covered.left(), covered.right()), (1657, 1900));
    assert_eq!(strip, Some((1800, 1900)));
    let covered_layout = overlay_layout(clock, (covered, strip));
    assert_eq!(covered_layout.divider, Some(143));
    assert_eq!(covered_layout.text_area, Some((0, 143)));

    // 150% DPI scales the 40 DIP extra width to 60 px.
    let (scaled, _) = place_overlay(clock, false, show_desktop, taskbar, 144, 40, 0);
    assert_eq!(scaled.left(), 1637);
}

#[test]
fn clock_on_the_left_covers_the_windows_clock() {
    let taskbar = rect(0, 1032, 1920, 48);
    let clock = rect(1800, 1032, 100, 48);
    let show_desktop = Some(rect(1900, 1032, 20, 48));
    let placed = place_clock(
        clock,
        show_desktop,
        taskbar,
        monitor(),
        ClockPlacement {
            dpi: 96,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: true,
            cover_windows_clock: true,
            ..ClockPlacement::default()
        },
    );
    assert_eq!(placed.clock.0, rect(0, 1032, 100, 48));
    let cover = placed.native_cover.expect("native clock is covered");
    assert_eq!(
        cover.0,
        grow_placement(clock, false, show_desktop, taskbar).0
    );
    assert!(cover.0.left() <= clock.left() && cover.0.right() >= clock.right());
    assert!(placed.clock.0.right() <= cover.0.left());

    let shifted = place_clock(
        clock,
        show_desktop,
        taskbar,
        monitor(),
        ClockPlacement {
            dpi: 96,
            extra_width_dip: 40,
            x_offset_dip: 20,
            cover_notifications: true,
            clock_on_left: true,
            cover_windows_clock: true,
            ..ClockPlacement::default()
        },
    );
    assert_eq!(shifted.clock.0, rect(20, 1032, 140, 48));
    assert_eq!(
        shifted.native_cover,
        Some(grow_placement(clock, true, show_desktop, taskbar))
    );
}

#[test]
fn the_normal_position_covers_the_windows_clock_whatever_the_option_says() {
    let taskbar = rect(0, 1032, 1920, 48);
    let clock = rect(1800, 1032, 100, 48);
    let show_desktop = Some(rect(1900, 1032, 20, 48));
    for cover_windows_clock in [false, true] {
        let placed = place_clock(
            clock,
            show_desktop,
            taskbar,
            monitor(),
            ClockPlacement {
                dpi: 96,
                cover_windows_clock,
                ..ClockPlacement::default()
            },
        );
        assert_eq!(
            placed.clock,
            grow_placement(clock, false, show_desktop, taskbar)
        );
        assert_eq!(placed.native_cover, None);
    }
}

#[test]
fn clock_on_the_left_can_leave_the_windows_clock_visible() {
    let taskbar = rect(0, 1032, 1920, 48);
    let clock = rect(1800, 1032, 100, 48);
    let show_desktop = Some(rect(1900, 1032, 20, 48));
    let placed = place_clock(
        clock,
        show_desktop,
        taskbar,
        monitor(),
        ClockPlacement {
            dpi: 96,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: true,
            cover_windows_clock: false,
            ..ClockPlacement::default()
        },
    );
    assert_eq!(placed.clock.0, rect(0, 1032, 100, 48));
    assert_eq!(placed.native_cover, None);
    assert!(placed.clock.0.right() <= clock.left());

    // Mirrored: Show Desktop sits immediately before the clock, so left
    // placement has no interval. Covering off must not fall back to replacement.
    let mirrored_clock = rect(15, 1032, 100, 48);
    let mirrored = place_clock(
        mirrored_clock,
        Some(rect(0, 1032, 15, 48)),
        taskbar,
        monitor(),
        ClockPlacement {
            dpi: 96,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: true,
            cover_windows_clock: false,
            ..ClockPlacement::default()
        },
    );
    assert_eq!(mirrored.clock.0, rect(118, 1032, 100, 48));
    assert!(sits_off_native_clock(mirrored.clock.0, mirrored_clock));
    assert_eq!(mirrored.native_cover, None);
    let mirrored_covered = place_clock(
        mirrored_clock,
        Some(rect(0, 1032, 15, 48)),
        taskbar,
        monitor(),
        ClockPlacement {
            dpi: 96,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: true,
            cover_windows_clock: true,
            ..ClockPlacement::default()
        },
    );
    assert!(
        mirrored_covered.clock.0.left() <= mirrored_clock.left()
            && mirrored_covered.clock.0.right() >= mirrored_clock.right()
    );

    let covered_tray = place_clock(
        clock,
        None,
        taskbar,
        monitor(),
        ClockPlacement {
            dpi: 96,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: true,
            clock_on_left: true,
            cover_windows_clock: false,
            ..ClockPlacement::default()
        },
    );
    assert_eq!(covered_tray.clock.0, rect(0, 1032, 100, 48));
    let strip = covered_tray
        .native_cover
        .expect("notification area can still be covered");
    assert!(strip.0.left() >= clock.right());
    assert!(strip.0.left() > clock.left());
    assert_eq!(strip.0.right(), taskbar.right());
}

#[test]
fn replacement_always_covers_the_windows_slot() {
    let taskbar = rect(0, 1032, 1920, 48);
    let clock = rect(1800, 1032, 100, 48);
    let show_desktop = Some(rect(1900, 1032, 20, 48));
    let placed = place_clock(
        clock,
        show_desktop,
        taskbar,
        monitor(),
        ClockPlacement {
            dpi: 96,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: false,
            ..ClockPlacement::default()
        },
    );
    assert_eq!(
        placed.clock.0,
        grow_placement(clock, false, show_desktop, taskbar).0
    );
    assert_eq!(placed.native_cover, None);
    assert!(placed.clock.0.left() <= clock.left() && placed.clock.0.right() >= clock.right());
}

#[test]
fn clock_on_the_left_replaces_overlay_bounds_without_a_restart() {
    let mut runtime = runtime(Monitors::Primary);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.handle(Input::Preferences(
        Preferences {
            clock_on_left: true,
            cover_windows_clock: true,
            ..Preferences::default()
        }
        .validate()
        .unwrap(),
    ));
    assert_eq!(
        runtime.platform.bounds_changes.last(),
        Some(&rect(0, 1032, 100, 48))
    );
    assert_eq!(
        runtime.platform.cover_changes.last().copied().flatten(),
        Some(
            grow_placement(
                rect(1800, 1032, 100, 48),
                false,
                None,
                rect(0, 1032, 1920, 48)
            )
            .0
        )
    );
    runtime.handle(Input::Preferences(
        Preferences {
            clock_on_left: true,
            cover_windows_clock: false,
            ..Preferences::default()
        }
        .validate()
        .unwrap(),
    ));
    assert_eq!(
        runtime.platform.bounds_changes.last(),
        Some(&rect(0, 1032, 100, 48))
    );
    assert_eq!(
        runtime.platform.cover_changes.last().copied().flatten(),
        None
    );
    runtime.handle(Input::Preferences(
        Preferences {
            cover_windows_clock: false,
            ..Preferences::default()
        }
        .validate()
        .unwrap(),
    ));
    assert_eq!(
        runtime.platform.bounds_changes.last(),
        Some(
            &grow_placement(
                rect(1800, 1032, 100, 48),
                false,
                None,
                rect(0, 1032, 1920, 48)
            )
            .0
        )
    );
}

#[test]
fn extra_width_replaces_overlay_bounds_without_a_restart() {
    let mut runtime = runtime(Monitors::Primary);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.handle(Input::Preferences(
        Preferences {
            extra_width_dip: 40,
            ..Preferences::default()
        }
        .validate()
        .unwrap(),
    ));
    assert_eq!(
        runtime.platform.bounds_changes.last(),
        Some(&rect(1757, 1032, 146, 48))
    );
}

#[test]
fn extra_width_lets_a_longer_format_fit_the_clock() {
    let mut runtime = runtime(Monitors::Primary);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.platform.fit_needs_width = Some(130);
    let now = wall("2026-10-13T09:15:00+02:00");
    let tight = runtime.check(
        &fit_format(),
        9,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::Primary,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(tight.len(), 1);
    let wide = runtime.check(
        &fit_format(),
        9,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::Primary,
            extra_width_dip: 40,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert!(wide.is_empty());
}

#[test]
fn creation_and_render_failures_recover_without_text_changes() {
    for creation in [false, true] {
        let mut runtime = runtime(Monitors::All);
        runtime.platform.create_error = creation;
        if !creation {
            runtime
                .platform
                .paint_result
                .insert(1, PaintResult::Failed("device lost".into()));
        }
        discover(&mut runtime, 0, vec![bar(0, 1, true)]);
        take(&mut runtime);
        runtime.platform.create_error = false;
        runtime.platform.paint_result.clear();
        advance(&mut runtime, RECOVERY_POLL);
        assert_eq!(paints(&take(&mut runtime)), 1);
        assert_eq!(runtime.diagnostics().taskbars[0].reason, None);
    }
}

#[test]
fn native_upkeep_failures_are_reported_and_retried_but_stale_reports_are_ignored() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    take(&mut runtime);
    runtime.platform.overlay_failures = vec![
        (key(0, 1), Reason::RenderFailed("upkeep failed".into())),
        (key(9, 1), Reason::RenderFailed("stale".into())),
    ];
    runtime.sync_overlay_failures();
    assert_eq!(
        runtime.diagnostics().taskbars[0].reason,
        Some(Reason::RenderFailed("upkeep failed".into()))
    );
    assert_eq!(take(&mut runtime), vec![Call::Hide(key(0, 1))]);
    advance(&mut runtime, RECOVERY_POLL);
    assert_eq!(paints(&take(&mut runtime)), 1);
    assert_eq!(runtime.diagnostics().taskbars[0].reason, None);
}

#[test]
fn fault_retries_are_throttled_and_do_not_revive_hidden_or_action_failed_clocks() {
    for reason in [
        Reason::RenderFailed("device lost".into()),
        Reason::PlacementFailed("move failed".into()),
        Reason::ActionFailed("input blocked".into()),
    ] {
        let mut runtime = runtime(Monitors::All);
        discover(&mut runtime, 0, vec![bar(0, 1, true)]);
        runtime.faults.insert(key(0, 1), reason.clone());
        runtime.platform.create_error = true;
        runtime
            .platform
            .paint_result
            .insert(1, PaintResult::Failed("still failing".into()));
        take(&mut runtime);
        let now = runtime.platform.mono;
        runtime.retry_overlays(now);
        let first = take(&mut runtime);
        if matches!(reason, Reason::ActionFailed(_)) {
            assert!(first.is_empty());
        } else {
            assert!(!first.is_empty());
        }
        runtime.retry_overlays(now + Duration::from_millis(100));
        assert!(take(&mut runtime).is_empty());
        runtime.dispatch(Event::SessionLocked);
        take(&mut runtime);
        runtime.retry_overlays(now + RECOVERY_POLL);
        assert!(take(&mut runtime).is_empty());
    }
}

#[test]
fn settings_fit_cache_reuses_measurements_and_invalidates_changed_inputs() {
    let mut runtime = runtime(Monitors::All);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime.platform.fit_needs_width = Some(110);
    let format = CompiledFormat::parse("%H:%M").unwrap();
    let now = runtime.platform.now;
    let check = |runtime: &mut Runtime<Fake>, font, time: time::OffsetDateTime| {
        runtime.check(
            &format,
            font,
            TextStyle::default(),
            None,
            FitQuery {
                monitors: Monitors::All,
                extra_width_dip: 0,
                x_offset_dip: 0,
                cover_notifications: false,
                clock_on_left: false,
                cover_windows_clock: true,
                second_clock: false,
                location: ClockLocation::Taskbar,
                y_offset_dip: 0,
            },
            time.into(),
        )
    };
    assert_eq!(check(&mut runtime, 9, now).len(), 1);
    assert_eq!(check(&mut runtime, 9, now).len(), 1);
    assert_eq!(runtime.platform.fit_calls.len(), 1);
    // Seconds do not change this format's rendered text.
    check(&mut runtime, 9, now + time::Duration::seconds(1));
    assert_eq!(runtime.platform.fit_calls.len(), 1);
    check(&mut runtime, 10, now);
    assert_eq!(runtime.platform.fit_calls.len(), 2);
    runtime.platform.font_changed = true;
    runtime.appearance_changed();
    check(&mut runtime, 10, now);
    assert_eq!(runtime.platform.fit_calls.len(), 3);
    runtime.snapshots.get_mut(&1).unwrap().dpi = 120;
    check(&mut runtime, 10, now);
    assert_eq!(runtime.platform.fit_calls.len(), 4);
    runtime.snapshots.get_mut(&1).unwrap().clock_rect = Some(rect(1800, 1032, 120, 48));
    assert!(check(&mut runtime, 10, now).is_empty());
    assert_eq!(runtime.platform.fit_calls.len(), 5);
    check(&mut runtime, 10, now + time::Duration::minutes(1));
    assert_eq!(runtime.platform.fit_calls.len(), 6);
    runtime.check(
        &CompiledFormat::parse("%S").unwrap(),
        10,
        TextStyle::default(),
        None,
        FitQuery {
            monitors: Monitors::All,
            extra_width_dip: 0,
            x_offset_dip: 0,
            cover_notifications: false,
            clock_on_left: false,
            cover_windows_clock: true,
            second_clock: false,
            location: ClockLocation::Taskbar,
            y_offset_dip: 0,
        },
        now.into(),
    );
    assert_eq!(runtime.platform.fit_calls.len(), 7);
    // Unavailable measurements must not suppress a later successful check.
    runtime.platform.fit_needs_width = None;
    check(&mut runtime, 9, now);
    runtime.platform.fit_needs_width = Some(140);
    assert_eq!(check(&mut runtime, 9, now).len(), 1);
}

#[test]
fn update_policy_uses_scripted_lifecycle_and_independent_access_input() {
    use crate::{
        preferences_store::{MemoryPreferencesStore, PreferenceSession},
        update_check::{UpdateAccess, UpdateRuntime},
    };
    let mut runtime = runtime(Monitors::Primary);
    let mut session = PreferenceSession::open(MemoryPreferencesStore::default());
    let mut draft = session.active().draft();
    draft.update_check_enabled = true;
    session.apply(draft).unwrap();
    let mut updates = UpdateRuntime::default();
    let initial = runtime.update_context(UpdateAccess::Available);
    assert_eq!(
        updates.schedule(&session, initial),
        Some(initial.monotonic + Duration::from_secs(180))
    );
    for access in [UpdateAccess::Managed, UpdateAccess::Policy] {
        assert_eq!(
            updates.schedule(&session, runtime.update_context(access)),
            None
        );
    }
    assert!(session.active().update_check_enabled());
    runtime.handle(Input::Signal(Signal::SessionLocked));
    runtime.handle(Input::Signal(Signal::Suspended));
    runtime.handle(Input::Signal(Signal::Resumed));
    assert!(
        !runtime.update_context(UpdateAccess::Available).allowed,
        "resume must not unlock the session"
    );
    runtime.handle(Input::Signal(Signal::SessionUnlocked));
    let resumed = runtime.update_context(UpdateAccess::Available);
    assert!(resumed.allowed);
    assert_ne!(resumed.epoch, initial.epoch);
    assert_eq!(
        updates.schedule(&session, resumed),
        Some(resumed.monotonic + Duration::from_secs(180))
    );
    runtime.platform_mut().mono += Duration::from_secs(180);
    assert!(updates.begin(
        &mut session,
        runtime.update_context(UpdateAccess::Available),
        true
    ));
    runtime.handle(Input::Quit);
    let quit = runtime.update_context(UpdateAccess::Available);
    assert!(!quit.allowed);
    assert_eq!(updates.schedule(&session, quit), None);
    assert_eq!(
        updates.complete(
            &mut session,
            &crate::update_check::CheckResult::Available {
                version: "9.0.0".into(),
                url: "https://github.com/tjorim/ElevenClock-rs/releases/tag/v9.0.0".into()
            },
            quit
        ),
        (false, false)
    );
}

#[test]
fn update_cancellation_survives_lock_and_unlock_in_one_message_batch() {
    use crate::{
        preferences_store::{MemoryPreferencesStore, PreferenceSession},
        update_check::{CheckResult, UpdateAccess, UpdateRuntime},
    };
    let mut runtime = runtime(Monitors::Primary);
    let mut session = PreferenceSession::open(MemoryPreferencesStore::default());
    let mut updates = UpdateRuntime::default();
    assert!(updates.begin(
        &mut session,
        runtime.update_context(UpdateAccess::Available),
        false
    ));
    runtime.handle(Input::Signal(Signal::SessionLocked));
    runtime.handle(Input::Signal(Signal::SessionUnlocked));
    let context = runtime.update_context(UpdateAccess::Available);
    assert!(context.allowed);
    updates.schedule(&session, context);
    assert!(updates.needs_cancel());
    assert!(!updates.accepts_result(&session, context));
    assert_eq!(
        updates.complete(&mut session, &CheckResult::UpToDate, context),
        (false, false)
    );
}

// ---- side taskbars, off the taskbar, and a second clock ---------------------

const PLACED_AT_96: ClockPlacement = ClockPlacement {
    dpi: 96,
    extra_width_dip: 0,
    x_offset_dip: 0,
    cover_notifications: false,
    clock_on_left: false,
    cover_windows_clock: false,
    second_clock: false,
    location: ClockLocation::Taskbar,
    y_offset_dip: 0,
    pin_to_desktop: false,
};

/// A 1080p screen with a bottom taskbar: clock, then Show Desktop.
fn place_bottom(placement: ClockPlacement) -> OverlayPlacement {
    place_clock(
        rect(1800, 1032, 100, 48),
        Some(rect(1900, 1032, 20, 48)),
        rect(0, 1032, 1920, 48),
        monitor(),
        placement,
    )
}

/// A taskbar on the right edge: clock above Show Desktop at its lower end.
const SIDE_CLOCK: (i32, i32, i32, i32) = (1848, 1000, 72, 60);
fn place_side(placement: ClockPlacement) -> OverlayPlacement {
    let (x, y, w, h) = SIDE_CLOCK;
    place_clock(
        rect(x, y, w, h),
        Some(rect(1848, 1060, 72, 20)),
        rect(1848, 0, 72, 1080),
        monitor(),
        placement,
    )
}

#[test]
fn a_top_taskbar_places_the_clock_like_a_bottom_one() {
    let placed = place_clock(
        rect(1800, 0, 100, 48),
        Some(rect(1900, 0, 20, 48)),
        rect(0, 0, 1920, 48),
        monitor(),
        PLACED_AT_96,
    );
    assert!(!placed.vertical);
    assert_eq!(placed.layer, Layer::Taskbar);
    assert_eq!(placed.clock.0, rect(1797, 0, 103, 48));
    assert_eq!((placed.second, placed.native_cover), (None, None));
    // The top of the screen is that taskbar's row; the bottom is not.
    let top = place_clock(
        rect(1800, 0, 100, 48),
        None,
        rect(0, 0, 1920, 48),
        monitor(),
        ClockPlacement {
            location: ClockLocation::ScreenTop,
            ..PLACED_AT_96
        },
    );
    assert_eq!(top.layer, Layer::Taskbar);
    let bottom = place_clock(
        rect(1800, 0, 100, 48),
        None,
        rect(0, 0, 1920, 48),
        monitor(),
        ClockPlacement {
            location: ClockLocation::ScreenBottom,
            ..PLACED_AT_96
        },
    );
    assert_eq!(bottom.layer, Layer::Floating);
    assert_eq!(bottom.clock.0, rect(1800, 1032, 100, 48));
}

#[test]
fn a_side_taskbar_runs_the_same_rules_from_top_to_bottom() {
    let (x, y, w, h) = SIDE_CLOCK;
    let native = rect(x, y, w, h);
    let placed = place_side(PLACED_AT_96);
    assert!(placed.vertical);
    // The slivers are above and below, and Show Desktop stays free.
    assert_eq!(placed.clock, (rect(1848, 997, 72, 63), None));
    let layout = content_layout(native, &placed, false);
    assert!(layout.vertical);
    assert_eq!(layout.text_area, Some((3, 60)));

    let taller = place_side(ClockPlacement {
        extra_width_dip: 40,
        ..PLACED_AT_96
    });
    assert_eq!(taller.clock.0, rect(1848, 957, 72, 103));
    assert_eq!(
        content_layout(native, &taller, false).text_area,
        Some((0, 103))
    );

    // "Left of the taskbar" is its top end, with the cover over the clock.
    let top = place_side(ClockPlacement {
        clock_on_left: true,
        cover_windows_clock: true,
        ..PLACED_AT_96
    });
    assert_eq!(top.clock.0, rect(1848, 0, 72, 60));
    assert_eq!(top.native_cover, Some((rect(1848, 997, 72, 63), None)));

    // A vertical offset slides along the bar; it does not leave it.
    let slid = place_side(ClockPlacement {
        clock_on_left: true,
        y_offset_dip: 30,
        ..PLACED_AT_96
    });
    assert_eq!(slid.layer, Layer::Taskbar);
    assert_eq!(slid.clock.0, rect(1848, 30, 72, 60));
}

#[test]
fn a_floating_clock_beside_a_side_taskbar() {
    let top = place_side(ClockPlacement {
        location: ClockLocation::ScreenTop,
        second_clock: true,
        ..PLACED_AT_96
    });
    assert_eq!(top.layer, Layer::Floating);
    assert_eq!(top.clock.0, rect(1776, 0, 72, 60));
    assert_eq!(top.second, Some((rect(0, 0, 72, 60), None)));
}

#[test]
fn the_top_of_the_screen_leaves_the_windows_clock_unless_covering_is_on() {
    let off = ClockPlacement {
        location: ClockLocation::ScreenTop,
        ..PLACED_AT_96
    };
    let placed = place_bottom(off);
    assert_eq!(placed.layer, Layer::Floating);
    assert_eq!(placed.clock, (rect(1800, 0, 100, 48), None));
    assert_eq!(placed.native_cover, None);
    let layout = content_layout(rect(1800, 1032, 100, 48), &placed, false);
    assert_eq!(layout.text_area, Some((0, 100)));

    let covered = place_bottom(ClockPlacement {
        cover_windows_clock: true,
        cover_notifications: true,
        ..off
    });
    let (cover, strip) = covered.native_cover.expect("the Windows clock is covered");
    assert_eq!(
        (cover.left(), cover.right(), cover.top()),
        (1797, 1900, 1032)
    );
    // Show Desktop starts where the clock ends: there is no strip to add.
    assert_eq!(strip, None);

    // Offsets and width are free once off the taskbar.
    let moved = place_bottom(ClockPlacement {
        x_offset_dip: -200,
        extra_width_dip: 40,
        y_offset_dip: 10,
        ..off
    });
    assert_eq!(moved.clock.0, rect(1560, 10, 140, 48));
    // It stays on the monitor.
    let clamped = place_bottom(ClockPlacement {
        x_offset_dip: 200,
        y_offset_dip: -200,
        ..off
    });
    assert_eq!(clamped.clock.0, rect(1820, 0, 100, 48));
}

#[test]
fn a_vertical_offset_leaves_the_taskbar_without_covering_show_desktop() {
    // The bottom of the screen is where a bottom taskbar already is.
    let bottom = place_bottom(ClockPlacement {
        location: ClockLocation::ScreenBottom,
        ..PLACED_AT_96
    });
    assert_eq!(bottom, place_bottom(PLACED_AT_96));

    let raised = place_bottom(ClockPlacement {
        y_offset_dip: -100,
        ..PLACED_AT_96
    });
    assert_eq!(raised.layer, Layer::Floating);
    assert_eq!(raised.clock.0, rect(1800, 932, 100, 48));

    let nudged = place_bottom(ClockPlacement {
        y_offset_dip: -10,
        x_offset_dip: 60,
        ..PLACED_AT_96
    });
    assert_eq!(nudged.clock.0, rect(1800, 1022, 100, 48));
}

#[test]
fn only_a_clock_clear_of_the_taskbar_is_pinned_to_the_desktop() {
    let pinned = ClockPlacement {
        pin_to_desktop: true,
        ..PLACED_AT_96
    };
    assert_eq!(place_bottom(pinned).layer, Layer::Taskbar);
    let overlapping = ClockPlacement {
        y_offset_dip: -10,
        ..pinned
    };
    assert_eq!(place_bottom(overlapping).layer, Layer::Floating);
    let clear = ClockPlacement {
        y_offset_dip: -100,
        ..pinned
    };
    assert_eq!(place_bottom(clear).layer, Layer::Desktop);
    let top = ClockPlacement {
        location: ClockLocation::ScreenTop,
        ..pinned
    };
    assert_eq!(place_bottom(top).layer, Layer::Desktop);
}

#[test]
fn a_second_clock_takes_the_other_end_of_the_taskbar() {
    for clock_on_left in [false, true] {
        let placed = place_bottom(ClockPlacement {
            second_clock: true,
            clock_on_left,
            cover_windows_clock: false,
            ..PLACED_AT_96
        });
        assert_eq!(placed.clock.0, rect(1797, 1032, 103, 48));
        assert_eq!(placed.second, Some((rect(0, 1032, 100, 48), None)));
        assert_eq!(placed.native_cover, None);
        let layout = content_layout(rect(1800, 1032, 100, 48), &placed, true);
        assert_eq!(layout.text_area, Some((0, 100)));
    }
    let top = place_bottom(ClockPlacement {
        second_clock: true,
        location: ClockLocation::ScreenTop,
        ..PLACED_AT_96
    });
    assert_eq!(top.clock.0, rect(1800, 0, 100, 48));
    assert_eq!(top.second, Some((rect(0, 0, 100, 48), None)));
    // No room for two: one clock.
    let narrow = place_clock(
        rect(60, 1032, 100, 48),
        None,
        rect(0, 1032, 180, 48),
        rect(0, 0, 180, 1080),
        ClockPlacement {
            second_clock: true,
            ..PLACED_AT_96
        },
    );
    assert_eq!(narrow.second, None);
}

#[test]
fn placement_preferences_move_overlays_without_a_restart() {
    let mut runtime = runtime(Monitors::Primary);
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    let apply = |runtime: &mut Runtime<Fake>, draft: Preferences| {
        runtime.handle(Input::Preferences(draft.validate().unwrap()));
        *runtime.platform.moves.last().expect("the overlay moved")
    };
    let second = apply(
        &mut runtime,
        Preferences {
            second_clock: true,
            ..Preferences::default()
        },
    );
    assert_eq!(second.second, Some((rect(0, 1032, 100, 48), None)));
    let floating = apply(
        &mut runtime,
        Preferences {
            location: ClockLocation::ScreenTop,
            ..Preferences::default()
        },
    );
    assert_eq!((floating.layer, floating.second), (Layer::Floating, None));
    // Pinning alone changes no bounds but must still reach the platform.
    let pinned = apply(
        &mut runtime,
        Preferences {
            location: ClockLocation::ScreenTop,
            pin_to_desktop: true,
            ..Preferences::default()
        },
    );
    assert_eq!(pinned.clock, floating.clock);
    assert_eq!(pinned.layer, Layer::Desktop);
}

// ---- Memory that Settings leaves free ----------------------------------

/// Polls each `pace` for `time`; how often the memory was given back.
pub(crate) fn releases(runtime: &mut Runtime<Fake>, time: Duration, pace: Duration) -> usize {
    for _ in 0..time.as_millis() / pace.as_millis() {
        advance(runtime, pace);
    }
    let calls = take(runtime);
    calls
        .iter()
        .filter(|call| **call == Call::ReleaseFreeMemory)
        .count()
}
/// What the loop says after two messages.
fn open_and_close(runtime: &mut Runtime<Fake>) {
    runtime.settings_open(true);
    runtime.settings_open(false);
}

#[test]
fn a_poll_gives_free_memory_back_once_after_settings_has_closed() {
    let mut runtime = shown(Monitors::All);
    // Said after every message, also before it was ever open.
    runtime.settings_open(false);
    let hour = Duration::from_secs(3600);
    assert_eq!(releases(&mut runtime, hour, RECOVERY_POLL), 0);
    runtime.settings_open(true);
    runtime.settings_open(true);
    assert_eq!(releases(&mut runtime, hour, RECOVERY_POLL), 0);

    runtime.settings_open(false);
    assert_eq!(waits(&take(&mut runtime)), (vec![], vec![]), "no timer");
    let second = Duration::from_secs(1);
    for _ in 0..4 {
        assert_eq!(releases(&mut runtime, second, second), 0);
        runtime.settings_open(false);
    }
    assert_eq!(releases(&mut runtime, second, second), 1);
    runtime.settings_open(false);
    assert_eq!(releases(&mut runtime, hour, RECOVERY_POLL), 0);
}

#[test]
fn giving_free_memory_back_changes_no_wait() {
    let wake_ups = |used: bool| {
        let mut runtime = shown(Monitors::All);
        if used {
            open_and_close(&mut runtime);
        }
        take(&mut runtime);
        for _ in 0..10 {
            advance(&mut runtime, RECOVERY_POLL);
            runtime.handle(Input::Timer);
        }
        waits(&take(&mut runtime))
    };
    assert_eq!(wake_ups(true), wake_ups(false));
}

#[test]
fn settings_opened_again_keeps_its_memory_until_the_last_close() {
    let mut runtime = shown(Monitors::All);
    for _ in 0..20 {
        open_and_close(&mut runtime);
        assert_eq!(
            releases(&mut runtime, Duration::from_secs(4), RECOVERY_POLL),
            0
        );
    }
    runtime.settings_open(true);
    let minute = Duration::from_secs(60);
    assert_eq!(releases(&mut runtime, minute, RECOVERY_POLL), 0);
    runtime.settings_open(false);
    assert_eq!(releases(&mut runtime, minute, RECOVERY_POLL), 1);
}

#[test]
fn free_memory_waits_for_the_calendar_to_close() {
    let mut runtime = popup_open();
    open_and_close(&mut runtime);
    let minute = Duration::from_secs(60);
    assert_eq!(releases(&mut runtime, minute, RECOVERY_POLL), 0);
    runtime.handle(Input::PopupClosed(CloseCause::Requested));
    assert_eq!(releases(&mut runtime, minute, RECOVERY_POLL), 1);
}

#[test]
fn a_locked_or_ended_clock_is_not_woken_to_give_memory_back() {
    let mut runtime = locked();
    open_and_close(&mut runtime);
    assert_eq!(waits(&take(&mut runtime)), (vec![], vec![]));
    runtime.platform.mono += LOCKED_POLL;
    runtime.handle(Input::Poll);
    let calls = take(&mut runtime);
    assert!(calls.contains(&Call::ReleaseFreeMemory));
    assert_eq!(waits(&calls), (vec![], vec![LOCKED_POLL]));

    open_and_close(&mut runtime);
    runtime.handle(Input::Quit);
    take(&mut runtime);
    assert_eq!(releases(&mut runtime, LOCKED_POLL, RECOVERY_POLL), 0);
}

// ---- Calendar pop-up ---------------------------------------------------

/// Two shown clocks with the pop-up chosen.
fn with_popup() -> Runtime<Fake> {
    let mut runtime = shown(Monitors::All);
    apply(&mut runtime, app_calendar());
    take(&mut runtime);
    runtime
}
fn app_calendar() -> Preferences {
    Preferences {
        click_action: ClickAction::AppCalendar,
        ..all_monitors()
    }
}
/// The same, with the pop-up open beside the primary clock and the activation
/// cooldown over.
fn popup_open() -> Runtime<Fake> {
    let mut runtime = with_popup();
    click(&mut runtime, 1);
    runtime.platform.mono += ACTIVATION_COOLDOWN;
    take(&mut runtime);
    runtime
}
fn popup_calls(calls: &[Call]) -> Vec<Call> {
    calls
        .iter()
        .filter(|call| {
            matches!(
                call,
                Call::OpenPopup(_)
                    | Call::UpdatePopup(_)
                    | Call::ClosePopup
                    | Call::OpenCalendar(_)
                    | Call::Launch(_)
            )
        })
        .cloned()
        .collect()
}
fn anchor_of(runtime: &Runtime<Fake>, id: u64) -> PhysicalRect {
    runtime.placed[&id].1.clock.0
}
fn apply(runtime: &mut Runtime<Fake>, preferences: Preferences) {
    runtime.handle(Input::Preferences(preferences.validate().unwrap()));
}
fn all_monitors() -> Preferences {
    Preferences {
        monitors: Monitors::All,
        ..Preferences::default()
    }
}
fn observe_bar(runtime: &mut Runtime<Fake>, change: impl FnOnce(&mut Observation)) {
    let snapshot = bar(0, 1, true);
    let mut observation = Observation {
        exists: true,
        visible: true,
        rect: Some(snapshot.taskbar_rect),
        dpi: snapshot.dpi,
        monitor_rect: Some(snapshot.monitor_rect),
        fullscreen: false,
        tray: None,
    };
    change(&mut observation);
    runtime.platform.observations.insert(1, observation);
    runtime.handle(Input::Poll);
}

#[test]
fn the_windows_calendar_stays_the_default() {
    let mut runtime = shown(Monitors::All);
    click(&mut runtime, 1);
    assert_eq!(take(&mut runtime), vec![Call::OpenCalendar(key(0, 1))]);
}

#[test]
fn a_second_click_on_the_clock_closes_the_popup_and_does_not_reopen_it() {
    let mut runtime = with_popup();
    let anchor = anchor_of(&runtime, 2);
    click(&mut runtime, 2);
    assert_eq!(
        popup_calls(&take(&mut runtime)),
        vec![Call::OpenPopup(anchor)]
    );
    // A double click does not open and close it.
    click(&mut runtime, 2);
    assert!(popup_calls(&take(&mut runtime)).is_empty());

    runtime.platform.mono += ACTIVATION_COOLDOWN;
    click(&mut runtime, 2);
    assert_eq!(popup_calls(&take(&mut runtime)), vec![Call::ClosePopup]);
    click(&mut runtime, 2);
    assert!(popup_calls(&take(&mut runtime)).is_empty());
    runtime.platform.mono += ACTIVATION_COOLDOWN;
    click(&mut runtime, 2);
    assert_eq!(
        popup_calls(&take(&mut runtime)),
        vec![Call::OpenPopup(anchor)]
    );
}

#[test]
fn a_calendar_that_was_asked_for_needs_no_clock() {
    // The Windows calendar is what a click opens, and the clock is off.
    let mut runtime = shown(Monitors::All);
    runtime.show_clock(false);
    take(&mut runtime);
    runtime.show_calendar();
    assert!(runtime.calendar_is_open());
    assert!(matches!(
        popup_calls(&take(&mut runtime))[..],
        [Call::OpenPopup(..)]
    ));
    // Nothing about clocks closes it.
    runtime.show_clock(true);
    runtime.handle(Input::Timer);
    assert!(runtime.calendar_is_open());
    runtime.handle(Input::PopupClosed(CloseCause::Requested));
    assert!(!runtime.calendar_is_open());
}

#[test]
fn a_click_on_another_clock_moves_the_popup_there() {
    let mut runtime = popup_open();
    let other = anchor_of(&runtime, 2);
    click(&mut runtime, 2);
    assert_eq!(
        popup_calls(&take(&mut runtime)),
        vec![Call::ClosePopup, Call::OpenPopup(other)]
    );
}

#[test]
fn the_popup_opens_beside_the_clicked_window_of_one_taskbar() {
    let mut runtime = with_popup();
    apply(
        &mut runtime,
        Preferences {
            second_clock: true,
            ..app_calendar()
        },
    );
    let second = runtime.placed[&1].1.second.expect("a second clock").0;
    assert_ne!(second, anchor_of(&runtime, 1));
    take(&mut runtime);
    let press = |runtime: &mut Runtime<Fake>, slot| {
        runtime.platform.mono += ACTIVATION_COOLDOWN;
        runtime.handle(Input::Action(UserAction::Activate(key(0, 1), slot)));
        popup_calls(&take(runtime))
    };
    assert_eq!(
        press(&mut runtime, ClockSlot::Second),
        vec![Call::OpenPopup(second)]
    );
    // The first clock of the same taskbar is another clock.
    let first = anchor_of(&runtime, 1);
    assert_eq!(
        press(&mut runtime, ClockSlot::Clock),
        vec![Call::ClosePopup, Call::OpenPopup(first)]
    );

    apply(
        &mut runtime,
        Preferences {
            clock_on_left: true,
            cover_windows_clock: true,
            ..app_calendar()
        },
    );
    let cover = runtime.placed[&1].1.native_cover.expect("a cover").0;
    take(&mut runtime);
    assert_eq!(
        press(&mut runtime, ClockSlot::Cover),
        vec![Call::OpenPopup(cover)]
    );
}

#[test]
fn losing_focus_releases_the_popup_and_the_same_click_cannot_reopen_it() {
    let mut runtime = popup_open();
    runtime.handle(Input::PopupClosed(CloseCause::FocusLost));
    assert_eq!(popup_calls(&take(&mut runtime)), vec![Call::ClosePopup]);
    click(&mut runtime, 1);
    assert!(popup_calls(&take(&mut runtime)).is_empty());
    runtime.platform.mono += ACTIVATION_COOLDOWN;
    click(&mut runtime, 1);
    assert_eq!(popup_calls(&take(&mut runtime)).len(), 1);
}

#[test]
fn escape_releases_the_popup_and_the_next_click_opens_it_again() {
    let mut runtime = popup_open();
    runtime.handle(Input::PopupClosed(CloseCause::Requested));
    assert_eq!(popup_calls(&take(&mut runtime)), vec![Call::ClosePopup]);
    // A late report for a pop-up that is already gone does nothing.
    runtime.handle(Input::PopupClosed(CloseCause::FocusLost));
    click(&mut runtime, 1);
    assert!(matches!(
        popup_calls(&take(&mut runtime))[..],
        [Call::OpenPopup(_)]
    ));
}

#[test]
fn everything_that_hides_or_moves_the_clock_closes_the_popup() {
    type Cause = (&'static str, fn(&mut Runtime<Fake>));
    let causes: [Cause; 12] = [
        ("pause", |r| {
            r.platform.menu_choice = Some(MenuCommand::TogglePause);
            r.handle(Input::Action(UserAction::ShowMenu(None)));
        }),
        ("session lock", |r| {
            r.handle(Input::Signal(Signal::SessionLocked));
        }),
        ("Explorer restart", |r| {
            r.handle(Input::Signal(Signal::TaskbarCreated));
        }),
        ("Explorer replaced without a broadcast", |r| {
            r.platform.shell = shell(11, 2);
            r.handle(Input::Poll);
        }),
        ("display layout or DPI", |r| {
            r.handle(Input::Signal(Signal::TopologyChanged));
        }),
        ("observed DPI change", |r| {
            observe_bar(r, |o| o.dpi = 144);
        }),
        ("sleep", |r| r.handle(Input::Signal(Signal::Suspended))),
        ("fullscreen", |r| observe_bar(r, |o| o.fullscreen = true)),
        ("rediscovery without the clock", |r| {
            r.handle(Input::Signal(Signal::TopologyChanged));
            r.platform.mono += TOPOLOGY_SETTLE;
            r.handle(Input::Poll);
            discover(r, 0, vec![bar(0, 2, true)]);
        }),
        ("render failure", |r| {
            r.platform
                .overlay_failures
                .push((key(0, 1), Reason::RenderFailed("x".into())));
            r.handle(Input::Poll);
        }),
        ("exit", |r| r.handle(Input::Quit)),
        ("end of session", |r| {
            r.handle(Input::Signal(Signal::EndSession));
        }),
    ];
    for (name, cause) in causes {
        let mut runtime = popup_open();
        cause(&mut runtime);
        let calls = take(&mut runtime);
        assert_eq!(popup_calls(&calls), vec![Call::ClosePopup], "{name}");
    }
}

#[test]
fn exit_releases_the_popup_before_the_platform_stops() {
    let mut runtime = popup_open();
    runtime.handle(Input::Quit);
    let calls = take(&mut runtime);
    let at = |wanted| calls.iter().position(|call| *call == wanted);
    assert!(at(Call::ClosePopup).unwrap() < at(Call::Stop).unwrap());
}

#[test]
fn a_preference_that_moves_the_clock_closes_the_popup() {
    let mut runtime = popup_open();
    apply(
        &mut runtime,
        Preferences {
            x_offset_dip: -40,
            ..app_calendar()
        },
    );
    assert_eq!(popup_calls(&take(&mut runtime)), vec![Call::ClosePopup]);
}

#[test]
fn the_menu_and_the_notification_strip_close_the_popup_first() {
    let mut runtime = popup_open();
    runtime.handle(Input::Action(UserAction::ShowMenu(None)));
    let calls = take(&mut runtime);
    let close = calls.iter().position(|c| *c == Call::ClosePopup).unwrap();
    let menu = calls
        .iter()
        .position(|c| matches!(c, Call::ShowMenu(..)))
        .unwrap();
    assert!(close < menu);

    let mut runtime = popup_open();
    runtime.handle(Input::Action(UserAction::Notifications(key(0, 1))));
    assert_eq!(
        popup_calls(&take(&mut runtime)),
        vec![Call::ClosePopup, Call::OpenCalendar(key(0, 1))]
    );
}

#[test]
fn an_auto_hidden_taskbar_leaves_the_popup_open() {
    let mut runtime = popup_open();
    observe_bar(&mut runtime, |o| o.rect = Some(rect(0, 1078, 1920, 48)));
    let calls = take(&mut runtime);
    assert!(
        calls.contains(&Call::Hide(key(0, 1))),
        "the clock slid away"
    );
    assert!(popup_calls(&calls).is_empty());
}

#[test]
fn an_open_popup_moves_today_at_midnight_on_the_clock_timer() {
    let mut runtime = with_popup();
    runtime.platform.now = wall("2026-10-14T23:59:30+00:00");
    click(&mut runtime, 1);
    take(&mut runtime);
    runtime.platform.now = wall("2026-10-14T23:59:59+00:00");
    runtime.handle(Input::Timer);
    assert!(popup_calls(&take(&mut runtime)).is_empty());

    runtime.platform.now = wall("2026-10-15T00:00:00+00:00");
    runtime.handle(Input::Timer);
    let calls = popup_calls(&take(&mut runtime));
    let [Call::UpdatePopup(look)] = &calls[..] else {
        panic!("{calls:?}");
    };
    assert_eq!(look.today, runtime.platform.now.date());
    runtime.handle(Input::Timer);
    assert!(popup_calls(&take(&mut runtime)).is_empty());
}

#[test]
fn the_clock_and_the_calendar_agree_on_iso_weeks_across_new_year() {
    use crate::calendar::DayLine;
    use clock_core::{calendar::CalendarState, format::PRESETS};

    for (first_monday, last_iso_year, last_week) in [
        ("2020-12-28T00:00:00+01:00", 2020, 53),
        ("2021-12-27T00:00:00+01:00", 2021, 52),
    ] {
        let first = wall(first_monday);
        let mut platform = Fake::new();
        platform.now = first - time::Duration::minutes(1);
        let preferences = Preferences {
            format: PRESETS[0].format.into(),
            ..app_calendar()
        };
        let mut runtime = Runtime::new(platform, preferences.validate().unwrap());
        runtime.start();
        discover(&mut runtime, 0, vec![bar(0, 1, true)]);
        click(&mut runtime, 1);
        take(&mut runtime);

        // Check the whole final ISO week, then the transition from Sunday to Monday.
        for day in 0..=7 {
            let at = first + time::Duration::days(day);
            let date = at.date();
            let weekday = (day % 7 + 1) as usize;
            let (iso_year, week) = if day == 7 {
                (last_iso_year + 1, 1)
            } else {
                (last_iso_year, last_week)
            };
            let expected = format!("{:02}{week:02}.{weekday}", iso_year % 100);

            runtime.platform.now = at;
            runtime.handle(Input::Timer);
            let calls = take(&mut runtime);
            assert_eq!(
                painted_lines(&calls),
                [expected.as_str()],
                "clock on {date}"
            );
            let popup = popup_calls(&calls);
            let [Call::UpdatePopup(look)] = popup.as_slice() else {
                panic!("expected a calendar update on {date}, got {calls:?}");
            };
            assert_eq!(look.today, date);
            assert_eq!(
                DayLine::new(&look.format, date).text(),
                expected,
                "calendar on {date}"
            );

            let grid = CalendarState::new(date).grid();
            let row = grid
                .weeks
                .iter()
                .find(|row| row.days.iter().any(|cell| cell.date == date))
                .unwrap();
            assert_eq!(
                (row.iso_week.year, row.iso_week.week),
                (iso_year, week),
                "week label on {date}"
            );
            assert_eq!(row.days[weekday - 1].date, date, "weekday column on {date}");
        }
    }
}

#[test]
fn an_open_popup_follows_the_appearance_and_closes_if_it_cannot_redraw() {
    let mut runtime = popup_open();
    runtime.platform.appearance = SystemAppearance::Dark;
    runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
    let calls = popup_calls(&take(&mut runtime));
    let [Call::UpdatePopup(look)] = &calls[..] else {
        panic!("{calls:?}");
    };
    assert_eq!(look.appearance, SystemAppearance::Dark);

    runtime.platform.popup_fails = true;
    runtime.platform.appearance = SystemAppearance::Light;
    runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
    assert!(matches!(
        popup_calls(&take(&mut runtime))[..],
        [Call::UpdatePopup(_), Call::ClosePopup]
    ));
}

#[test]
fn an_open_popup_follows_a_changed_clock_format() {
    let mut runtime = popup_open();
    apply(
        &mut runtime,
        Preferences {
            format: "%A %H:%M".into(),
            ..app_calendar()
        },
    );
    let calls = popup_calls(&take(&mut runtime));
    let [Call::UpdatePopup(look)] = &calls[..] else {
        panic!("{calls:?}");
    };
    assert_eq!(look.format, CompiledFormat::parse("%A %H:%M").unwrap());
}

#[test]
fn an_open_popup_follows_a_newly_applied_theme() {
    let mut runtime = popup_open();
    let theme = clock_core::CalendarTheme::BuiltIn(clock_core::BuiltInTheme::Plum);
    apply(
        &mut runtime,
        Preferences {
            calendar_theme: theme.clone(),
            ..app_calendar()
        },
    );
    let calls = popup_calls(&take(&mut runtime));
    let [Call::UpdatePopup(look)] = &calls[..] else {
        panic!("{calls:?}");
    };
    assert_eq!(look.calendar_theme, theme);
}

#[test]
fn an_open_popup_follows_newly_applied_layout_options() {
    let mut runtime = popup_open();
    use clock_core::CalendarSpacing::{Comfortable, Compact, Large};
    // Through every spacing and choice of parts, and back to the default.
    let every = [Compact, Large, Comfortable]
        .into_iter()
        .flat_map(|spacing| {
            (0..32u8)
                .rev()
                .map(move |bits| clock_core::CalendarOptions {
                    spacing,
                    hide_today: bits & 1 != 0,
                    hide_selected_day: bits & 2 != 0,
                    hide_week_numbers: bits & 4 != 0,
                    view: clock_core::CalendarView::ALL[usize::from(bits / 8)],
                })
        });
    for options in every {
        apply(
            &mut runtime,
            Preferences {
                calendar_options: options,
                ..app_calendar()
            },
        );
        let calls = popup_calls(&take(&mut runtime));
        let [Call::UpdatePopup(look)] = &calls[..] else {
            panic!("{calls:?}");
        };
        assert_eq!(look.calendar_options, options);
    }
}

#[test]
fn a_popup_that_cannot_open_falls_back_to_the_windows_calendar_and_keeps_the_clock() {
    let mut runtime = with_popup();
    runtime.platform.popup_fails = true;
    let anchor = anchor_of(&runtime, 1);
    click(&mut runtime, 1);
    let calls = take(&mut runtime);
    assert_eq!(
        calls,
        vec![Call::OpenPopup(anchor), Call::OpenCalendar(key(0, 1))]
    );
    assert!(
        runtime
            .diagnostics()
            .taskbars
            .iter()
            .all(|t| t.reason.is_none())
    );
    // The fallback is one activation like any other.
    click(&mut runtime, 1);
    assert!(take(&mut runtime).is_empty());
}

#[test]
fn a_launch_click_action_never_opens_the_popup() {
    let mut runtime = with_popup();
    apply(
        &mut runtime,
        Preferences {
            click_action: ClickAction::Launch("C:\\Tools\\clock.bat".into()),
            ..all_monitors()
        },
    );
    take(&mut runtime);
    click(&mut runtime, 1);
    assert!(matches!(take(&mut runtime)[..], [Call::Launch(_)]));
}

#[test]
fn choosing_another_action_closes_the_popup_and_is_used_by_the_next_click() {
    for (action, expected) in [
        (ClickAction::Calendar, Call::OpenCalendar(key(0, 1))),
        (
            ClickAction::Launch("C:\\Tools\\clock.bat".into()),
            Call::Launch("C:\\Tools\\clock.bat".into()),
        ),
    ] {
        let mut runtime = popup_open();
        apply(
            &mut runtime,
            Preferences {
                click_action: action,
                ..all_monitors()
            },
        );
        assert_eq!(popup_calls(&take(&mut runtime)), vec![Call::ClosePopup]);
        // The pop-up that was open does not make this click a "close".
        click(&mut runtime, 1);
        assert_eq!(popup_calls(&take(&mut runtime)), vec![expected]);
    }
}

#[test]
fn applying_other_settings_leaves_the_popup_open() {
    let mut runtime = popup_open();
    apply(
        &mut runtime,
        Preferences {
            update_check_enabled: true,
            ..app_calendar()
        },
    );
    assert!(popup_calls(&take(&mut runtime)).is_empty());
}

#[test]
fn the_platform_is_told_the_click_action_for_the_help_text() {
    let mut runtime = shown(Monitors::All);
    apply(&mut runtime, app_calendar());
    // Unrelated settings do not repeat it.
    apply(
        &mut runtime,
        Preferences {
            update_check_enabled: true,
            ..app_calendar()
        },
    );
    let launch = ClickAction::Launch("C:\\Tools\\clock.bat".into());
    apply(
        &mut runtime,
        Preferences {
            click_action: launch.clone(),
            ..all_monitors()
        },
    );
    assert_eq!(
        runtime.platform.click_actions,
        vec![ClickAction::Calendar, ClickAction::AppCalendar, launch]
    );
}

// ---- matching the taskbar -----------------------------------------------

/// Both clocks up, the primary taskbar dark and the other one bright.
fn matched() -> Runtime<Fake> {
    let mut runtime = runtime(Monitors::All);
    runtime.platform.appearance = SystemAppearance::Dark;
    runtime.handle(Input::Signal(Signal::SettingsChanged));
    runtime.platform.taskbar_colors = BTreeMap::from([(1, 30), (2, 220)]);
    // Past the settle time of the appearance change above.
    advance(&mut runtime, SETTLE);
    discover(&mut runtime, 0, vec![bar(0, 1, true), bar(0, 2, true)]);
    take(&mut runtime);
    runtime
}
/// The background and text value painted on a taskbar.
fn painted_on(runtime: &Runtime<Fake>, id: u64) -> Option<(u8, u8)> {
    let colors = runtime.platform.painted_colors[&id]?;
    Some((colors.background.r, colors.text.r))
}
fn reads(runtime: &mut Runtime<Fake>) -> Vec<(u64, bool)> {
    std::mem::take(&mut runtime.platform.reads)
}

#[test]
fn each_taskbar_is_read_and_painted_with_its_own_color() {
    let mut runtime = matched();
    assert_eq!(reads(&mut runtime), [(1, true), (2, true)]);
    assert_eq!(painted_on(&runtime, 1), Some((30, 255)));
    assert_eq!(painted_on(&runtime, 2), Some((220, 0)));
}

#[test]
fn the_regular_check_never_hides_and_repaints_only_a_real_change() {
    let mut runtime = matched();
    reads(&mut runtime);
    advance(&mut runtime, CHECK_INTERVAL - Duration::from_secs(1));
    assert_eq!(reads(&mut runtime), []);
    runtime.platform.taskbar_colors.insert(1, 32);
    advance(&mut runtime, Duration::from_secs(1));
    assert_eq!(reads(&mut runtime), [(1, false), (2, false)]);
    assert_eq!(paints(&take(&mut runtime)), 0, "noise");
    runtime.platform.taskbar_colors.insert(1, 90);
    advance(&mut runtime, CHECK_INTERVAL);
    let calls = take(&mut runtime);
    assert_eq!(paints(&calls), 1);
    assert!(!calls.iter().any(|call| matches!(call, Call::Hide(_))));
    assert_eq!(painted_on(&runtime, 1), Some((90, 255)));
    assert!(reads(&mut runtime).iter().all(|(_, may_hide)| !may_hide));
}

#[test]
fn a_new_wallpaper_is_read_after_the_cross_fade() {
    let mut runtime = matched();
    reads(&mut runtime);
    runtime.handle(Input::Signal(Signal::WallpaperChanged));
    advance(&mut runtime, Duration::from_millis(500));
    assert_eq!(reads(&mut runtime), []);
    runtime.platform.taskbar_colors.insert(2, 40);
    advance(&mut runtime, SETTLE);
    assert_eq!(reads(&mut runtime), [(1, true), (2, true)]);
    assert_eq!(painted_on(&runtime, 2), Some((40, 255)));
    advance(&mut runtime, RECOVERY_POLL);
    assert_eq!(reads(&mut runtime), [], "once");
}

#[test]
fn an_appearance_change_uses_the_windows_colors_until_the_new_color_is_read() {
    let mut runtime = matched();
    runtime.platform.appearance = SystemAppearance::Light;
    runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
    assert_eq!(painted_on(&runtime, 1), None);
    runtime.platform.taskbar_colors = BTreeMap::from([(1, 230), (2, 240)]);
    advance(&mut runtime, SETTLE);
    assert_eq!(painted_on(&runtime, 1), Some((230, 0)));
    assert_eq!(painted_on(&runtime, 2), Some((240, 0)));
}

#[test]
fn nothing_is_read_while_hidden_locked_or_unused() {
    let idle = |runtime: &mut Runtime<Fake>| {
        reads(runtime);
        advance(runtime, CHECK_INTERVAL);
        reads(runtime)
    };
    let mut runtime = matched();
    observe_bar(&mut runtime, |observation| observation.fullscreen = true);
    assert_eq!(idle(&mut runtime), [(2, false)], "the other one only");

    let mut runtime = matched();
    runtime.platform.user_away = true;
    runtime.handle(Input::Signal(Signal::SessionLocked));
    assert_eq!(idle(&mut runtime), []);

    let mut runtime = matched();
    runtime.platform.appearance = SystemAppearance::HighContrast {
        background: crate::theme::Rgb::new(0, 0, 0),
        foreground: crate::theme::Rgb::new(255, 255, 255),
    };
    runtime.handle(Input::Signal(Signal::AppearanceMaybeChanged));
    assert_eq!(idle(&mut runtime), []);

    let mut runtime = matched();
    let own = Preferences {
        background_color: Some(clock_core::FontColor::new(90, 0, 120)),
        ..all_monitors()
    };
    apply(&mut runtime, own.clone());
    assert_eq!(idle(&mut runtime), []);
    // A cover over the Windows clock still shows the taskbar's color.
    apply(
        &mut runtime,
        Preferences {
            clock_on_left: true,
            cover_windows_clock: true,
            ..own
        },
    );
    assert_eq!(idle(&mut runtime), [(1, false), (2, false)]);
}

#[test]
fn a_replaced_explorer_takes_its_taskbar_colors_with_it() {
    let mut runtime = matched();
    reads(&mut runtime);
    runtime.handle(Input::Signal(Signal::TaskbarCreated));
    advance(&mut runtime, TOPOLOGY_SETTLE);
    discover(&mut runtime, 1, vec![bar(1, 1, true)]);
    assert_eq!(reads(&mut runtime), [(1, true)], "a first read again");
}

#[test]
fn settings_reads_each_monitors_taskbar_from_what_the_clock_measured() {
    let mut runtime = matched();
    reads(&mut runtime);
    let first = bar(0, 1, true);
    let clock = first.clock_rect.unwrap();
    let dips = |px: i32| px * 96 / first.dpi as i32;
    let reading = runtime.taskbar_reading(first.monitor_rect, SystemAppearance::Dark);
    assert_eq!(reading.colors.map(|colors| colors.background.r), Some(30));
    assert_eq!(
        reading.clock,
        Some((dips(clock.width()), dips(clock.height())))
    );
    // Colors read for another appearance are not this one's.
    let other = runtime.taskbar_reading(first.monitor_rect, SystemAppearance::Light);
    assert_eq!(other.colors, None);
    assert_eq!(other.clock, reading.clock);
    assert_eq!(
        runtime.taskbar_reading(rect(-800, 0, 800, 600), SystemAppearance::Dark),
        TaskbarReading::default()
    );
    assert_eq!(reads(&mut runtime), [], "nothing is read for it");
}

// ---- Day and month names -------------------------------------------------

fn named(windows_date_names: bool) -> Preferences {
    Preferences {
        format: "%A %d %B".into(),
        windows_date_names,
        ..all_monitors()
    }
}
fn painted_lines(calls: &[Call]) -> Vec<String> {
    calls
        .iter()
        .filter_map(|call| match call {
            Call::Paint(_, lines) => Some(lines.join("\n")),
            _ => None,
        })
        .collect()
}
fn region_changed(runtime: &mut Runtime<Fake>) {
    runtime.handle(Input::Signal(Signal::RegionChanged));
}

#[test]
fn names_are_not_read_while_the_switch_is_off() {
    let mut runtime = shown(Monitors::All);
    apply(&mut runtime, named(false));
    region_changed(&mut runtime);
    advance(&mut runtime, Duration::from_secs(5));
    assert_eq!(runtime.platform.name_reads, 0);
    assert!(
        painted_lines(&take(&mut runtime))
            .iter()
            .all(|text| text == "Wednesday 14 October")
    );
}

#[test]
fn names_are_read_at_start_and_again_only_when_the_region_changes() {
    let preferences = named(true).validate().unwrap();
    let mut runtime = Runtime::new(Fake::new(), preferences);
    runtime.start();
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    assert_eq!(painted_lines(&take(&mut runtime)), ["woensdag 14 oktober"]);
    for _ in 0..3 {
        runtime.handle(Input::Timer);
    }
    // Saved preferences never carry names.
    apply(&mut runtime, named(true));
    assert_eq!(runtime.platform.name_reads, 1);

    take(&mut runtime);
    let builds = WorstCase::builds();
    region_changed(&mut runtime);
    assert_eq!(runtime.platform.name_reads, 2);
    assert_eq!(WorstCase::builds(), builds, "the same names");

    runtime.platform.date_names = Names::default();
    region_changed(&mut runtime);
    assert_eq!(WorstCase::builds(), builds + 1);
    assert_eq!(
        painted_lines(&take(&mut runtime)).last().unwrap(),
        "Wednesday 14 October"
    );
}

#[test]
fn an_open_popup_follows_the_names() {
    let mut runtime = popup_open();
    apply(
        &mut runtime,
        Preferences {
            windows_date_names: true,
            ..app_calendar()
        },
    );
    let calls = popup_calls(&take(&mut runtime));
    let [Call::UpdatePopup(look)] = &calls[..] else {
        panic!("{calls:?}");
    };
    assert_eq!(*look.format.names(), crate::test_names::dutch());

    runtime.platform.date_names = Names::default();
    region_changed(&mut runtime);
    let calls = popup_calls(&take(&mut runtime));
    let [Call::UpdatePopup(look)] = &calls[..] else {
        panic!("{calls:?}");
    };
    assert_eq!(*look.format.names(), Names::default());
}

// ---- Tooltip -------------------------------------------------------------

#[test]
fn the_tooltip_is_handed_over_at_start_and_when_it_changes() {
    let full_date = CompiledFormat::parse(clock_core::TOOLTIP_FORMAT).unwrap();
    let mut runtime = shown(Monitors::All);
    assert_eq!(runtime.platform.tooltips, [Some(full_date.clone())]);
    // Another setting leaves it alone.
    apply(&mut runtime, all_monitors());
    apply(
        &mut runtime,
        Preferences {
            format: "%M".into(),
            ..all_monitors()
        },
    );
    assert_eq!(runtime.platform.tooltips.len(), 1);

    let off = Preferences {
        tooltip: false,
        ..all_monitors()
    };
    apply(&mut runtime, off);
    assert_eq!(runtime.platform.tooltips.last(), Some(&None));

    apply(&mut runtime, named(true));
    let dutch = full_date.with_names(crate::test_names::dutch());
    assert_eq!(runtime.platform.tooltips.last(), Some(&Some(dutch)));

    runtime.platform.date_names = Names::default();
    let before = runtime.platform.tooltips.len();
    region_changed(&mut runtime);
    assert_eq!(runtime.platform.tooltips.len(), before + 1);
}

fn zoned(format: &str, zone: Option<&str>) -> ValidatedPreferences {
    Preferences {
        format: format.into(),
        second_zone: zone.map(Into::into),
        tooltip: false,
        ..Preferences::default()
    }
    .validate()
    .unwrap()
}
fn zone_clock(now: &str, format: &str, zone: Option<&str>) -> Runtime<Fake> {
    let mut platform = Fake::new();
    platform.now = wall(now);
    let mut runtime = Runtime::new(platform, zoned(format, zone));
    runtime.start();
    discover(&mut runtime, 0, vec![bar(0, 1, true)]);
    runtime
}
fn painted(calls: &[Call]) -> Vec<String> {
    calls
        .iter()
        .filter_map(|call| match call {
            Call::Paint(_, lines) => Some(lines.join("\n")),
            _ => None,
        })
        .collect()
}
const BOTH: &str = "%H:%M / %{%H:%M%}";

#[test]
fn the_second_zone_follows_its_own_daylight_saving_on_the_next_tick() {
    let mut runtime = zone_clock(
        "2026-03-08T07:59:00+01:00",
        BOTH,
        Some("Eastern Standard Time"),
    );
    assert_eq!(painted(&take(&mut runtime)), ["07:59 / 01:59"]);
    runtime.platform.now = wall("2026-03-08T08:00:00+01:00");
    runtime.handle(Input::Timer);
    assert_eq!(painted(&take(&mut runtime)), ["08:00 / 03:00"]);
    assert_eq!(
        runtime.platform.zone_loads,
        [Some("Eastern Standard Time".into())],
        "the rules were read once, not on a tick"
    );
    assert_eq!(runtime.diagnostics().second_zone, SecondZone::Used);
}

#[test]
fn the_clock_wakes_for_a_date_that_only_the_second_zone_reaches() {
    let mut runtime = zone_clock(
        "2026-12-31T19:14:30+01:00",
        "%d / %{%d%}",
        Some("Nepal Standard Time"),
    );
    let calls = take(&mut runtime);
    assert_eq!(painted(&calls), ["31 / 31"]);
    assert!(calls.contains(&Call::Timer(Duration::from_secs(30))));
    runtime.platform.now = wall("2026-12-31T19:15:00+01:00");
    runtime.handle(Input::Timer);
    assert_eq!(painted(&take(&mut runtime)), ["31 / 01"]);
}

#[test]
fn a_zone_is_only_read_while_something_shows_it() {
    let mut runtime = zone_clock("2026-05-01T12:00:00Z", "%H:%M", Some("India Standard Time"));
    runtime.handle(Input::Timer);
    runtime.handle(Input::Signal(Signal::TimeChanged));
    assert_eq!(runtime.platform.zone_loads, [None]);
    assert_eq!(runtime.platform.zone_reads, 0);
    assert_eq!(runtime.diagnostics().second_zone, SecondZone::Unused);
    take(&mut runtime);

    // The first paint of a new part already has its time.
    runtime.handle(Input::Preferences(zoned(BOTH, Some("India Standard Time"))));
    assert_eq!(painted(&take(&mut runtime)), ["12:00 / 17:30"]);
    // Another zone is never shown with the old one's time.
    runtime.handle(Input::Preferences(zoned(BOTH, Some("Nepal Standard Time"))));
    assert_eq!(painted(&take(&mut runtime)), ["12:00 / 17:45"]);

    // A change of the zone settings reads the rules again.
    runtime
        .platform
        .zones
        .insert("Nepal Standard Time", (OffsetDateTime::UNIX_EPOCH, 0, 0));
    runtime.handle(Input::Timer);
    assert!(painted(&take(&mut runtime)).is_empty(), "not on a tick");
    runtime.handle(Input::Signal(Signal::TimeChanged));
    assert_eq!(painted(&take(&mut runtime)), ["12:00 / 12:00"]);

    // The tooltip alone needs the rules too.
    let tooltip_only = Preferences {
        second_zone: Some("India Standard Time".into()),
        tooltip_format: "%{%H%}".into(),
        ..Preferences::default()
    }
    .validate()
    .unwrap();
    runtime.handle(Input::Preferences(tooltip_only));
    assert_eq!(
        runtime.platform.zone_loads.last(),
        Some(&Some("India Standard Time".into()))
    );
}

#[test]
fn a_zone_this_pc_lacks_and_none_at_all_show_no_time() {
    for (zone, state) in [
        (Some("No Such Standard Time"), SecondZone::Unknown),
        (None, SecondZone::Missing),
    ] {
        let mut runtime = zone_clock("2026-05-01T12:00:00Z", BOTH, zone);
        assert_eq!(painted(&take(&mut runtime)), ["12:00 / --:--"]);
        assert_eq!(runtime.diagnostics().second_zone, state);
        assert_eq!(
            runtime.state().preferences().second_zone(),
            zone,
            "the choice is kept"
        );
    }
}
