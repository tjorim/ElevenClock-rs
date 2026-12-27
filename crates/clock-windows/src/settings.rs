//! The native Settings window.
//!
//! A standard Win32 dialog (`settings.rc`) with a tab strip and seven page dialogs:
//! Date and time, Appearance, Startup, Support, Templates, Interaction and
//! Position. The dialog manager owns fonts,
//! DPI-v2 layout, tab order and mnemonics. This file only reads and writes
//! controls: every rule (validation, preview, fit, Apply/Cancel/Reset, recovery)
//! lives in `settings_model`.
//!
//! Window procedures never touch application state. They queue a small
//! [`UiEvent`], and [`SettingsWindow::service`] handles the queue on the UI thread
//! after the message returns, with the runtime in hand. That keeps callbacks
//! re-entrancy free (Apply may show a message box and call back into the runtime)
//! and lets the same loop that serves the clock serve this window.
use crate::bindings::*;
use crate::{
    calendar::themes,
    logging, managed,
    preferences_store::{PreferenceSession, PreferencesStore},
    runtime::{Diagnostics, Input, Platform, Reason, Runtime},
    settings_model::{
        ApplyOutcome, ClickChoice, FONT_MAX, FONT_MIN, Field, SettingsController, TOKEN_HELP,
    },
    startup::{self, RegistryRunKey, StartupController, StartupState, current_executable},
    support::{
        self, Clipboard, Environment, Progress, RefreshWatch, WindowsClipboard, copy_message,
    },
    template_protocol::{Links, should_offer},
    update_check::{self, CheckResult, Failure, UpdateAccess, UpdateRuntime, native::Worker},
    update_policy, whats_new,
};
use clock_core::{
    CalendarOptions, CalendarSpacing, CalendarTheme, CalendarView, ClockLocation, FontColor,
    Monitors, TextAlignment, Theme, format::PRESETS, template::TemplateError,
};
use std::{cell::Cell, cell::RefCell, fmt, time::Instant};
use windows_core::{PCWSTR, PWSTR, w};

// Resource ids shared with `settings.rc`, the hosted UI checks and the tests.
const DIALOG: usize = 101;
/// Status text while a manual update check is in flight.
const CHECKING_STATUS: &str = "Checking…";
const PAGE_DATE: i32 = 111;
const PAGE_APPEARANCE: i32 = 112;
const PAGE_STARTUP: i32 = 113;
const PAGE_SUPPORT: i32 = 114;
const PAGE_TEMPLATES: i32 = 115;
const PAGE_INTERACTION: i32 = 116;
const PAGE_POSITION: i32 = 117;
/// The banner of an update: a child dialog over the introduction line.
const BANNER: i32 = 118;
const ID_BANNER_TEXT: i32 = 1120;
const ID_BANNER_WHATS_NEW: i32 = 1121;
const ID_BANNER_DISMISS: i32 = 1122;
const PAGES: [i32; 7] = [
    PAGE_DATE,
    PAGE_APPEARANCE,
    PAGE_STARTUP,
    PAGE_SUPPORT,
    PAGE_TEMPLATES,
    PAGE_INTERACTION,
    PAGE_POSITION,
];
const PAGE_TITLES: [&str; 7] = [
    "Date and time",
    "Appearance",
    "Startup",
    "Support",
    "Templates",
    "Interaction",
    "Position",
];
pub const ID_TEMPLATE_NAME: i32 = 1601;
pub const ID_TEMPLATE_LIST: i32 = 1602;
pub const ID_TEMPLATE_SAVE: i32 = 1603;
pub const ID_TEMPLATE_LOAD: i32 = 1604;
pub const ID_TEMPLATE_DELETE: i32 = 1605;
pub const ID_TEMPLATE_SHARE: i32 = 1606;
pub const ID_TEMPLATE_LINK: i32 = 1607;
pub const ID_TEMPLATE_REVIEW: i32 = 1608;
pub const ID_TEMPLATE_WEBSITE: i32 = 1609;
pub const ID_TEMPLATE_PROTOCOL: i32 = 1610;

pub const ID_TAB: i32 = 1100;
const ID_INTRO: i32 = 1101;
const ID_STATUS: i32 = 1102;
pub const ID_EXIT: i32 = 1003;
pub const ID_RESET: i32 = 1104;
pub const ID_APPLY: i32 = 1105;
const ID_ANCHOR: i32 = 1106;
pub const ID_PRESET: i32 = 1201;
pub const ID_FORMAT: i32 = 1202;
const ID_FORMAT_ERROR: i32 = 1203;
pub const ID_PREVIEW: i32 = 1204;
const ID_TOKENS: i32 = 1205;

pub const ID_MONITORS_PRIMARY: i32 = 1301;
pub const ID_MONITORS_ALL: i32 = 1302;
pub const ID_FONT: i32 = 1303;
const ID_FONT_SPIN: i32 = 1304;
const ID_FONT_ERROR: i32 = 1305;
pub const ID_THEME: i32 = 1306;
const ID_BOLD: i32 = 1307;
const ID_COVER: i32 = 1317;
const ID_ITALIC: i32 = 1308;
const ID_ALIGNMENT: i32 = 1319;
const ID_CUSTOM_COLOR: i32 = 1309;
const ID_COLOR_PICK: i32 = 1310;
const ID_FONT_FAMILY: i32 = 1311;
const ID_CUSTOM_BACKGROUND: i32 = 1340;
const ID_BACKGROUND_PICK: i32 = 1341;
const ID_COLOR_WARNING: i32 = 1342;
const ID_CLICK_CALENDAR: i32 = 1312;
const ID_CLICK_LAUNCH: i32 = 1313;
const ID_CLICK_PATH: i32 = 1314;
const ID_CLICK_BROWSE: i32 = 1315;
const ID_CLICK_ERROR: i32 = 1316;
const ID_CLICK_APP_CALENDAR: i32 = 1318;
const ID_CALENDAR_THEME: i32 = 1329;
const ID_THEMES_FOLDER: i32 = 1330;
const ID_THEME_NOTICE: i32 = 1331;
const ID_CALENDAR_TODAY: i32 = 1351;
const ID_CALENDAR_DAY: i32 = 1352;
const ID_CALENDAR_SPACING: i32 = 1353;
const ID_CALENDAR_WEEKS: i32 = 1354;
const ID_CALENDAR_VIEW: i32 = 1355;
const ID_EXTRA_WIDTH: i32 = 1320;
const ID_X_OFFSET: i32 = 1321;
const ID_LAYOUT_ERROR: i32 = 1322;
const ID_CLOCK_LEFT: i32 = 1323;
const ID_COVER_CLOCK: i32 = 1324;
const ID_SECOND_CLOCK: i32 = 1325;
const ID_LOCATION: i32 = 1326;
const ID_Y_OFFSET: i32 = 1327;
const ID_PIN_DESKTOP: i32 = 1328;
/// The entries of the location list, in the order shown.
const LOCATIONS: [(ClockLocation, &str); 3] = [
    (ClockLocation::Taskbar, "On the taskbar"),
    (ClockLocation::ScreenTop, "Top of the screen"),
    (ClockLocation::ScreenBottom, "Bottom of the screen"),
];
const VIEWS: [(CalendarView, &str); 4] = [
    (CalendarView::Month, "One month"),
    (CalendarView::Continuous, "Continuous weeks"),
    (CalendarView::Stacked, "Months, stacked"),
    (CalendarView::SideBySide, "Months, side by side"),
];
const SPACINGS: [(CalendarSpacing, &str); 3] = [
    (CalendarSpacing::Compact, "Compact"),
    (CalendarSpacing::Comfortable, "Comfortable"),
    (CalendarSpacing::Large, "Large"),
];

/// Startup page: the status text, the checkbox that is the registration itself,
/// Repair startup entry, and the line that says how the last of those went.
const ID_STARTUP_INFO: i32 = 1401;
pub const ID_STARTUP_CHECK: i32 = 1402;
pub const ID_STARTUP_REPAIR: i32 = 1404;
const ID_STARTUP_FEEDBACK: i32 = 1405;
/// Support page: status text, Refresh status, the report preview, Copy
/// diagnostics, and the line that says how the last of those went.
const ID_SUPPORT_INFO: i32 = 1501;
pub const ID_SUPPORT_REFRESH: i32 = 1502;
pub const ID_SUPPORT_REPORT: i32 = 1503;
pub const ID_SUPPORT_COPY: i32 = 1504;
const ID_SUPPORT_FEEDBACK: i32 = 1505;
const ID_SUPPORT_FILE_ISSUE: i32 = 1506;
const ID_SUPPORT_CONTACT_IT: i32 = 1507;
const ID_SUPPORT_RESTART: i32 = 1508;
const ID_SUPPORT_LOGS: i32 = 1509;
/// Opens the website's page of changes. Present in every mode.
const ID_SUPPORT_WHATS_NEW: i32 = 1510;
/// Also on the Support page: the version and the update controls.
pub const ID_VERSION: i32 = 1107;
pub const ID_UPDATES: i32 = 1108;
pub const ID_CHECK_NOW: i32 = 1109;
pub const ID_AUTO_UPDATE: i32 = 1110;
/// Stands in for the update controls while the machine policy turns checks off.
const ID_UPDATE_POLICY: i32 = 1111;

const EN_CHANGE: u32 = 0x0300;

/// Native failures are retained for developer investigation, with a GUI error
/// surface for users. No stdout, console attachment or implicit fallback.
#[derive(Debug)]
pub struct PlatformError {
    context: &'static str,
    source: windows_core::Error,
}
impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.context, self.source)
    }
}
impl std::error::Error for PlatformError {}
impl From<windows_core::Error> for PlatformError {
    fn from(source: windows_core::Error) -> Self {
        Self::new("ElevenClock-rs could not start", source)
    }
}
impl PlatformError {
    pub fn new(context: &'static str, source: windows_core::Error) -> Self {
        Self { context, source }
    }
    /// An error with no underlying Win32 failure, such as an unresponsive peer.
    pub fn message(context: &'static str) -> Self {
        Self::new(
            context,
            windows_core::Error::new(windows_core::HRESULT(0x80004005u32 as i32), "Failed"),
        )
    }
    pub fn show(&self) {
        let text: Vec<u16> = self.to_string().encode_utf16().chain(Some(0)).collect();
        // SAFETY: text is NUL terminated and lives throughout this synchronous call.
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                w!("ElevenClock-rs"),
                (MB_OK | MB_ICONERROR) as u32,
            );
        }
    }
}

/// What a window procedure saw. Values only.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum UiEvent {
    Command { id: i32, code: u32 },
    PageChanged,
    Relayout,
    Close,
}

thread_local! {
    /// The one open Settings window of this (UI) thread, or null.
    static OPEN: Cell<isize> = const { Cell::new(0) };
    static EVENTS: RefCell<Vec<UiEvent>> = const { RefCell::new(Vec::new()) };
    /// True while this file changes controls itself, so its own edits do not come
    /// back as user input.
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Posted to the dialog after each queued event. Input that arrives as a *sent*
/// message (assistive technology and automation setting a control's text) never
/// makes `GetMessageW` return on its own; this posted message does, so the loop
/// services the queue promptly.
const WM_WAKE_SERVICE: u32 = WM_APP as u32 + 10;

fn queue(event: UiEvent) {
    EVENTS.with_borrow_mut(|events| events.push(event));
    if let Some(dialog) = open_dialog() {
        // SAFETY: posting is thread-safe; a full queue only delays servicing to the
        // next message.
        let _ = unsafe { PostMessageW(Some(dialog), WM_WAKE_SERVICE, 0, 0) };
    }
}
fn take_events() -> Vec<UiEvent> {
    EVENTS.with_borrow_mut(std::mem::take)
}
fn quietly<R>(f: impl FnOnce() -> R) -> R {
    QUIET.set(true);
    let result = f();
    QUIET.set(false);
    result
}
fn open_dialog() -> Option<HWND> {
    let hwnd = OPEN.get();
    (hwnd != 0).then_some(hwnd as *mut _)
}

// ---- control helpers (every handle is looked up fresh; none is stored) ----

fn item(parent: HWND, id: i32) -> HWND {
    // SAFETY: plain lookup; a missing control yields a null handle that every
    // helper below tolerates.
    unsafe { GetDlgItem(Some(parent), id) }
}
fn page(dialog: HWND, page: i32) -> HWND {
    item(dialog, page)
}
fn control(dialog: HWND, page_id: i32, id: i32) -> HWND {
    item(page(dialog, page_id), id)
}
fn send(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> isize {
    // SAFETY: documented control messages with plain-integer or live-pointer
    // arguments; a null or stale handle only fails the call.
    unsafe { SendMessageW(hwnd, message, wparam, lparam) }
}
fn get_text(hwnd: HWND) -> String {
    // SAFETY: the buffer is sized from the reported length plus the terminator.
    unsafe {
        let length = GetWindowTextLengthW(hwnd).max(0) as usize;
        let mut buffer = vec![0u16; length + 1];
        let copied =
            GetWindowTextW(hwnd, PWSTR(buffer.as_mut_ptr()), buffer.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&buffer[..copied])
    }
}
/// The text of a combo box's selected list item.
fn selected_item(combo: HWND) -> Option<String> {
    let index = usize::try_from(send(combo, CB_GETCURSEL as u32, 0, 0)).ok()?;
    let length = usize::try_from(send(combo, CB_GETLBTEXTLEN as u32, index, 0)).ok()?;
    let mut buffer = vec![0u16; length + 1];
    let copied = send(
        combo,
        CB_GETLBTEXT as u32,
        index,
        buffer.as_mut_ptr() as isize,
    );
    let copied = usize::try_from(copied).ok()?.min(length);
    Some(String::from_utf16_lossy(&buffer[..copied]))
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
/// Edit and static controls need CRLF line breaks to show them.
fn control_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}
/// Write only a changed value: rewriting an edit resets its caret and selection.
/// Returns whether the text changed.
fn set_text(hwnd: HWND, text: &str) -> bool {
    let text = control_text(text);
    if get_text(hwnd) == text {
        return false;
    }
    let buffer = wide(&text);
    // SAFETY: NUL-terminated buffer alive for the call.
    let _ = unsafe { SetWindowTextW(hwnd, PCWSTR(buffer.as_ptr())) };
    true
}
fn enable(dialog: HWND, hwnd: HWND, enabled: bool) {
    // SAFETY: simple focus and enable calls on live child windows. A disabled
    // control cannot keep the keyboard, so focus moves on first.
    unsafe {
        if !enabled && GetFocus() == hwnd {
            send(dialog, WM_NEXTDLGCTL as u32, item(dialog, IDOK) as usize, 1);
        }
        let _ = crate::bindings::EnableWindow(hwnd, enabled);
    }
}
fn show(dialog: HWND, hwnd: HWND, visible: bool) {
    // SAFETY: as in `enable`: a hidden control cannot keep the keyboard either.
    unsafe {
        if !visible && GetFocus() == hwnd {
            send(dialog, WM_NEXTDLGCTL as u32, item(dialog, IDOK) as usize, 1);
        }
        let _ = ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
    }
}
fn checked(hwnd: HWND, on: bool) {
    send(hwnd, BM_SETCHECK as u32, usize::from(on), 0);
}

fn add_string(combo: HWND, text: &str) {
    let buffer = wide(text);
    send(combo, CB_ADDSTRING as u32, 0, buffer.as_ptr() as isize);
}

/// Tell assistive technology that this status text just changed. Static controls
/// have no live region; an alert event is how a screen reader is told to speak.
fn announce(hwnd: HWND) {
    // SAFETY: notification only; no pointers.
    unsafe { NotifyWinEvent(EVENT_SYSTEM_ALERT as u32, hwnd, OBJID_CLIENT, 0) };
}

fn show_selected_page(dialog: HWND) {
    let tab = item(dialog, ID_TAB);
    let selected = send(tab, TCM_GETCURSEL as u32, 0, 0);
    for (index, id) in PAGES.iter().enumerate() {
        // SAFETY: shows or hides our own child dialogs.
        unsafe {
            let _ = ShowWindow(
                page(dialog, *id),
                if index as isize == selected {
                    SW_SHOW
                } else {
                    SW_HIDE
                },
            );
        }
    }
}
fn select_page(dialog: HWND, id: i32) {
    if let Some(index) = PAGES.iter().position(|page| *page == id) {
        send(item(dialog, ID_TAB), TCM_SETCURSEL as u32, index, 0);
        show_selected_page(dialog);
    }
}

/// The checked click-action radio button.
fn click_choice(dialog: HWND) -> ClickChoice {
    let checked = |id| {
        send(
            control(dialog, PAGE_INTERACTION, id),
            BM_GETCHECK as u32,
            0,
            0,
        ) == 1
    };
    if checked(ID_CLICK_LAUNCH) {
        ClickChoice::Launch
    } else if checked(ID_CLICK_APP_CALENDAR) {
        ClickChoice::AppCalendar
    } else {
        ClickChoice::Calendar
    }
}

/// Place every page over the (hidden) anchor of the template and the banner over the
/// introduction line, in client pixels.
fn layout_pages(dialog: HWND) {
    place(dialog, ID_INTRO, &[BANNER]);
    place(dialog, ID_ANCHOR, &PAGES);
}

/// Put child dialogs exactly over the control `anchor`.
fn place(dialog: HWND, anchor: i32, ids: &[i32]) {
    let anchor = item(dialog, anchor);
    let mut rect = RECT::default();
    // SAFETY: reads a live child's rectangle and converts its corner.
    unsafe {
        if !GetWindowRect(anchor, &mut rect).as_bool() {
            return;
        }
        let mut corner = POINT {
            x: rect.left,
            y: rect.top,
        };
        if !ScreenToClient(dialog, &mut corner).as_bool() {
            return;
        }
        for &id in ids {
            let _ = SetWindowPos(
                page(dialog, id),
                None,
                corner.x,
                corner.y,
                rect.right - rect.left,
                rect.bottom - rect.top,
                (SWP_NOZORDER | SWP_NOACTIVATE) as u32,
            );
        }
    }
}

fn queue_command(wparam: WPARAM) {
    if !QUIET.get() {
        queue(UiEvent::Command {
            id: (wparam & 0xffff) as i32,
            code: ((wparam >> 16) & 0xffff) as u32,
        });
    }
}

// SAFETY contract for both procedures: called synchronously by the dialog manager
// for live windows on the UI thread. They do not block or keep borrowed state; they
// only queue values for `SettingsWindow::service`. A panic never unwinds into the
// dialog manager: `ui_guard` catches it and the message loop shuts down cleanly.
unsafe extern "system" fn dialog_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    crate::ui_guard::run(0, || dialog_proc_body(hwnd, message, wparam, lparam))
}
fn dialog_proc_body(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match message as i32 {
        WM_INITDIALOG => {
            OPEN.set(hwnd as isize);
            // SAFETY: shared icons returned by LoadIconW must NOT be destroyed.
            unsafe {
                for size in [ICON_BIG, ICON_SMALL] {
                    SendMessageW(hwnd, WM_SETICON as u32, size as usize, lparam);
                }
            }
            // The Windows 11 Mica material behind the title bar, like other modern
            // windows. The client area keeps its normal (themed, high contrast aware)
            // painting. Builds before 22H2 reject the attribute and keep the plain
            // title bar, so the result is deliberately ignored.
            let backdrop = DWMSBT_MAINWINDOW;
            // SAFETY: `backdrop` is a live DWM_SYSTEMBACKDROP_TYPE of the given size.
            let _ = unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE as u32,
                    (&backdrop as *const DWM_SYSTEMBACKDROP_TYPE).cast(),
                    std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
                )
            };
            1 // Dialog manager sets focus to the first tab stop (the page tabs).
        }
        WM_COMMAND => {
            queue_command(wparam);
            1
        }
        WM_NOTIFY => {
            // SAFETY: for WM_NOTIFY lparam points to the sender's NMHDR.
            let header = unsafe { (lparam as *const NMHDR).as_ref() };
            if let Some(header) = header
                && header.idFrom == ID_TAB as usize
                && header.code == TCN_SELCHANGE
            {
                queue(UiEvent::PageChanged);
            }
            0
        }
        // The size changes with the display scale; pages follow their anchor.
        WM_SIZE => {
            queue(UiEvent::Relayout);
            0
        }
        // Close, Escape and the system menu leave the clock running. The window
        // is destroyed by `service`, which also discards the draft.
        WM_CLOSE => {
            queue(UiEvent::Close);
            1
        }
        WM_NCDESTROY => {
            if OPEN.get() == hwnd as isize {
                OPEN.set(0);
            }
            take_events();
            0
        }
        _ => 0, // Default dialog handling includes keyboard and DPI-v2 scaling.
    }
}
unsafe extern "system" fn page_proc(
    _hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    _lparam: LPARAM,
) -> isize {
    crate::ui_guard::run(0, || page_proc_body(message, wparam))
}
fn page_proc_body(message: u32, wparam: WPARAM) -> isize {
    match message as i32 {
        // Not handled: focus stays where the user left it.
        WM_INITDIALOG => 0,
        WM_COMMAND => {
            queue_command(wparam);
            1
        }
        _ => 0,
    }
}

/// The banner's own procedure: its buttons are queued like a page's, and it is
/// filled with the system's info colors, which high contrast themes set too. The
/// outline is its window border, so nothing is painted here.
unsafe extern "system" fn banner_proc(
    _hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    _lparam: LPARAM,
) -> isize {
    crate::ui_guard::run(0, || match message as i32 {
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            // SAFETY: for these messages wparam is the live device context to paint
            // with; system brushes are never deleted.
            unsafe {
                let hdc = wparam as HDC;
                SetTextColor(hdc, GetSysColor(COLOR_INFOTEXT));
                SetBkColor(hdc, GetSysColor(COLOR_INFOBK));
                GetSysColorBrush(COLOR_INFOBK) as isize
            }
        }
        _ => page_proc_body(message, wparam),
    })
}

/// The Settings window and its draft. Modeless: closing it only destroys the
/// window, so the clock keeps running. `Exit` asks the host to quit instead.
pub struct SettingsWindow<S> {
    module: HINSTANCE,
    icon: isize,
    controller: SettingsController<S>,
    /// Result of the last Apply (or a reason it did not happen). Cleared on edit.
    status: String,
    /// Whether this window opened as the first-run welcome.
    welcome: bool,
    /// An update's notification has not been shown yet.
    notification_waiting: bool,
    /// Its attempts that Windows refused.
    notification_refused: u8,
    support: SupportPage,
    startup: StartupPage,
    updates: UpdateRuntime,
    update_due: Option<std::time::Duration>,
    update_worker: Option<Worker>,
    release_url: String,
    templates: Option<crate::templates::Library>,
    /// The theme files, once this window has read them.
    themes: Option<themes::Scan>,
    /// What each entry of the theme list stands for.
    theme_choices: Vec<CalendarTheme>,
}

/// Startup page state. Nothing here is a preference: the registry is read each time
/// the page is shown or acted on, so the checkbox can only show what Windows holds.
struct StartupPage {
    /// `None` when the running executable's path cannot be determined.
    controller: Option<StartupController<RegistryRunKey>>,
}

#[derive(Clone, Copy)]
enum StartupAction {
    Enable,
    Disable,
    Repair,
}

/// Support page state. The text shown is always derived from one `Diagnostics`
/// value, so the status and the previewed report cannot disagree.
struct SupportPage {
    environment: Environment,
    /// What the page currently shows; the page is rewritten only when it changes.
    shown: Option<Diagnostics>,
    /// A Refresh status that has not been answered yet.
    refresh: Option<(RefreshWatch, Instant)>,
}

impl<S: PreferencesStore> SettingsWindow<S> {
    pub fn new(session: PreferenceSession<S>) -> Result<Self, PlatformError> {
        // SAFETY: null module name resolves this executable; the initialized
        // stack structure lives for the call; resources are compiled into the app.
        unsafe {
            let module = GetModuleHandleW(None).ok()?;
            let icon = LoadIconW(Some(module), PCWSTR(102_usize as *const u16)).ok()?;
            let controls = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: (ICC_STANDARD_CLASSES | ICC_TAB_CLASSES | ICC_UPDOWN_CLASS) as u32,
            };
            if !InitCommonControlsEx(&controls).as_bool() {
                return Err(windows_core::Error::from_thread().into());
            }
            let controller = SettingsController::new(session);
            Ok(Self {
                module,
                icon: icon as isize,
                notification_waiting: controller.notifies_update(),
                notification_refused: 0,
                controller,
                status: String::new(),
                updates: UpdateRuntime::default(),
                update_due: None,
                update_worker: None,
                release_url: update_check::RELEASES_URL.into(),
                templates: crate::templates::Library::open().ok(),
                themes: None,
                theme_choices: Vec::new(),
                welcome: false,
                support: SupportPage {
                    environment: support::detect_environment(),
                    shown: None,
                    refresh: None,
                },
                startup: StartupPage {
                    controller: current_executable()
                        .map(|path| StartupController::new(RegistryRunKey::new(), path)),
                },
            })
        }
    }

    pub fn is_open(&self) -> bool {
        OPEN.get() != 0
    }

    /// Open the window, or restore and focus the existing one. Never creates a
    /// second window, and a window that is already open keeps its unsaved edits.
    pub fn show_or_focus<P: Platform>(
        &mut self,
        runtime: &mut Runtime<P>,
    ) -> Result<(), PlatformError> {
        if let Some(existing) = open_dialog() {
            // SAFETY: the stored handle was published by this thread's dialog and
            // is cleared in WM_NCDESTROY.
            unsafe {
                if IsWindow(Some(existing)).as_bool() {
                    if IsIconic(existing).as_bool() {
                        let _ = ShowWindow(existing, SW_RESTORE);
                    }
                    let _ = SetForegroundWindow(existing);
                    return Ok(());
                }
            }
        }
        self.controller.open();
        self.themes = None;
        self.status.clear();
        self.support.shown = None;
        self.support.refresh = None;
        self.welcome = self.controller.first_run();
        // SAFETY: creation parameters are plain integers; resources are in the exe.
        let dialog = unsafe {
            CreateDialogParamW(
                Some(self.module),
                PCWSTR(DIALOG as *const u16),
                None,
                Some(dialog_proc),
                self.icon,
            )
        }
        .ok()?;
        if let Err(error) = self.build(dialog) {
            // SAFETY: tears down the half-built window we just created.
            unsafe {
                let _ = DestroyWindow(dialog);
            }
            return Err(error);
        }
        self.sync_all(dialog);
        self.refresh_templates(dialog, None);
        self.refresh(dialog, runtime);
        // Managed mode is checked again every time Settings opens.
        let managed = managed::detect();
        if managed != self.support.environment.managed {
            self.support.environment.managed = managed;
            self.support.shown = None;
        }
        set_text(
            control(dialog, PAGE_SUPPORT, ID_VERSION),
            &format!(
                "ElevenClock-rs {}",
                managed::version_text(env!("CARGO_PKG_VERSION"), managed)
            ),
        );
        // So is the update policy; the controls follow both.
        if !self.read_update_access().is_available() {
            self.cancel_update();
        }
        self.show_update_controls(dialog);
        // SAFETY: exactly one of these controls is visible in the Support page.
        unsafe {
            let _ = ShowWindow(
                control(dialog, PAGE_SUPPORT, ID_SUPPORT_FILE_ISSUE),
                if managed { SW_HIDE } else { SW_SHOW },
            );
            let _ = ShowWindow(
                control(dialog, PAGE_SUPPORT, ID_SUPPORT_CONTACT_IT),
                if managed { SW_SHOW } else { SW_HIDE },
            );
        }
        enable(
            dialog,
            control(dialog, PAGE_SUPPORT, ID_CHECK_NOW),
            self.update_worker.is_none(),
        );
        // Before the Support page is filled: the report names the startup program.
        self.show_startup(dialog);
        self.update_support(dialog, runtime);
        // SAFETY: shows our own window and brings it forward.
        unsafe {
            let _ = ShowWindow(dialog, SW_SHOW);
            let _ = SetForegroundWindow(dialog);
        }
        // Said once for each opening, like a status message.
        if self.shows_banner() {
            announce(control(dialog, BANNER, ID_BANNER_TEXT));
        }
        Ok(())
    }

    pub fn receive_template<P: Platform>(
        &mut self,
        runtime: &mut Runtime<P>,
        template: &clock_core::template::ClockTemplate,
    ) -> Result<(), PlatformError> {
        self.show_or_focus(runtime)?;
        if let Some(dialog) = open_dialog() {
            set_text(
                control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_LINK),
                &template.share_link(),
            );
            select_page(dialog, PAGE_TEMPLATES);
            self.retry_template_library(dialog);
            unsafe {
                let _ = SetFocus(Some(control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_REVIEW)));
            }
            self.status = "Template received. Select Review template to stage it; your current edits are unchanged.".into();
            self.show_status(dialog, runtime);
        }
        Ok(())
    }

    fn retry_template_library(&mut self, dialog: HWND) {
        if self.templates.is_none() {
            self.templates = crate::templates::Library::open().ok();
            self.refresh_templates(dialog, None);
            self.status = if self.templates.is_some() { "Saved templates are available again." }
                else { "Saved templates could not be read. Existing data was preserved; sharing and reviewing links are still available." }.into();
        }
    }

    fn refresh_templates(&self, dialog: HWND, preferred_name: Option<&str>) {
        let list = control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_LIST);
        let previous_name = get_text(list);
        let previous_index = usize::try_from(send(list, CB_GETCURSEL as u32, 0, 0)).unwrap_or(0);
        send(list, CB_RESETCONTENT as u32, 0, 0);
        if let Some(library) = &self.templates {
            for entry in library.entries() {
                add_string(list, &entry.name);
            }
            if !library.entries().is_empty() {
                let name = preferred_name
                    .unwrap_or(&previous_name)
                    .trim()
                    .to_lowercase();
                let selected = library
                    .entries()
                    .iter()
                    .position(|entry| entry.name.to_lowercase() == name)
                    .unwrap_or_else(|| previous_index.min(library.entries().len() - 1));
                send(list, CB_SETCURSEL as u32, selected, 0);
            }
        }
        for id in [ID_TEMPLATE_SAVE, ID_TEMPLATE_LOAD, ID_TEMPLATE_DELETE] {
            enable(
                dialog,
                control(dialog, PAGE_TEMPLATES, id),
                self.templates.is_some(),
            );
        }
        self.show_link_button(dialog, template_link_state());
        send(
            control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_LINK),
            EM_LIMITTEXT as u32,
            clock_core::template::MAX_LINK_BYTES,
            0,
        );
        send(
            control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_NAME),
            EM_LIMITTEXT as u32,
            96,
            0,
        );
    }

    fn show_link_button(&self, dialog: HWND, links: Option<Links>) {
        set_text(
            control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_PROTOCOL),
            if links == Some(Links::On) {
                "Disable template lin&ks"
            } else {
                "Enable template lin&ks"
            },
        );
    }

    /// Say on the status line what holds the links now. The registration can change
    /// outside this window, so this runs whenever the Templates page is opened.
    fn show_link_state(&mut self, dialog: HWND) {
        let links = template_link_state();
        self.show_link_button(dialog, links);
        // A notice that saving is blocked stays in view.
        if self.controller.notice().is_none() {
            self.status = link_sentence(links).to_owned();
        }
    }

    /// The offer of a copy that is not managed: before the website opens, where links
    /// could be turned on and the user has not declined. Returns whether turning them
    /// on failed.
    fn offer_template_links(&mut self, dialog: HWND) -> bool {
        let Some(exe) = current_executable() else {
            return false;
        };
        let Ok(links) = crate::template_protocol::state(&exe) else {
            return false;
        };
        let declined = self.controller.template_links_declined();
        if !should_offer(links, managed::detect(), declined) {
            return false;
        }
        match ask_template_links(dialog) {
            Some(true) => {
                let failed = crate::template_protocol::set_enabled(&exe, true).is_err();
                self.show_link_button(dialog, template_link_state());
                failed
            }
            Some(false) => {
                if let Err(error) = self.controller.decline_template_links() {
                    logging::log(&format!(
                        "the template link answer was not saved: {}",
                        error.log_text()
                    ));
                }
                false
            }
            None => false,
        }
    }

    fn template_action<P: Platform>(&mut self, dialog: HWND, id: i32, runtime: &mut Runtime<P>) {
        let selected = usize::try_from(send(
            control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_LIST),
            CB_GETCURSEL as u32,
            0,
            0,
        ))
        .ok();
        let saved = selected
            .and_then(|index| self.templates.as_ref()?.entries().get(index))
            .cloned();
        match id {
            ID_TEMPLATE_REVIEW | ID_TEMPLATE_LOAD => {
                let link = if id == ID_TEMPLATE_LOAD {
                    match saved {
                        Some(entry) => entry.link,
                        None => {
                            self.status = "Choose a saved local preset first.".into();
                            return;
                        }
                    }
                } else {
                    get_text(control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_LINK))
                        .trim()
                        .to_owned()
                };
                match clock_core::template::ClockTemplate::from_link(&link) {
                    Ok(template) if !self.controller.saving_blocked() => {
                        self.controller.stage_template(&template);
                        self.sync_all(dialog);
                        select_page(dialog, PAGE_DATE);
                        unsafe { let _ = SetFocus(Some(control(dialog, PAGE_DATE, ID_FORMAT))); }
                        self.status = "Template staged. Review the format and appearance, then Apply to change the clock.".into();
                    }
                    Ok(_) => self.status = "Templates cannot be applied while saved settings are from a newer version.".into(),
                    Err(error) => self.status = error.to_string(),
                }
            }
            ID_TEMPLATE_SAVE => {
                let name = get_text(control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_NAME));
                let mut saved = false;
                self.status = match (self.templates.as_mut(), self.controller.template()) {
                    (Some(library), Ok(template)) => match library.save(&name, &template) {
                        Ok(()) => { saved = true; "Local preset saved. The running clock is unchanged until Apply.".into() },
                        Err(error) => error.to_string(),
                    },
                    _ => "Fix the format and font size before saving a preset. Saved templates must also be readable.".into(),
                };
                self.refresh_templates(dialog, saved.then_some(name.as_str()));
            }
            ID_TEMPLATE_DELETE => {
                self.status = match (self.templates.as_mut(), saved) {
                    (Some(library), Some(entry)) => {
                        if !confirm_delete_preset(dialog, &entry.name) {
                            return;
                        }
                        match library.remove(&entry.name) {
                            Ok(()) => {
                                "Local preset deleted. Your current clock and draft are unchanged."
                                    .into()
                            }
                            Err(error) => error.to_string(),
                        }
                    }
                    _ => "Choose a saved local preset first.".into(),
                };
                self.refresh_templates(dialog, None);
            }
            ID_TEMPLATE_SHARE => {
                self.status = match self.controller.template() {
                    Ok(template) => {
                        let link = template.share_link();
                        set_text(control(dialog, PAGE_TEMPLATES, ID_TEMPLATE_LINK), &link);
                        match WindowsClipboard::new(dialog).set_text(&link) {
                            Ok(()) => "Template link copied. It includes your format text, font size and theme.".into(),
                            Err(_) => "Could not copy the link. Select and copy it from the Template link box.".into(),
                        }
                    }
                    Err(TemplateError::Invalid) => {
                        "Fix the format and font size before sharing a template.".into()
                    }
                    // The format is valid and applied, but not shareable as a template.
                    Err(reason) => reason.to_string(),
                };
            }
            ID_TEMPLATE_WEBSITE => {
                let links_failed = self.offer_template_links(dialog);
                let link = self
                    .controller
                    .template()
                    .map(|template| template.share_link())
                    .unwrap_or_else(|_| "https://tjorim.github.io/ElevenClock-rs/#try".into());
                let url = wide(&link);
                // SAFETY: hard-coded website or a validated template fragment;
                // live NUL-terminated URL. No imported command/path is executed.
                let opened = unsafe {
                    ShellExecuteW(
                        Some(dialog),
                        w!("open"),
                        PCWSTR(url.as_ptr()),
                        None,
                        None,
                        SW_SHOW,
                    )
                };
                self.status = if opened as isize > 32 {
                    "Opened the website template editor."
                } else {
                    "Could not open the website editor."
                }
                .into();
                if links_failed {
                    self.status
                        .push_str(" Template links could not be turned on.");
                }
            }
            ID_TEMPLATE_PROTOCOL => {
                self.status = match current_executable() {
                    Some(exe) => {
                        let result = crate::template_protocol::state(&exe).and_then(|links| {
                            crate::template_protocol::set_enabled(&exe, links != Links::On)
                        });
                        let now = template_link_state();
                        if result.is_ok() || now == Some(Links::Taken) {
                            link_sentence(now)
                        } else {
                            "Could not change template links. Any other program's registration was preserved."
                        }
                    }
                    None => "Could not determine this executable's location.",
                }
                .into();
                self.show_link_button(dialog, template_link_state());
            }
            _ => return,
        }
        self.refresh(dialog, runtime);
    }

    fn build(&self, dialog: HWND) -> Result<(), PlatformError> {
        let tab = item(dialog, ID_TAB);
        let mut after = tab;
        for (index, id) in PAGES.into_iter().enumerate() {
            // SAFETY: child dialogs of our window, created from compiled templates.
            let hwnd = unsafe {
                CreateDialogParamW(
                    Some(self.module),
                    PCWSTR(id as usize as *const u16),
                    Some(dialog),
                    Some(page_proc),
                    0,
                )
            }
            .ok()?;
            // SAFETY: gives the page its id and puts it right after the previous
            // control in z-order, which is also its place in the tab order.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_ID, id as isize);
                let _ = SetWindowPos(
                    hwnd,
                    Some(after),
                    0,
                    0,
                    0,
                    0,
                    (SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) as u32,
                );
            }
            after = hwnd;
            let mut title = wide(PAGE_TITLES[index]);
            let entry = TCITEMW {
                mask: TCIF_TEXT as u32,
                pszText: PWSTR(title.as_mut_ptr()),
                ..Default::default()
            };
            send(
                tab,
                TCM_INSERTITEMW as u32,
                index,
                &entry as *const TCITEMW as isize,
            );
        }
        // SAFETY: a child dialog of our window from a compiled template, given its id
        // and put first in z-order, so its buttons come before the tabs.
        let banner = unsafe {
            CreateDialogParamW(
                Some(self.module),
                PCWSTR(BANNER as usize as *const u16),
                Some(dialog),
                Some(banner_proc),
                0,
            )
        }
        .ok()?;
        unsafe {
            SetWindowLongPtrW(banner, GWLP_ID, BANNER as isize);
            let _ = SetWindowPos(
                banner,
                None,
                0,
                0,
                0,
                0,
                (SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) as u32,
            );
        }
        set_text(
            control(dialog, BANNER, ID_BANNER_TEXT),
            &format!(
                "ElevenClock-rs was updated to {}.",
                whats_new::RELEASE.running
            ),
        );
        // The strip's accessible name; the intro text above it is a paragraph.
        let _ = set_text(tab, "Settings sections");
        layout_pages(dialog);
        select_page(dialog, PAGE_DATE);

        let preset = control(dialog, PAGE_DATE, ID_PRESET);
        for p in PRESETS {
            add_string(
                preset,
                &format!("{} ({})", p.name, p.format.replace('\n', " \u{21b5} ")),
            );
        }
        add_string(preset, "Custom format");
        let theme = control(dialog, PAGE_APPEARANCE, ID_THEME);
        for label in ["System (follow Windows)", "Light", "Dark", "Match taskbar"] {
            add_string(theme, label);
        }
        let alignment = control(dialog, PAGE_APPEARANCE, ID_ALIGNMENT);
        for label in ["Left", "Center", "Right"] {
            add_string(alignment, label);
        }
        let font = control(dialog, PAGE_APPEARANCE, ID_FONT);
        send(font, EM_LIMITTEXT as u32, 3, 0);
        for (id, limit) in [(ID_EXTRA_WIDTH, 3), (ID_X_OFFSET, 4), (ID_Y_OFFSET, 4)] {
            send(
                control(dialog, PAGE_POSITION, id),
                EM_LIMITTEXT as u32,
                limit,
                0,
            );
        }
        let location = control(dialog, PAGE_POSITION, ID_LOCATION);
        for (_, label) in LOCATIONS {
            add_string(location, label);
        }
        let spacing = control(dialog, PAGE_INTERACTION, ID_CALENDAR_SPACING);
        for (_, label) in SPACINGS {
            add_string(spacing, label);
        }
        let view = control(dialog, PAGE_INTERACTION, ID_CALENDAR_VIEW);
        for (_, label) in VIEWS {
            add_string(view, label);
        }
        let spin = control(dialog, PAGE_APPEARANCE, ID_FONT_SPIN);
        send(spin, UDM_SETBUDDY as u32, font as usize, 0);
        // The arrows are a separate accessible object; give them a name of their own.
        set_text(spin, "Change maximum font size");
        send(
            spin,
            UDM_SETRANGE32 as u32,
            usize::from(FONT_MIN),
            isize::from(FONT_MAX),
        );
        set_text(control(dialog, PAGE_DATE, ID_TOKENS), TOKEN_HELP);
        // The Startup controls are filled by `show_startup` from the registry.
        // The Support controls are filled by `update_support` from live diagnostics.
        let intro = if self.welcome {
            "Welcome to ElevenClock-rs. Choose how the clock looks, then select OK. ElevenClock-rs \
             keeps running when you close this window; use its clock or tray menu to exit."
        } else {
            "ElevenClock-rs keeps running after you close this window. Choose Exit to stop it; \
             the Windows clock is never changed."
        };
        set_text(item(dialog, ID_INTRO), intro);
        self.show_banner(dialog);
        Ok(())
    }

    /// The welcome text of a first run comes before the banner of an update, which
    /// is then there the next time.
    fn shows_banner(&self) -> bool {
        self.controller.announces_update() && !self.welcome
    }

    /// The banner takes the introduction's place while an update is announced.
    fn show_banner(&self, dialog: HWND) {
        let announced = self.shows_banner();
        let banner = item(dialog, BANNER);
        // SAFETY: shows or hides our own child windows. A hidden control cannot keep
        // the keyboard, so focus moves to the tabs, where a window starts.
        unsafe {
            if !announced && IsChild(banner, GetFocus()).as_bool() {
                send(
                    dialog,
                    WM_NEXTDLGCTL as u32,
                    item(dialog, ID_TAB) as usize,
                    1,
                );
            }
            let _ = ShowWindow(banner, if announced { SW_SHOW } else { SW_HIDE });
            let _ = ShowWindow(
                item(dialog, ID_INTRO),
                if announced { SW_HIDE } else { SW_SHOW },
            );
        }
    }

    /// This start shows no window.
    pub fn quiet_start(&mut self) {
        self.controller.quiet_start();
    }

    /// Whether an update is announced.
    pub fn announces_update(&self) -> bool {
        self.controller.announces_update()
    }

    /// Show the update's notification when the moment has come. Cheap once it has
    /// been shown, and for every start without one.
    pub fn service_update_notification<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        if !self.notification_waiting {
            return;
        }
        // Seen meanwhile, from the menu or Settings.
        if !self.controller.notifies_update() {
            self.notification_waiting = false;
        } else if runtime.update_notification_due() {
            if update_policy::disables_whats_new_notification() {
                self.notification_waiting = false;
            } else if runtime.platform_mut().show_update_notification() {
                self.notification_waiting = false;
                self.controller.update_notified();
            } else {
                self.notification_refused = self.notification_refused.saturating_add(1);
                self.notification_waiting = self.notification_refused < 20;
            }
        }
    }

    /// The changes were seen: end the banner and the menu item.
    fn end_announcement<P: Platform>(&mut self, dialog: Option<HWND>, runtime: &mut Runtime<P>) {
        self.controller.release_notes_seen();
        runtime
            .platform_mut()
            .set_update_announced(self.controller.announces_update());
        if let Some(dialog) = dialog {
            self.show_banner(dialog);
        }
    }

    /// Open the page of changes in the default browser, from the banner, the Support
    /// page, the menu or the notification. No request is made by this app. Opened
    /// counts as seen; a failure keeps the announcement and is told in Settings.
    pub fn open_release_notes<P: Platform>(
        &mut self,
        runtime: &mut Runtime<P>,
    ) -> Result<(), PlatformError> {
        let url = wide(&whats_new::RELEASE.page());
        let _com = crate::apartment::Apartment::enter();
        // SAFETY: a fixed HTTPS address as a live NUL-terminated string; no borrowed
        // state crosses the shell call, which runs outside window callbacks.
        let result = unsafe {
            ShellExecuteW(
                open_dialog(),
                w!("open"),
                PCWSTR(url.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        let opened = result as isize > 32;
        if opened {
            self.end_announcement(open_dialog(), runtime);
        } else {
            logging::log("the What's new page could not be opened");
            // From the menu there may be no window to say so in.
            self.show_or_focus(runtime)?;
        }
        if let Some(dialog) = open_dialog() {
            self.status = if opened {
                "Opened What's new in your default browser."
            } else {
                "Could not open the What's new page. Try again or visit \
                 tjorim.github.io/ElevenClock-rs in your browser."
            }
            .into();
            self.show_status(dialog, runtime);
        }
        Ok(())
    }

    /// Controls from the draft. Used when the code, not the user, changed it.
    fn sync_all(&mut self, dialog: HWND) {
        let draft = self.controller.draft();
        quietly(|| {
            checked(
                control(dialog, PAGE_SUPPORT, ID_AUTO_UPDATE),
                draft.update_check_enabled,
            );
            let format = control(dialog, PAGE_DATE, ID_FORMAT);
            set_text(format, &draft.format);
            set_text(control(dialog, PAGE_APPEARANCE, ID_FONT), &draft.font_size);
            // The family list is machine state; refresh it with the draft text.
            let family_combo = control(dialog, PAGE_APPEARANCE, ID_FONT_FAMILY);
            send(family_combo, CB_RESETCONTENT as u32, 0, 0);
            for family in crate::render::font_families() {
                add_string(family_combo, &family);
            }
            set_text(family_combo, &draft.font_family);
            checked(
                control(dialog, PAGE_APPEARANCE, ID_MONITORS_PRIMARY),
                draft.monitors == Monitors::Primary,
            );
            checked(
                control(dialog, PAGE_APPEARANCE, ID_MONITORS_ALL),
                draft.monitors == Monitors::All,
            );
            let theme = match draft.theme {
                Theme::System => 0,
                Theme::Light => 1,
                Theme::Dark => 2,
                Theme::TaskbarMatch => 3,
            };
            send(
                control(dialog, PAGE_APPEARANCE, ID_THEME),
                CB_SETCURSEL as u32,
                theme,
                0,
            );
            let alignment = match draft.text_style.alignment {
                TextAlignment::Left => 0,
                TextAlignment::Center => 1,
                TextAlignment::Right => 2,
            };
            send(
                control(dialog, PAGE_APPEARANCE, ID_ALIGNMENT),
                CB_SETCURSEL as u32,
                alignment,
                0,
            );
            checked(
                control(dialog, PAGE_APPEARANCE, ID_BOLD),
                draft.text_style.bold,
            );
            checked(
                control(dialog, PAGE_APPEARANCE, ID_ITALIC),
                draft.text_style.italic,
            );
            checked(
                control(dialog, PAGE_APPEARANCE, ID_CUSTOM_COLOR),
                draft.font_color.is_some(),
            );
            checked(
                control(dialog, PAGE_APPEARANCE, ID_CUSTOM_BACKGROUND),
                draft.background_color.is_some(),
            );
            checked(
                control(dialog, PAGE_INTERACTION, ID_CLICK_CALENDAR),
                draft.click == ClickChoice::Calendar,
            );
            checked(
                control(dialog, PAGE_INTERACTION, ID_CLICK_APP_CALENDAR),
                draft.click == ClickChoice::AppCalendar,
            );
            // Stored as what is hidden, asked as what is shown.
            let calendar = draft.calendar_options;
            let spacing = SPACINGS
                .iter()
                .position(|(spacing, _)| *spacing == calendar.spacing)
                .unwrap_or(0);
            send(
                control(dialog, PAGE_INTERACTION, ID_CALENDAR_SPACING),
                CB_SETCURSEL as u32,
                spacing,
                0,
            );
            let view = VIEWS
                .iter()
                .position(|(view, _)| *view == calendar.view)
                .unwrap_or(0);
            send(
                control(dialog, PAGE_INTERACTION, ID_CALENDAR_VIEW),
                CB_SETCURSEL as u32,
                view,
                0,
            );
            for (id, on) in [
                (ID_CALENDAR_WEEKS, !calendar.hide_week_numbers),
                (ID_CALENDAR_TODAY, !calendar.hide_today),
                (ID_CALENDAR_DAY, !calendar.hide_selected_day),
            ] {
                checked(control(dialog, PAGE_INTERACTION, id), on);
            }
            checked(
                control(dialog, PAGE_POSITION, ID_COVER),
                draft.cover_notifications,
            );
            checked(
                control(dialog, PAGE_POSITION, ID_CLOCK_LEFT),
                draft.clock_on_left,
            );
            checked(
                control(dialog, PAGE_POSITION, ID_COVER_CLOCK),
                draft.cover_windows_clock,
            );
            checked(
                control(dialog, PAGE_INTERACTION, ID_CLICK_LAUNCH),
                draft.click == ClickChoice::Launch,
            );
            set_text(
                control(dialog, PAGE_INTERACTION, ID_CLICK_PATH),
                &draft.click_path,
            );
            set_text(
                control(dialog, PAGE_POSITION, ID_EXTRA_WIDTH),
                &draft.extra_width,
            );
            set_text(control(dialog, PAGE_POSITION, ID_X_OFFSET), &draft.x_offset);
            checked(
                control(dialog, PAGE_POSITION, ID_SECOND_CLOCK),
                draft.second_clock,
            );
            let location = LOCATIONS
                .iter()
                .position(|(location, _)| *location == draft.location)
                .unwrap_or(0);
            send(
                control(dialog, PAGE_POSITION, ID_LOCATION),
                CB_SETCURSEL as u32,
                location,
                0,
            );
            set_text(control(dialog, PAGE_POSITION, ID_Y_OFFSET), &draft.y_offset);
            checked(
                control(dialog, PAGE_POSITION, ID_PIN_DESKTOP),
                draft.pin_to_desktop,
            );
        });
        // A newer app wrote the saved data: nothing here may be edited or saved.
        let editable = !self.controller.saving_blocked();
        enable(
            dialog,
            control(dialog, PAGE_SUPPORT, ID_AUTO_UPDATE),
            editable,
        );
        for (page_id, id) in [
            (PAGE_DATE, ID_PRESET),
            (PAGE_DATE, ID_FORMAT),
            (PAGE_APPEARANCE, ID_MONITORS_PRIMARY),
            (PAGE_APPEARANCE, ID_MONITORS_ALL),
            (PAGE_APPEARANCE, ID_FONT),
            (PAGE_APPEARANCE, ID_FONT_FAMILY),
            (PAGE_APPEARANCE, ID_FONT_SPIN),
            (PAGE_APPEARANCE, ID_THEME),
            (PAGE_APPEARANCE, ID_BOLD),
            (PAGE_APPEARANCE, ID_ITALIC),
            (PAGE_APPEARANCE, ID_ALIGNMENT),
            (PAGE_APPEARANCE, ID_CUSTOM_COLOR),
            (PAGE_APPEARANCE, ID_COLOR_PICK),
            (PAGE_APPEARANCE, ID_CUSTOM_BACKGROUND),
            (PAGE_APPEARANCE, ID_BACKGROUND_PICK),
            (PAGE_INTERACTION, ID_CLICK_CALENDAR),
            (PAGE_INTERACTION, ID_CLICK_APP_CALENDAR),
            (PAGE_INTERACTION, ID_CLICK_LAUNCH),
            (PAGE_INTERACTION, ID_CALENDAR_THEME),
            (PAGE_INTERACTION, ID_CALENDAR_SPACING),
            (PAGE_INTERACTION, ID_CALENDAR_VIEW),
            (PAGE_INTERACTION, ID_CALENDAR_WEEKS),
            (PAGE_INTERACTION, ID_CALENDAR_TODAY),
            (PAGE_INTERACTION, ID_CALENDAR_DAY),
            (PAGE_POSITION, ID_COVER),
            (PAGE_POSITION, ID_SECOND_CLOCK),
            (PAGE_POSITION, ID_EXTRA_WIDTH),
            (PAGE_POSITION, ID_X_OFFSET),
            (PAGE_POSITION, ID_LOCATION),
            (PAGE_POSITION, ID_Y_OFFSET),
            (PAGE_POSITION, ID_PIN_DESKTOP),
        ] {
            enable(dialog, control(dialog, page_id, id), editable);
        }
        // The path field and the calendar's controls follow their radio buttons.
        self.enable_calendar_choices(dialog);
        self.show_themes(dialog);
        let launch_on = self.controller.draft().click == ClickChoice::Launch && editable;
        enable(
            dialog,
            control(dialog, PAGE_INTERACTION, ID_CLICK_PATH),
            launch_on,
        );
        enable(
            dialog,
            control(dialog, PAGE_INTERACTION, ID_CLICK_BROWSE),
            launch_on,
        );
        self.enable_placement_options(dialog);
    }

    /// The options that depend on other placement choices: a second clock decides
    /// both ends of the taskbar, and covering only matters while no clock is in the
    /// Windows clock's place.
    fn enable_placement_options(&self, dialog: HWND) {
        let editable = !self.controller.saving_blocked();
        let draft = self.controller.draft();
        enable(
            dialog,
            control(dialog, PAGE_POSITION, ID_CLOCK_LEFT),
            editable && !draft.second_clock,
        );
        enable(
            dialog,
            control(dialog, PAGE_POSITION, ID_COVER_CLOCK),
            editable && draft.leaves_windows_clock_place(),
        );
    }

    /// Name two chosen colors that are hard to read together, and say it once.
    fn show_color_warning(&self, dialog: HWND) {
        let warning = control(dialog, PAGE_APPEARANCE, ID_COLOR_WARNING);
        let text = self.controller.color_warning().unwrap_or("");
        if set_text(warning, text) && !text.is_empty() {
            announce(warning);
        }
    }

    /// Messages, preview and button states from the draft. Never rewrites an edit
    /// control the user is typing in.
    fn refresh<P: Platform>(&mut self, dialog: HWND, runtime: &mut Runtime<P>) {
        let now = runtime.platform_mut().local_now();
        let evaluation = self.controller.evaluate(runtime, now);
        let problems = &evaluation.problems;
        quietly(|| {
            let preset = evaluation.preset.unwrap_or(PRESETS.len());
            send(
                control(dialog, PAGE_DATE, ID_PRESET),
                CB_SETCURSEL as u32,
                preset,
                0,
            );
            let format_message = problems
                .format
                .as_ref()
                .map(|problem| problem.message.as_str())
                .or(problems.fit.as_deref())
                .unwrap_or("");
            set_text(control(dialog, PAGE_DATE, ID_FORMAT_ERROR), format_message);
            let font_message = problems
                .font
                .as_deref()
                .or(problems.font_family.as_deref())
                .or(problems.fit.as_deref())
                .unwrap_or("");
            set_text(
                control(dialog, PAGE_APPEARANCE, ID_FONT_ERROR),
                font_message,
            );
            set_text(
                control(dialog, PAGE_INTERACTION, ID_CLICK_ERROR),
                problems.click_path.as_deref().unwrap_or(""),
            );
            let layout_message = problems
                .extra_width
                .as_deref()
                .or(problems.x_offset.as_deref())
                .or(problems.y_offset.as_deref())
                .unwrap_or("");
            set_text(
                control(dialog, PAGE_POSITION, ID_LAYOUT_ERROR),
                layout_message,
            );
            set_text(control(dialog, PAGE_DATE, ID_PREVIEW), &evaluation.preview);
        });
        let blocked = self.controller.saving_blocked();
        enable(dialog, item(dialog, ID_APPLY), evaluation.dirty && !blocked);
        enable(dialog, item(dialog, ID_RESET), !blocked);
        self.enable_placement_options(dialog);
        self.show_color_warning(dialog);
        self.show_status(dialog, runtime);
    }

    fn show_status<P: Platform>(&self, dialog: HWND, runtime: &Runtime<P>) {
        let text = if !self.status.is_empty() {
            self.status.clone()
        } else if let Some(notice) = self.controller.notice() {
            notice
        } else if runtime
            .diagnostics()
            .taskbars
            .iter()
            .any(|bar| matches!(bar.reason, Some(Reason::Overflow(_))))
        {
            "The clock is hidden on a taskbar because the text does not fit even at 6 pt. Use a \
             shorter format or fewer lines."
                .to_owned()
        } else {
            String::new()
        };
        let status = item(dialog, ID_STATUS);
        if set_text(status, &text) && !text.is_empty() {
            announce(status);
        }
    }

    /// Say how the last Support action went, and have assistive technology read it.
    fn support_feedback(&self, dialog: HWND, message: &str) {
        let feedback = control(dialog, PAGE_SUPPORT, ID_SUPPORT_FEEDBACK);
        set_text(feedback, message);
        announce(feedback);
    }

    /// Keep the Support page current: finish a pending Refresh status, and rewrite
    /// the status and report when the diagnostics changed. Cheap when nothing did.
    fn update_support<P: Platform>(&mut self, dialog: HWND, runtime: &Runtime<P>) {
        let diagnostics = runtime.diagnostics();
        let mut finished = None;
        if let Some((watch, started)) = self.support.refresh {
            finished = match watch.progress(&diagnostics, started.elapsed()) {
                Progress::Waiting => None,
                Progress::Done => Some("Status refreshed."),
                Progress::TimedOut => Some(
                    "Checking the taskbars took too long. Showing the last known status. \
                     Choose Refresh status to try again.",
                ),
            };
            if finished.is_some() {
                self.support.refresh = None;
            }
        }
        if self.support.shown.as_ref() != Some(&diagnostics) {
            let page = |id| control(dialog, PAGE_SUPPORT, id);
            set_text(
                page(ID_SUPPORT_INFO),
                &support::status_text(&self.support.environment, &diagnostics),
            );
            set_text(
                page(ID_SUPPORT_REPORT),
                &(support::report(&self.support.environment, &diagnostics, support::now_utc())
                    + &support::log_section(&logging::recent())),
            );
            // SAFETY: `ID_SUPPORT_RESTART` is a child control on the Support page.
            unsafe {
                let _ = ShowWindow(
                    page(ID_SUPPORT_RESTART),
                    if diagnostics.discovery_disabled {
                        SW_SHOW
                    } else {
                        SW_HIDE
                    },
                );
            }
            // What was last copied no longer matches the preview.
            if self.support.shown.is_some() && finished.is_none() && self.support.refresh.is_none()
            {
                set_text(page(ID_SUPPORT_FEEDBACK), "");
            }
            self.support.shown = Some(diagnostics);
        }
        if let Some(message) = finished {
            self.support_feedback(dialog, message);
        }
    }

    /// Show what Windows holds for login startup: the checkbox, the status text and
    /// whether Repair applies. Reads the registry; changes nothing.
    fn show_startup(&mut self, dialog: HWND) {
        let page = |id| control(dialog, PAGE_STARTUP, id);
        let mut kind = None;
        let (text, on, can_toggle, can_repair) = match self.startup.controller.as_mut() {
            None => (
                "ElevenClock-rs could not determine where it is running from, so it cannot \
                 manage starting at sign-in."
                    .to_owned(),
                false,
                false,
                false,
            ),
            Some(controller) => match controller.status() {
                Ok((state, program)) => {
                    kind = Some(program);
                    (
                        startup::describe(&state),
                        // An entry that exists but is stale is still registered: clearing
                        // the box removes it. One Windows switched off does not start, so
                        // it shows as off and selecting the box turns it back on.
                        matches!(state, StartupState::On | StartupState::Stale(_)),
                        true,
                        matches!(state, StartupState::Stale(_)),
                    )
                }
                Err(error) => (error.message(), false, false, false),
            },
        };
        // The diagnostics report names the program that starts at sign-in.
        if let Some(kind) = kind.filter(|kind| *kind != self.support.environment.startup) {
            self.support.environment.startup = kind;
            self.support.shown = None;
        }
        quietly(|| {
            set_text(page(ID_STARTUP_INFO), &text);
            checked(page(ID_STARTUP_CHECK), on);
        });
        enable(dialog, page(ID_STARTUP_CHECK), can_toggle);
        enable(dialog, page(ID_STARTUP_REPAIR), can_repair);
    }

    /// A user-chosen change to the registration. The answer shown afterwards is
    /// always read back from Windows, so a failed write cannot leave the checkbox
    /// claiming something the registry does not hold.
    fn change_startup(&mut self, dialog: HWND, action: StartupAction) {
        let Some(controller) = self.startup.controller.as_mut() else {
            return;
        };
        let (result, done, failed) = match action {
            StartupAction::Enable => (
                controller.enable(),
                "ElevenClock-rs will start when you sign in to Windows.",
                "Startup was not turned on.",
            ),
            StartupAction::Disable => (
                controller.disable(),
                "ElevenClock-rs will no longer start when you sign in.",
                "Startup was not turned off.",
            ),
            StartupAction::Repair => (
                controller.repair(),
                "The startup entry now starts this copy of ElevenClock-rs.",
                "The startup entry was not repaired.",
            ),
        };
        let message = match result {
            Ok(()) => {
                logging::log("login startup registration changed");
                done.to_owned()
            }
            Err(error) => {
                logging::log(&format!(
                    "login startup was not changed: {}",
                    error.message()
                ));
                format!("{} {failed}", error.message())
            }
        };
        if matches!(action, StartupAction::Repair) {
            // Repair disables itself once it has worked: keep the keyboard on the page.
            // SAFETY: moves focus to a live child control of our own dialog.
            let _ = unsafe { SetFocus(Some(control(dialog, PAGE_STARTUP, ID_STARTUP_CHECK))) };
        }
        self.show_startup(dialog);
        let feedback = control(dialog, PAGE_STARTUP, ID_STARTUP_FEEDBACK);
        set_text(feedback, &message);
        announce(feedback);
    }

    /// Refresh status: ask for a fresh, bounded discovery. The window stays
    /// responsive; `update_support` shows the answer when it arrives.
    fn start_refresh<P: Platform>(&mut self, dialog: HWND, runtime: &mut Runtime<P>) {
        if self.support.refresh.is_some() {
            self.support_feedback(dialog, "Still checking the taskbars.");
            return;
        }
        let watch = RefreshWatch::start(&runtime.diagnostics());
        self.support.refresh = Some((watch, Instant::now()));
        runtime.refresh_status();
        self.support_feedback(dialog, "Checking the taskbars...");
        self.update_support(dialog, runtime);
    }

    /// Copy diagnostics: put exactly the previewed text on the clipboard, only
    /// because the user chose to.
    fn copy_report(&mut self, dialog: HWND) {
        let report = get_text(control(dialog, PAGE_SUPPORT, ID_SUPPORT_REPORT));
        let result = WindowsClipboard::new(dialog).set_text(&report);
        match result {
            Ok(()) => logging::log("diagnostics copied to the clipboard"),
            Err(error) => logging::log(&format!(
                "diagnostics were not copied ({:?}, clipboard cleared: {})",
                error.fault, error.replaced
            )),
        }
        self.support_feedback(dialog, &copy_message(result));
    }

    fn open_log_folder(&self, dialog: HWND) {
        let opened = logging::directory()
            .filter(|folder| folder.is_dir())
            .is_some_and(|folder| {
                let path = wide(&folder.to_string_lossy());
                // SAFETY: our own log folder as a live NUL-terminated path, checked to
                // be a folder just above; nothing in it is run.
                let result = unsafe {
                    ShellExecuteW(
                        Some(dialog),
                        w!("open"),
                        PCWSTR(path.as_ptr()),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    )
                };
                result as isize > 32
            });
        self.support_feedback(
            dialog,
            if opened {
                "Opened the log folder."
            } else {
                "Could not open the log folder. The newest log lines are in the report text."
            },
        );
    }

    /// Read the theme files. True if the list or what it says may have changed.
    fn read_themes(&mut self) -> bool {
        let found = themes::folder().map_or_else(|_| Default::default(), |f| themes::scan(&f));
        let changed = self.themes.as_ref() != Some(&found);
        self.themes = Some(found);
        changed
    }

    /// Fill the theme list and select the draft's choice.
    fn show_themes(&mut self, dialog: HWND) {
        let chosen = self.controller.draft().calendar_theme.clone();
        // A chosen file needs its name, and its problem if it has one.
        if matches!(chosen, CalendarTheme::File(_)) && self.themes.is_none() {
            self.read_themes();
        }
        let menu = themes::menu(self.themes.as_ref(), &chosen);
        let combo = control(dialog, PAGE_INTERACTION, ID_CALENDAR_THEME);
        quietly(|| {
            send(combo, CB_RESETCONTENT as u32, 0, 0);
            for (label, _) in &menu.entries {
                add_string(combo, label);
            }
            send(combo, CB_SETCURSEL as u32, menu.selected, 0);
        });
        self.theme_choices = menu.entries.into_iter().map(|(_, choice)| choice).collect();
        self.show_theme_notice(dialog, false);
    }

    fn show_theme_notice(&self, dialog: HWND, speak: bool) {
        let (text, important) = themes::notice(
            self.themes.as_ref(),
            &self.controller.draft().calendar_theme,
            crate::render::font_family_exists,
        );
        let notice = control(dialog, PAGE_INTERACTION, ID_THEME_NOTICE);
        set_text(notice, &text);
        if speak && important {
            announce(notice);
        }
    }

    /// The theme and layout only matter while the ElevenClock calendar is chosen.
    fn enable_calendar_choices(&self, dialog: HWND) {
        let on = self.controller.draft().click == ClickChoice::AppCalendar
            && !self.controller.saving_blocked();
        for id in [
            ID_CALENDAR_THEME,
            ID_CALENDAR_SPACING,
            ID_CALENDAR_VIEW,
            ID_CALENDAR_WEEKS,
            ID_CALENDAR_TODAY,
            ID_CALENDAR_DAY,
        ] {
            enable(dialog, control(dialog, PAGE_INTERACTION, id), on);
        }
    }

    /// Create the themes folder if need be, and show it. The user asked for both.
    fn open_themes_folder(&mut self, dialog: HWND) {
        let opened = themes::folder().is_ok_and(|folder| {
            if std::fs::create_dir_all(&folder).is_err() || themes::check_folder(&folder).is_err() {
                return false;
            }
            let path: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(folder.as_os_str())
                .chain(Some(0))
                .collect();
            // SAFETY: our own folder as a live NUL-terminated path, checked to be a
            // real folder just above; nothing in it is run.
            let result = unsafe {
                ShellExecuteW(
                    Some(dialog),
                    w!("open"),
                    PCWSTR(path.as_ptr()),
                    None,
                    None,
                    SW_SHOWNORMAL,
                )
            };
            result as isize > 32
        });
        if !opened {
            logging::log("the themes folder could not be opened");
            let notice = control(dialog, PAGE_INTERACTION, ID_THEME_NOTICE);
            set_text(notice, "Could not open the themes folder.");
            announce(notice);
        }
    }

    fn open_problem_form(&self, dialog: HWND) {
        if managed::detect() {
            self.support_feedback(dialog, "Share diagnostics with your IT administrator.");
            return;
        }
        // SAFETY: the dialog is ours and the verb and URL are static UTF-16 strings.
        // The URL contains no report text or system details.
        let result = unsafe {
            ShellExecuteW(
                Some(dialog),
                w!("open"),
                w!(
                    "https://github.com/tjorim/ElevenClock-rs/issues/new?template=taskbar-clock.yml"
                ),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        let message = if result as isize <= 32 {
            "Could not open GitHub. Open ElevenClock-rs Issues in your browser."
        } else {
            "Use Copy diagnostics and paste the report into the GitHub form."
        };
        self.support_feedback(dialog, message);
    }

    /// Call after the runtime has handled the pending work: shows a new discovery
    /// answer on the Support page and ends a Refresh status that has waited long
    /// enough.
    pub fn refresh_support<P: Platform>(&mut self, runtime: &Runtime<P>) {
        if let Some(dialog) = open_dialog() {
            self.update_support(dialog, runtime);
        }
    }

    /// Call after every message: handles what the window procedures queued.
    pub fn service<P: Platform>(&mut self, runtime: &mut Runtime<P>) -> Result<(), PlatformError> {
        for event in take_events() {
            let Some(dialog) = open_dialog() else {
                break;
            };
            self.handle(dialog, event, runtime)?;
        }
        Ok(())
    }

    /// Reads managed mode and the update policy now, keeps the diagnostics facts in step
    /// and, when the answer changed, the update controls of an open window.
    fn read_update_access(&mut self) -> UpdateAccess {
        let (managed, update_policy) = (managed::detect(), update_policy::disables_update_checks());
        let environment = &mut self.support.environment;
        if (environment.managed, environment.update_policy) != (managed, update_policy) {
            environment.managed = managed;
            environment.update_policy = update_policy;
            self.support.shown = None;
            if let Some(dialog) = open_dialog() {
                self.show_update_controls(dialog);
            }
        }
        self.support.environment.update_access()
    }

    /// Update controls are shown only while checks are available. Hidden controls leave
    /// the tab order and their mnemonics.
    fn show_update_controls(&self, dialog: HWND) {
        let access = self.support.environment.update_access();
        for id in [ID_UPDATES, ID_CHECK_NOW, ID_AUTO_UPDATE] {
            show(
                dialog,
                control(dialog, PAGE_SUPPORT, id),
                access.is_available(),
            );
        }
        // The draft can change while the checkbox is hidden.
        checked(
            control(dialog, PAGE_SUPPORT, ID_AUTO_UPDATE),
            self.controller.draft().update_check_enabled,
        );
        show(
            dialog,
            control(dialog, PAGE_SUPPORT, ID_UPDATE_POLICY),
            access == UpdateAccess::Policy,
        );
    }

    fn cancel_update(&mut self) {
        self.updates.cancel();
        if let Some(worker) = &self.update_worker {
            worker.cancel();
        }
    }

    fn start_update<P: Platform>(&mut self, dialog: HWND, runtime: &mut Runtime<P>) {
        let access = self.read_update_access();
        if !access.is_available() {
            return;
        }
        let context = runtime.update_context(access);
        if !self
            .updates
            .begin(&mut self.controller.session, context, false)
        {
            self.status = "Couldn't check for updates.".into();
            self.show_status(dialog, runtime);
            return;
        }
        // SAFETY: numeric id of this UI thread; the worker posts only a wakeup.
        self.update_worker = Worker::start(unsafe { GetCurrentThreadId() }, WM_WAKE_SERVICE);
        if self.update_worker.is_none() {
            self.finish_update(CheckResult::Failed(Failure::Network), runtime);
            return;
        }
        enable(dialog, control(dialog, PAGE_SUPPORT, ID_CHECK_NOW), false);
        set_text(control(dialog, PAGE_SUPPORT, ID_CHECK_NOW), "Checking…");
        self.status = CHECKING_STATUS.into();
        self.show_status(dialog, runtime);
    }

    /// The one-shot fired; allow rearming if a distant deadline was clamped by USER.
    pub fn update_timer_fired(&mut self) {
        self.update_due = None;
    }

    /// Background update service, called by the host after lifecycle inputs.
    /// The Settings session also owns background commits, even without a dialog.
    pub fn service_updates<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        let context = runtime.update_context(self.read_update_access());
        let update_automatic = self.controller.active().update_check_enabled();
        if self.support.environment.update_automatic != update_automatic {
            self.support.environment.update_automatic = update_automatic;
            self.support.shown = None;
        }
        self.updates.schedule(&self.controller.session, context);
        if self.updates.needs_cancel()
            && let Some(worker) = &self.update_worker
        {
            worker.cancel();
        }
        self.poll_update(runtime);
        if self.updates.is_due(context.monotonic) {
            if self
                .updates
                .begin(&mut self.controller.session, context, true)
            {
                // SAFETY: numeric id of the owning UI thread, used only for a wakeup.
                self.update_worker =
                    Worker::start(unsafe { GetCurrentThreadId() }, WM_WAKE_SERVICE);
                if self.update_worker.is_none() {
                    self.finish_update(CheckResult::Failed(Failure::Network), runtime);
                }
            } else {
                self.updates.defer();
            }
        }
        let due = self.updates.schedule(&self.controller.session, context);
        if self.update_due != due {
            runtime
                .platform_mut()
                .arm_update_timer(due.map(|d| d.saturating_sub(context.monotonic)));
            self.update_due = due;
        }
        if let Some(dialog) = open_dialog() {
            enable(
                dialog,
                control(dialog, PAGE_SUPPORT, ID_CHECK_NOW),
                self.update_worker.is_none(),
            );
        }
    }

    fn poll_update<P: Platform>(&mut self, runtime: &mut Runtime<P>) {
        let result =
            self.update_worker
                .as_ref()
                .and_then(|worker| match worker.results.try_recv() {
                    Ok(result) => Some(result),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        Some(CheckResult::Failed(Failure::Network))
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                });
        if let Some(result) = result {
            self.update_worker = None;
            self.finish_update(result, runtime);
            if let Some(dialog) = open_dialog() {
                enable(dialog, control(dialog, PAGE_SUPPORT, ID_CHECK_NOW), true);
                set_text(control(dialog, PAGE_SUPPORT, ID_CHECK_NOW), "Check &now");
            }
        }
    }

    fn finish_update<P: Platform>(&mut self, result: CheckResult, runtime: &mut Runtime<P>) {
        let context = runtime.update_context(self.read_update_access());
        let eligible = self
            .updates
            .accepts_result(&self.controller.session, context);
        let (show, notify) = self
            .updates
            .complete(&mut self.controller.session, &result, context);
        if notify && let CheckResult::Available { version, url } = &result {
            runtime.platform_mut().notify_update(version, url);
        }
        if !show && !notify {
            // Quiet automatic failures still contribute their bounded result kind.
            if eligible {
                self.support.environment.update_result = result.kind();
                self.support.shown = None;
            }
            // A manual check that became ineligible (cancelled, managed, policy) must not
            // leave its progress text behind.
            if self.status == CHECKING_STATUS {
                self.status.clear();
                if let Some(dialog) = open_dialog() {
                    self.show_status(dialog, runtime);
                }
            }
            return;
        }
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
        self.release_url = match &result {
            CheckResult::Available { url, .. } => url.clone(),
            _ => update_check::RELEASES_URL.into(),
        };
        self.support.environment.update_result = result.kind();
        self.support.shown = None;
        if show {
            self.status = result.message();
            if let Some(dialog) = open_dialog() {
                self.show_status(dialog, runtime);
                self.update_support(dialog, runtime);
            }
        }
    }

    /// The built-in Windows colour dialog (comdlg32). Returns the chosen colour
    /// on OK, `None` on cancel or error.
    fn pick_color(&self, dialog: HWND, start: Option<FontColor>) -> Option<FontColor> {
        // Start from the draft's colour, not from black.
        let current = start.map_or(0, |c| {
            COLORREF::from(c.r) | COLORREF::from(c.g) << 8 | COLORREF::from(c.b) << 16
        });
        // ChooseColorW requires lpCustColors to point at 16 valid values; a
        // NULL there crashes the dialog on Windows. The array need not outlive
        // the call.
        let mut cust = [0 as COLORREF; 16];
        let mut cc = CHOOSECOLORW {
            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: dialog,
            rgbResult: current,
            lpCustColors: cust.as_mut_ptr(),
            Flags: (CC_FULLOPEN | CC_RGBINIT) as u32,
            ..Default::default()
        };
        // SAFETY: ChooseColorW fills in rgbResult; no borrowed state crosses the
        // call and it runs on the dialog thread outside any window callback.
        let ok = unsafe { ChooseColorW(&mut cc) };
        ok.as_bool().then(|| {
            FontColor::new(
                (cc.rgbResult & 0xff) as u8,
                ((cc.rgbResult >> 8) & 0xff) as u8,
                ((cc.rgbResult >> 16) & 0xff) as u8,
            )
        })
    }

    /// The standard file picker, for the click-action path. `None` on cancel.
    fn browse_path(&self, dialog: HWND) -> Option<String> {
        let mut buffer = vec![0u16; 1024];
        // Double-NUL-terminated filter list, plus its own terminating NUL.
        let filter: Vec<u16> = "Programs and documents\0*.exe;*.lnk;*.bat;*.cmd;*.msc;*\0\0"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: dialog,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            Flags: (OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR) as u32,
            ..Default::default()
        };
        let _com = crate::apartment::Apartment::enter();
        // SAFETY: GetOpenFileNameW fills in lpstrFile; the buffers outlive the
        // call and no borrowed state crosses it.
        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        ok.as_bool()
            .then(|| {
                let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
                String::from_utf16_lossy(&buffer[..len])
            })
            .filter(|text| !text.trim().is_empty())
    }

    /// Take the text of the edit controls as the draft. Multi-line edits send no
    /// notification when their text is set from outside (for example by assistive
    /// technology), so the controls, not the notifications, are the source of truth.
    fn pull_inputs(&mut self, dialog: HWND) {
        let format = get_text(control(dialog, PAGE_DATE, ID_FORMAT));
        self.controller.set_format(&format);
        let font = get_text(control(dialog, PAGE_APPEARANCE, ID_FONT));
        self.controller.set_font_size(&font);
        let family = get_text(control(dialog, PAGE_APPEARANCE, ID_FONT_FAMILY));
        self.controller.set_font_family(&family);
        self.controller.set_click(click_choice(dialog));
        let path = get_text(control(dialog, PAGE_INTERACTION, ID_CLICK_PATH));
        self.controller.set_click_path(&path);
        let extra = get_text(control(dialog, PAGE_POSITION, ID_EXTRA_WIDTH));
        self.controller.set_extra_width(&extra);
        let offset = get_text(control(dialog, PAGE_POSITION, ID_X_OFFSET));
        self.controller.set_x_offset(&offset);
        let offset = get_text(control(dialog, PAGE_POSITION, ID_Y_OFFSET));
        self.controller.set_y_offset(&offset);
    }

    fn handle<P: Platform>(
        &mut self,
        dialog: HWND,
        event: UiEvent,
        runtime: &mut Runtime<P>,
    ) -> Result<(), PlatformError> {
        if matches!(event, UiEvent::Command { .. }) {
            self.pull_inputs(dialog);
        }
        let edited = |this: &mut Self, runtime: &mut Runtime<P>| {
            this.status.clear();
            this.refresh(dialog, runtime);
        };
        match event {
            UiEvent::Relayout => layout_pages(dialog),
            UiEvent::PageChanged => {
                show_selected_page(dialog);
                // The registration can change outside this window (Task Manager,
                // Windows Settings), so the page is read again whenever it is opened.
                self.show_startup(dialog);
                let selected =
                    usize::try_from(send(item(dialog, ID_TAB), TCM_GETCURSEL as u32, 0, 0)).ok();
                if selected.and_then(|index| PAGES.get(index)) == Some(&PAGE_TEMPLATES) {
                    let library_was_missing = self.templates.is_none();
                    self.retry_template_library(dialog);
                    // A library that just came back has its own news.
                    if !(library_was_missing && self.templates.is_some()) {
                        self.show_link_state(dialog);
                    }
                    self.show_status(dialog, runtime);
                } else if is_link_sentence(&self.status) {
                    // It belongs to the Templates page.
                    self.status.clear();
                    self.show_status(dialog, runtime);
                }
            }
            UiEvent::Close => self.finish(dialog),
            UiEvent::Command { id, code } => match (id, code) {
                (id, 0) if (ID_TEMPLATE_SAVE..=ID_TEMPLATE_PROTOCOL).contains(&id) => {
                    self.template_action(dialog, id, runtime)
                }
                (id, _) if id == IDCANCEL => self.finish(dialog),
                (id, _) if id == IDOK => self.apply(dialog, runtime, true),
                (ID_APPLY, _) => self.apply(dialog, runtime, false),
                (ID_COVER, 0) => {
                    let on = send(
                        control(dialog, PAGE_POSITION, ID_COVER),
                        BM_GETCHECK as u32,
                        0,
                        0,
                    ) == 1;
                    self.controller.set_cover_notifications(on);
                    edited(self, runtime);
                }
                (ID_CLOCK_LEFT, 0) => {
                    let on = send(
                        control(dialog, PAGE_POSITION, ID_CLOCK_LEFT),
                        BM_GETCHECK as u32,
                        0,
                        0,
                    ) == 1;
                    self.controller.set_clock_on_left(on);
                    edited(self, runtime);
                }
                (ID_COVER_CLOCK, 0) => {
                    let on = send(
                        control(dialog, PAGE_POSITION, ID_COVER_CLOCK),
                        BM_GETCHECK as u32,
                        0,
                        0,
                    ) == 1;
                    self.controller.set_cover_windows_clock(on);
                    edited(self, runtime);
                }
                (ID_SECOND_CLOCK, 0) => {
                    let on = send(
                        control(dialog, PAGE_POSITION, ID_SECOND_CLOCK),
                        BM_GETCHECK as u32,
                        0,
                        0,
                    ) == 1;
                    self.controller.set_second_clock(on);
                    edited(self, runtime);
                }
                (ID_LOCATION, code) if code == CBN_SELCHANGE as u32 => {
                    let selected = send(
                        control(dialog, PAGE_POSITION, ID_LOCATION),
                        CB_GETCURSEL as u32,
                        0,
                        0,
                    );
                    let location = usize::try_from(selected)
                        .ok()
                        .and_then(|index| LOCATIONS.get(index))
                        .map_or(ClockLocation::Taskbar, |(location, _)| *location);
                    self.controller.set_location(location);
                    edited(self, runtime);
                }
                (ID_PIN_DESKTOP, 0) => {
                    let on = send(
                        control(dialog, PAGE_POSITION, ID_PIN_DESKTOP),
                        BM_GETCHECK as u32,
                        0,
                        0,
                    ) == 1;
                    self.controller.set_pin_to_desktop(on);
                    edited(self, runtime);
                }
                (ID_BOLD, 0) => {
                    let on = send(
                        control(dialog, PAGE_APPEARANCE, ID_BOLD),
                        BM_GETCHECK as u32,
                        0,
                        0,
                    ) == 1;
                    self.controller.set_bold(on);
                    edited(self, runtime);
                }
                (ID_ITALIC, 0) => {
                    let on = send(
                        control(dialog, PAGE_APPEARANCE, ID_ITALIC),
                        BM_GETCHECK as u32,
                        0,
                        0,
                    ) == 1;
                    self.controller.set_italic(on);
                    edited(self, runtime);
                }
                (ID_ALIGNMENT, code) if code == CBN_SELCHANGE as u32 => {
                    let alignment = match send(
                        control(dialog, PAGE_APPEARANCE, ID_ALIGNMENT),
                        CB_GETCURSEL as u32,
                        0,
                        0,
                    ) {
                        0 => TextAlignment::Left,
                        2 => TextAlignment::Right,
                        _ => TextAlignment::Center,
                    };
                    self.controller.set_alignment(alignment);
                    edited(self, runtime);
                }
                (ID_CUSTOM_COLOR, 0) => {
                    let on = send(
                        control(dialog, PAGE_APPEARANCE, ID_CUSTOM_COLOR),
                        BM_GETCHECK as u32,
                        0,
                        0,
                    ) == 1;
                    if on {
                        match self.pick_color(dialog, self.controller.draft().font_color) {
                            Some(color) => self.controller.set_font_color(Some(color)),
                            // Closing the dialog without choosing leaves nothing
                            // checked and no colour set.
                            None => {
                                checked(control(dialog, PAGE_APPEARANCE, ID_CUSTOM_COLOR), false)
                            }
                        }
                    } else {
                        self.controller.set_font_color(None);
                    }
                    edited(self, runtime);
                }
                (ID_COLOR_PICK, 0) => {
                    let start = self.controller.draft().font_color;
                    if let Some(color) = self.pick_color(dialog, start) {
                        checked(control(dialog, PAGE_APPEARANCE, ID_CUSTOM_COLOR), true);
                        self.controller.set_font_color(Some(color));
                        edited(self, runtime);
                    }
                }
                (ID_CUSTOM_BACKGROUND, 0) => {
                    let checkbox = control(dialog, PAGE_APPEARANCE, ID_CUSTOM_BACKGROUND);
                    let color = if send(checkbox, BM_GETCHECK as u32, 0, 0) == 1 {
                        let color =
                            self.pick_color(dialog, self.controller.draft().background_color);
                        // As for the text: cancelling the dialog leaves it off.
                        checked(checkbox, color.is_some());
                        color
                    } else {
                        None
                    };
                    self.controller.set_background_color(color);
                    edited(self, runtime);
                }
                (ID_BACKGROUND_PICK, 0) => {
                    let start = self.controller.draft().background_color;
                    if let Some(color) = self.pick_color(dialog, start) {
                        checked(control(dialog, PAGE_APPEARANCE, ID_CUSTOM_BACKGROUND), true);
                        self.controller.set_background_color(Some(color));
                        edited(self, runtime);
                    }
                }
                (ID_AUTO_UPDATE, 0) if self.read_update_access().is_available() => {
                    self.controller.set_update_check_enabled(
                        send(
                            control(dialog, PAGE_SUPPORT, ID_AUTO_UPDATE),
                            BM_GETCHECK as u32,
                            0,
                            0,
                        ) == 1,
                    );
                    edited(self, runtime);
                }
                (ID_CHECK_NOW, 0) => self.start_update(dialog, runtime),
                (ID_UPDATES, 0) if self.read_update_access().is_available() => {
                    let url: Vec<u16> = self.release_url.encode_utf16().chain(Some(0)).collect();
                    // SAFETY: validated URL, NUL-terminated strings; no borrowed state crosses
                    // the shell call. This runs on the dialog thread outside callbacks.
                    let result = unsafe {
                        ShellExecuteW(
                            Some(dialog),
                            w!("open"),
                            PCWSTR(url.as_ptr()),
                            None,
                            None,
                            SW_SHOW,
                        )
                    };
                    // ShellExecute returns a value greater than 32 on success,
                    // not an owned instance handle or a GetLastError result.
                    self.status = if result as isize <= 32 {
                        "Could not open the release page. Try again or visit GitHub Releases in your browser.".into()
                    } else {
                        "Opened GitHub Releases in your default browser.".into()
                    };
                    self.show_status(dialog, runtime);
                }
                (ID_RESET, _) => {
                    self.controller.reset_to_defaults();
                    // The policy can go before Apply, which would then save the default.
                    if !self.read_update_access().is_available() {
                        self.controller.keep_saved_update_choice();
                    }
                    self.status.clear();
                    self.sync_all(dialog);
                    self.refresh(dialog, runtime);
                }
                (ID_EXIT, _) => {
                    crate::runtime::native::request_exit();
                    self.finish(dialog);
                }
                (ID_STARTUP_CHECK, 0) => {
                    let on = send(
                        control(dialog, PAGE_STARTUP, ID_STARTUP_CHECK),
                        BM_GETCHECK as u32,
                        0,
                        0,
                    ) == 1; // BST_CHECKED
                    self.change_startup(
                        dialog,
                        if on {
                            StartupAction::Enable
                        } else {
                            StartupAction::Disable
                        },
                    );
                }
                (ID_STARTUP_REPAIR, 0) => self.change_startup(dialog, StartupAction::Repair),
                (ID_SUPPORT_REFRESH, _) => self.start_refresh(dialog, runtime),
                (ID_SUPPORT_RESTART, 0) if runtime.diagnostics().discovery_disabled => {
                    crate::runtime::native::request_restart();
                    self.finish(dialog);
                }
                (ID_SUPPORT_COPY, _) => self.copy_report(dialog),
                (ID_SUPPORT_LOGS, 0) => self.open_log_folder(dialog),
                (ID_SUPPORT_FILE_ISSUE, 0) => self.open_problem_form(dialog),
                (ID_PRESET, code) if code == CBN_SELCHANGE as u32 => {
                    let selected = send(
                        control(dialog, PAGE_DATE, ID_PRESET),
                        CB_GETCURSEL as u32,
                        0,
                        0,
                    );
                    // "Custom format" (the last entry) changes nothing.
                    if usize::try_from(selected).is_ok_and(|i| self.controller.select_preset(i)) {
                        self.sync_all(dialog);
                    }
                    edited(self, runtime);
                }
                (ID_FORMAT, EN_CHANGE) => {
                    let text = get_text(control(dialog, PAGE_DATE, ID_FORMAT));
                    self.controller.set_format(&text);
                    edited(self, runtime);
                }
                (ID_FONT, EN_CHANGE) => {
                    let text = get_text(control(dialog, PAGE_APPEARANCE, ID_FONT));
                    self.controller.set_font_size(&text);
                    edited(self, runtime);
                }
                (ID_EXTRA_WIDTH, EN_CHANGE) => {
                    let text = get_text(control(dialog, PAGE_POSITION, ID_EXTRA_WIDTH));
                    self.controller.set_extra_width(&text);
                    edited(self, runtime);
                }
                (ID_X_OFFSET, EN_CHANGE) => {
                    let text = get_text(control(dialog, PAGE_POSITION, ID_X_OFFSET));
                    self.controller.set_x_offset(&text);
                    edited(self, runtime);
                }
                (ID_Y_OFFSET, EN_CHANGE) => {
                    let text = get_text(control(dialog, PAGE_POSITION, ID_Y_OFFSET));
                    self.controller.set_y_offset(&text);
                    edited(self, runtime);
                }
                (ID_CLICK_CALENDAR, 0) | (ID_CLICK_APP_CALENDAR, 0) | (ID_CLICK_LAUNCH, 0) => {
                    let click = click_choice(dialog);
                    self.controller.set_click(click);
                    let launch = click == ClickChoice::Launch;
                    // The path field only matters while its radio is chosen.
                    let editable = !self.controller.saving_blocked();
                    enable(
                        dialog,
                        control(dialog, PAGE_INTERACTION, ID_CLICK_PATH),
                        launch && editable,
                    );
                    enable(
                        dialog,
                        control(dialog, PAGE_INTERACTION, ID_CLICK_BROWSE),
                        launch && editable,
                    );
                    self.enable_calendar_choices(dialog);
                    edited(self, runtime);
                }
                (ID_CALENDAR_SPACING, code) if code == CBN_SELCHANGE as u32 => {
                    let selected = send(
                        control(dialog, PAGE_INTERACTION, ID_CALENDAR_SPACING),
                        CB_GETCURSEL as u32,
                        0,
                        0,
                    );
                    let spacing = usize::try_from(selected)
                        .ok()
                        .and_then(|index| SPACINGS.get(index))
                        .map_or(CalendarSpacing::default(), |(spacing, _)| *spacing);
                    self.controller.set_calendar_options(CalendarOptions {
                        spacing,
                        ..self.controller.draft().calendar_options
                    });
                    edited(self, runtime);
                }
                (ID_CALENDAR_VIEW, code) if code == CBN_SELCHANGE as u32 => {
                    let selected = send(
                        control(dialog, PAGE_INTERACTION, ID_CALENDAR_VIEW),
                        CB_GETCURSEL as u32,
                        0,
                        0,
                    );
                    let view = usize::try_from(selected)
                        .ok()
                        .and_then(|index| VIEWS.get(index))
                        .map_or(CalendarView::default(), |(view, _)| *view);
                    self.controller.set_calendar_options(CalendarOptions {
                        view,
                        ..self.controller.draft().calendar_options
                    });
                    edited(self, runtime);
                }
                (ID_CALENDAR_WEEKS | ID_CALENDAR_TODAY | ID_CALENDAR_DAY, 0) => {
                    let on = |id| {
                        send(
                            control(dialog, PAGE_INTERACTION, id),
                            BM_GETCHECK as u32,
                            0,
                            0,
                        ) == 1
                    };
                    self.controller.set_calendar_options(CalendarOptions {
                        hide_week_numbers: !on(ID_CALENDAR_WEEKS),
                        hide_today: !on(ID_CALENDAR_TODAY),
                        hide_selected_day: !on(ID_CALENDAR_DAY),
                        ..self.controller.draft().calendar_options
                    });
                    edited(self, runtime);
                }
                (ID_CALENDAR_THEME, code) if code == CBN_SELCHANGE as u32 => {
                    let selected = send(
                        control(dialog, PAGE_INTERACTION, ID_CALENDAR_THEME),
                        CB_GETCURSEL as u32,
                        0,
                        0,
                    );
                    let choice = usize::try_from(selected)
                        .ok()
                        .and_then(|index| self.theme_choices.get(index).cloned());
                    if let Some(choice) = choice {
                        self.controller.set_calendar_theme(choice);
                        self.show_theme_notice(dialog, true);
                        edited(self, runtime);
                    }
                }
                // The folder is read when the user goes to choose, never before
                // unless the chosen theme is a file in it.
                (ID_CALENDAR_THEME, code)
                    if code == CBN_SETFOCUS as u32 || code == CBN_DROPDOWN as u32 =>
                {
                    if self.read_themes() {
                        self.show_themes(dialog);
                    }
                }
                (ID_THEMES_FOLDER, 0) => self.open_themes_folder(dialog),
                (ID_CLICK_PATH, EN_CHANGE) => {
                    let text = get_text(control(dialog, PAGE_INTERACTION, ID_CLICK_PATH));
                    self.controller.set_click_path(&text);
                    edited(self, runtime);
                }
                (ID_CLICK_BROWSE, 0) => {
                    if let Some(path) = self.browse_path(dialog) {
                        set_text(control(dialog, PAGE_INTERACTION, ID_CLICK_PATH), &path);
                        self.controller.set_click_path(&path);
                        edited(self, runtime);
                    }
                }
                (ID_FONT_FAMILY, code)
                    if code == CBN_EDITCHANGE as u32 || code == CBN_SELCHANGE as u32 =>
                {
                    let combo = control(dialog, PAGE_APPEARANCE, ID_FONT_FAMILY);
                    // On a selection the edit field still holds the previous name.
                    if code == CBN_SELCHANGE as u32
                        && let Some(name) = selected_item(combo)
                    {
                        set_text(combo, &name);
                    }
                    let text = get_text(combo);
                    self.controller.set_font_family(&text);
                    edited(self, runtime);
                }
                (ID_MONITORS_PRIMARY, _) => {
                    self.controller.set_monitors(Monitors::Primary);
                    edited(self, runtime);
                }
                (ID_MONITORS_ALL, _) => {
                    self.controller.set_monitors(Monitors::All);
                    edited(self, runtime);
                }
                (ID_THEME, code) if code == CBN_SELCHANGE as u32 => {
                    let theme = match send(
                        control(dialog, PAGE_APPEARANCE, ID_THEME),
                        CB_GETCURSEL as u32,
                        0,
                        0,
                    ) {
                        1 => Theme::Light,
                        2 => Theme::Dark,
                        3 => Theme::TaskbarMatch,
                        _ => Theme::System,
                    };
                    self.controller.set_theme(theme);
                    edited(self, runtime);
                }
                (ID_SUPPORT_WHATS_NEW | ID_BANNER_WHATS_NEW, 0) => {
                    self.open_release_notes(runtime)?
                }
                (ID_BANNER_DISMISS, 0) => self.end_announcement(Some(dialog), runtime),
                _ => {}
            },
        }
        Ok(())
    }

    /// Apply, and for OK also close. Persists before the clock is told.
    fn apply<P: Platform>(&mut self, dialog: HWND, runtime: &mut Runtime<P>, close: bool) {
        if !self.read_update_access().is_available() {
            self.controller.keep_saved_update_choice();
        }
        if !self.controller.is_dirty() {
            if close {
                self.finish(dialog);
            } else {
                self.refresh(dialog, runtime);
            }
            return;
        }
        let now = runtime.platform_mut().local_now();
        let mut outcome = self.controller.apply(runtime, now, false);
        if outcome == ApplyOutcome::RecoveryRequired {
            outcome = if confirm_recovery(dialog) {
                self.controller.apply(runtime, now, true)
            } else {
                self.status = "Your damaged saved settings were left as they are.".into();
                self.refresh(dialog, runtime);
                return;
            };
        }
        match outcome {
            ApplyOutcome::Applied(applied) => {
                if !applied.update_check_enabled() && self.updates.is_automatic() {
                    self.cancel_update();
                }
                // Already on disk: only now does the running clock change.
                runtime.handle(Input::Preferences(applied));
                self.controller.finish_first_run();
                if close {
                    self.finish(dialog);
                } else {
                    self.status = "Settings applied.".into();
                    self.sync_all(dialog);
                    self.refresh(dialog, runtime);
                }
            }
            ApplyOutcome::Invalid => {
                self.status = "Settings were not applied. Fix the message shown next to the \
                               highlighted setting."
                    .into();
                self.refresh(dialog, runtime);
                self.focus_problem(dialog, runtime, now);
            }
            ApplyOutcome::NotSaved(message) => {
                logging::log(&format!("settings were not saved: {message}"));
                self.status = format!("Settings were not saved. {message}");
                self.refresh(dialog, runtime);
            }
            // Handled above; a second confirmation is never needed.
            ApplyOutcome::RecoveryRequired => {}
        }
    }

    /// Send the keyboard to the first setting with a message, selecting the
    /// offending text of a format.
    fn focus_problem<P: Platform>(
        &mut self,
        dialog: HWND,
        runtime: &mut Runtime<P>,
        now: time::OffsetDateTime,
    ) {
        let problems = self.controller.evaluate(runtime, now).problems;
        let (page_id, id) = match problems.first() {
            Some(Field::FontSize) => (PAGE_APPEARANCE, ID_FONT),
            Some(Field::FontFamily) => (PAGE_APPEARANCE, ID_FONT_FAMILY),
            Some(Field::ClickPath) => (PAGE_INTERACTION, ID_CLICK_PATH),
            Some(Field::ExtraWidth) => (PAGE_POSITION, ID_EXTRA_WIDTH),
            Some(Field::Offset) => (PAGE_POSITION, ID_X_OFFSET),
            Some(Field::VerticalOffset) => (PAGE_POSITION, ID_Y_OFFSET),
            _ => (PAGE_DATE, ID_FORMAT),
        };
        select_page(dialog, page_id);
        let target = control(dialog, page_id, id);
        // SAFETY: moves focus to a live child control of our own dialog.
        let _ = unsafe { SetFocus(Some(target)) };
        if let Some(selection) = problems
            .format
            .as_ref()
            .and_then(|problem| problem.selection.clone())
            .filter(|_| id == ID_FORMAT)
        {
            send(
                target,
                EM_SETSEL as u32,
                selection.start,
                isize::try_from(selection.end).unwrap_or(isize::MAX),
            );
        } else if id == ID_FONT {
            send(target, EM_SETSEL as u32, 0, -1);
        }
    }

    /// Close without applying: whatever was not applied is discarded.
    fn finish(&mut self, dialog: HWND) {
        if !self.updates.is_automatic() {
            self.cancel_update();
        }
        self.controller.finish_first_run();
        self.controller.discard();
        self.status.clear();
        // SAFETY: destroys our own dialog on its owning thread.
        unsafe {
            let _ = DestroyWindow(dialog);
        }
    }

    /// Give the dialog manager first refusal on keyboard messages (Tab, arrows,
    /// mnemonics, Enter, Escape). Returns whether the message was consumed.
    pub fn handle_message(&self, message: &mut MSG) -> bool {
        let Some(dialog) = open_dialog() else {
            return false;
        };
        // SAFETY: the dialog handle is live while OPEN is non-null.
        unsafe {
            let ours = message.hwnd == dialog || IsChild(dialog, message.hwnd).as_bool();
            // Ctrl+Tab, Ctrl+Shift+Tab and Ctrl+PageUp/PageDown switch pages, as in
            // property sheets. A multi-line edit would otherwise swallow them.
            if ours && message.message == WM_KEYDOWN as u32 && GetKeyState(VK_CONTROL) < 0 {
                let key = message.wParam;
                let step = if key == VK_TAB as usize {
                    Some(if GetKeyState(VK_SHIFT) < 0 {
                        PAGES.len() - 1
                    } else {
                        1
                    })
                } else if key == VK_NEXT as usize {
                    Some(1)
                } else if key == VK_PRIOR as usize {
                    Some(PAGES.len() - 1)
                } else {
                    None
                };
                if let Some(step) = step {
                    let tab = item(dialog, ID_TAB);
                    let current = send(tab, TCM_GETCURSEL as u32, 0, 0).max(0) as usize;
                    send(tab, TCM_SETCURSEL as u32, (current + step) % PAGES.len(), 0);
                    show_selected_page(dialog);
                    queue(UiEvent::PageChanged);
                    let _ = SetFocus(Some(tab));
                    return true;
                }
            }
            IsDialogMessageW(dialog, message).as_bool()
        }
    }

    /// Destroy the window at shutdown. Nothing is saved.
    pub fn close(&mut self) {
        self.cancel_update();
        if let Some(dialog) = open_dialog() {
            self.controller.discard();
            // SAFETY: destroys our own dialog on its owning thread.
            let _ = unsafe { DestroyWindow(dialog) };
        }
    }
}

fn template_link_state() -> Option<Links> {
    current_executable().and_then(|exe| crate::template_protocol::state(&exe).ok())
}

/// The status line's words for a state; `None` is a registry that cannot be read.
fn link_sentence(links: Option<Links>) -> &'static str {
    links.map_or(
        "Could not read the template link registration.",
        Links::describe,
    )
}

fn is_link_sentence(text: &str) -> bool {
    [
        None,
        Some(Links::On),
        Some(Links::Off),
        Some(Links::Taken),
        Some(Links::Abandoned),
    ]
    .into_iter()
    .any(|links| link_sentence(links) == text)
}

/// `None` when the box could not be shown, so that nothing is remembered. No is the
/// default button: registering needs a deliberate Yes.
fn ask_template_links(dialog: HWND) -> Option<bool> {
    // SAFETY: modal message box owned by our dialog; static strings.
    let answer = unsafe {
        MessageBoxW(
            Some(dialog),
            w!(
                "Turn on template links? Open in ElevenClock-rs on the website then opens \
                 this copy. This changes only your Windows account, and you can turn it off \
                 on the Templates page."
            ),
            w!("ElevenClock-rs"),
            (MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) as u32,
        )
    };
    match answer {
        IDYES => Some(true),
        IDNO => Some(false),
        _ => None,
    }
}

fn confirm_delete_preset(dialog: HWND, name: &str) -> bool {
    let text = wide(&format!(
        "Delete the local preset \"{name}\"? This cannot be undone."
    ));
    // SAFETY: modal message box owned by our dialog; `text` is NUL-terminated and outlives the call.
    unsafe {
        MessageBoxW(
            Some(dialog),
            PCWSTR(text.as_ptr()),
            w!("ElevenClock-rs"),
            (MB_YESNO | MB_ICONQUESTION) as u32,
        ) == IDYES
    }
}

fn confirm_recovery(dialog: HWND) -> bool {
    // SAFETY: modal message box owned by our dialog; static strings.
    unsafe {
        MessageBoxW(
            Some(dialog),
            w!(
                "Your saved ElevenClock-rs settings are damaged. ElevenClock-rs will keep a copy \
                 of the damaged data and save your new settings. Continue?"
            ),
            w!("ElevenClock-rs"),
            (MB_YESNO | MB_ICONQUESTION) as u32,
        ) == IDYES
    }
}
