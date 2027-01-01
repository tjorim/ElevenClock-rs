//! Owns the tray icon and runs each feature on a thread of its own, which is new every time the feature
//! is turned on. Never call Windows while `MODEL` is borrowed: Windows may call straight back in here.
use crate::{
    chime::Chime,
    icon,
    model::{ComponentStatus, Do, End, Feature, Model, Place, Switches},
    settings::{self, Ask, Pages, Shown},
};
use blurt::win::{self as bar, BAR_CLASS, Looks, Open, Within};
use clock_windows::{
    instance::{self, Acquired, LaunchMode, Role},
    preferences_store::{LocalPreferencesStore, PreferenceSession, UnavailableStore},
    runtime::native::{self as clock, ClockClickOverride, ExitAction, RunOptions},
    settings_window::{
        self,
        theme::{Appearance, Chrome},
    },
    taskbar::helper,
    theme::Rgb,
};
use std::{
    cell::{Cell, RefCell},
    io,
    panic::catch_unwind,
    process::ExitCode,
    ptr::{null, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        Memory::{GetProcessHeap, HeapOptimizeResources, HeapSetInformation},
        SystemInformation::GetLocalTime,
        SystemServices::{
            HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
        },
        Threading::{CreateMutexW, GetCurrentProcessId},
    },
    UI::{Shell::*, WindowsAndMessaging::*},
};

const HOST_CLASS: &str = "SlickClockHost";
const TRAY: u32 = WM_APP + 1;
/// Something is waiting in `INBOX`.
const NEWS: u32 = WM_APP + 2;
const RETRY: usize = 1;
const RETRY_MS: u32 = 100;
const SAVE: usize = 3;
/// How long typing in the settings has to stop before it is saved.
const SAVE_MS: u32 = 700;
const SETTLE: usize = 2;
const CHIME: usize = 4;
const RELEASE: usize = 5;
/// How long Settings stays closed before its free memory is given back: right after a close it is often opened again.
const RELEASE_MS: u32 = 5000;
/// How often to look whether the chime is due.
const CHIME_MS: u32 = 1000;
/// How long the command bar usually needs to close. After that it is probably asking something.
const SETTLE_MS: u32 = 600;
/// Enter or Space on the tray icon. Missing from windows-sys.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
/// Marks a WM_COPYDATA message as the command line of another copy.
const LINE: usize = 0x534C_434B;

enum News {
    Ended(Feature, End),
    /// Another copy was started with this line, which may be empty.
    Launched(String),
    /// Something in the settings window.
    Asked(Ask),
    /// The command bar leaves this to us.
    Wanted(Open),
    ClockClicked,
}

/// News from the features' threads, and from other copies that must not be kept waiting.
static INBOX: Mutex<Vec<News>> = Mutex::new(Vec::new());
static CLOCK_OPENS_BAR: AtomicBool = AtomicBool::new(false);
static BAR_AVAILABLE: AtomicBool = AtomicBool::new(false);

thread_local! {
    static MODEL: RefCell<Model> = RefCell::new(Model::new(Switches::default()));
    static HOST: Cell<HWND> = const { Cell::new(null_mut()) };
    static ICON: Cell<HICON> = const { Cell::new(null_mut()) };
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
    /// How many minutes early the chime sounds, and what it remembers.
    static CHIMING: RefCell<(u8, Chime)> = RefCell::default();
    /// Things to say to a feature whose window may not be there yet.
    static LATER: RefCell<Vec<Later>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone)]
enum Later {
    Stop(Feature),
    ShowClock(bool),
    ShowSettings(Option<Place>),
    ShowClockSettings,
    ShowGuide,
    ShowCalendar,
    Line(String),
}

pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (line, quiet) = match Role::from_args(args) {
        // The clock starts this same program again, as a helper that finds the taskbar.
        Role::DiscoveryHelper { generation } => {
            return ExitCode::from(u8::try_from(helper::run(generation)).unwrap_or(1));
        }
        Role::Application(LaunchMode::Startup) => (String::new(), true),
        Role::Application(LaunchMode::Interactive) => (bar::command_line(), false),
    };
    // SAFETY: the name ends in a zero and outlives the call. The handle stays open until we exit.
    let running = unsafe {
        CreateMutexW(null(), 0, wide("SlickClockSingleInstance").as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    };
    let done = match running {
        true if quiet => Ok(()),
        true => hand_over(&line),
        false => host(line, quiet),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            show(&e);
            ExitCode::FAILURE
        }
    }
}

/// Give the line to the copy that is already running.
fn hand_over(line: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let class = wide(HOST_CLASS);
    while Instant::now() < deadline {
        // SAFETY: the class name stays live through the call.
        let host = unsafe { FindWindowW(class.as_ptr(), null()) };
        if bar::command::send_line(host, LINE, line, 3000) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(RETRY_MS.into()));
    }
    Err("SlickClock is already running, but did not respond.".into())
}

fn host(line: String, quiet: bool) -> Result<(), String> {
    bar::bring_over().map_err(|e| {
        format!("SlickClock could not copy your words, notes and options from an older version, so it stopped. The old files are still as they were.\n\n{e}")
    })?;
    bar::register_sounds();
    // The bar says why its files cannot be read; the clock does not need them.
    let (switches, welcomed, chime, ahead, clock_opens_bar) = bar::store().settings().map_or_else(
        |_| (Switches::default(), true, false, 0, false),
        |s| {
            (
                Switches {
                    clock: s.clock,
                    bar: s.command_bar,
                },
                s.welcomed,
                s.chime,
                s.chime_ahead.min(59),
                s.clock_opens_bar,
            )
        },
    );
    settings::set_chime(chime, ahead);
    set_clock_opens_bar(clock_opens_bar);
    settings::set_fresh(!welcomed);
    let (class, title, taskbar) = (wide(HOST_CLASS), wide("SlickClock"), wide("TaskbarCreated"));
    // SAFETY: the strings outlive the calls that read them, and this thread owns every window it makes here.
    unsafe {
        let module = GetModuleHandleW(null());
        const SIZE: usize = 32;
        let size = SIZE as i32;
        let pixels = icon::pixels(SIZE);
        // The opacity in the pixels decides what shows; the mask is only read by older code.
        let mask = [0u8; SIZE * SIZE / 8];
        ICON.set(CreateIcon(
            module,
            size,
            size,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr(),
        ));
        TASKBAR.set(RegisterWindowMessageW(taskbar.as_ptr()));
        let mut c: WNDCLASSW = std::mem::zeroed();
        c.lpfnWndProc = Some(host_proc);
        c.hInstance = module;
        c.hIcon = ICON.get();
        c.lpszClassName = class.as_ptr();
        RegisterClassW(&c);
        // Never shown. It is a normal window because Windows does not tell message-only ones that the taskbar restarted.
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if host.is_null() {
            return Err(format!(
                "SlickClock could not start.\n{}",
                io::Error::last_os_error()
            ));
        }
        HOST.set(host);
        time_chime(chime, ahead);
        MODEL.set(Model::new(switches));
        act(MODEL.with_borrow_mut(Model::launch));
        // After the features: this waits for Explorer, for seconds when it is busy, as at sign-in.
        tray(true);
        if !line.is_empty() {
            open(line);
        } else if !welcomed && !quiet {
            // At sign-in nobody asked for it. It waits for a start by hand.
            act(MODEL.with_borrow_mut(Model::guide));
        }

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}

fn act(steps: Vec<Do>) {
    for step in steps {
        match step {
            Do::Save(s) => {
                if let Err(e) = save(s) {
                    show(&format!(
                        "SlickClock could not save this choice, so it will not be remembered.\n{e}"
                    ));
                }
            }
            Do::Start(f) => start(f, false),
            Do::StartCalendar => start(Feature::Clock, true),
            Do::Stop(f) => later(Later::Stop(f)),
            Do::ShowClock(on) => later(Later::ShowClock(on)),
            Do::ShowSettings(at) => later(Later::ShowSettings(at)),
            Do::ShowClockSettings => later(Later::ShowClockSettings),
            Do::ShowGuide => later(Later::ShowGuide),
            Do::ShowCalendar => later(Later::ShowCalendar),
            Do::Tell(why) => {
                // The message stays up until it is read, and the switches should be right meanwhile.
                publish(false);
                show(&why);
            }
            // SAFETY: our own window, on its own thread.
            Do::Exit => unsafe {
                DestroyWindow(HOST.get());
            },
        }
    }
    publish(false);
}

/// Bring the switches in the settings window up to date. A bar that was asked to close counts as closed,
/// until it is `settled` that it is staying open.
fn publish(settled: bool) {
    let (clock, bar, stopping) = MODEL.with_borrow(|m| {
        (
            m.is_on(Feature::Clock),
            m.is_on(Feature::Bar),
            m.is_stopping(Feature::Bar),
        )
    });
    let bar = bar && (settled || !stopping);
    settings::show(Shown { clock, bar });
    BAR_AVAILABLE.store(bar, Ordering::Relaxed);
    // SAFETY: a timer on our own window, and an empty message that makes the settings window look again.
    unsafe {
        if stopping && !settled {
            SetTimer(HOST.get(), SETTLE, SETTLE_MS, None);
        } else {
            KillTimer(HOST.get(), SETTLE);
        }
        if let Some(window) = window_of(Feature::Clock) {
            PostMessageW(window, WM_NULL, 0, 0);
        }
    }
}

// ---- features ----

fn start(f: Feature, calendar: bool) {
    // These were meant for the previous run, and the new one starts with the switch as it is now.
    LATER.with_borrow_mut(|l| {
        l.retain(|x| match x {
            Later::Stop(g) => *g != f,
            Later::ShowClock(_) | Later::ShowCalendar => f != Feature::Clock,
            _ => true,
        })
    });
    let host = HOST.get() as usize;
    let icon = ICON.get() as usize;
    let clock_on = MODEL.with_borrow(|m| m.is_on(Feature::Clock));
    let spawned = thread::Builder::new().spawn(move || {
        let end = catch_unwind(|| match f {
            Feature::Clock => run_clock(host, clock_on, calendar),
            Feature::Bar => run_bar(host, icon),
        });
        let end = end.unwrap_or_else(|_| {
            End::Failed(format!(
                "The {} stopped because of an error in the program.",
                name(f)
            ))
        });
        tell(host, News::Ended(f, end));
    });
    if let Err(e) = spawned {
        tell(
            host,
            News::Ended(
                f,
                End::Failed(format!("The {} could not start.\n{e}", name(f))),
            ),
        );
    }
}

fn run_clock(host: usize, on: bool, calendar: bool) -> End {
    let guard = match instance::acquire() {
        Ok(Acquired::Primary(guard)) => guard,
        Ok(Acquired::Existing(_)) => return End::Failed(taken(Feature::Clock)),
        Err(e) => return End::Failed(e.to_string()),
    };
    // Start quietly: opening the settings every time would be in the way.
    let launch = LaunchMode::Startup;
    let options = RunOptions {
        tray_icon: false,
        clock: on,
        calendar,
        container: Some(Box::new(Pages {
            ask: move |ask| tell(host, News::Asked(ask)),
        })),
        clock_click: Some(ClockClickOverride {
            available: Box::new(|| {
                CLOCK_OPENS_BAR.load(Ordering::Relaxed) && BAR_AVAILABLE.load(Ordering::Relaxed)
            }),
            activate: Box::new(move || tell(host, News::ClockClicked)),
            help: "Opens the command bar",
        }),
    };
    let exit = match LocalPreferencesStore::new() {
        Ok(store) => clock::run_with(PreferenceSession::open(store), launch, &guard, options),
        Err(_) => clock::run_with(
            PreferenceSession::open(UnavailableStore),
            launch,
            &guard,
            options,
        ),
    };
    match exit {
        Ok(ExitAction::Stop) => End::Quit,
        Ok(ExitAction::Idle) => End::Idle,
        Ok(ExitAction::Restart) => End::Restart,
        Err(e) => End::Failed(e.to_string()),
    }
}

fn run_bar(host: usize, icon: usize) -> End {
    let within = Within {
        icon: icon as HICON,
        looks: Box::new(looks),
        open: Box::new(move |what| tell(host, News::Wanted(what))),
    };
    match bar::run(within) {
        bar::End::Quit => End::Quit,
        bar::End::Taken => End::Failed(taken(Feature::Bar)),
        // It has shown its own message.
        bar::End::Failed => End::Failed(String::new()),
    }
}

/// The colors of the settings window, for the bar's own.
fn looks() -> Looks {
    let appearance = settings_window::system_appearance();
    let c = Chrome::new(appearance);
    let rgb = |c: Rgb| u32::from_be_bytes([0, c.r, c.g, c.b]);
    Looks {
        dark: c.dark,
        high_contrast: c.high_contrast,
        window: rgb(c.window),
        card: rgb(c.card),
        line: rgb(c.line),
        text: rgb(c.text),
        dim: rgb(c.dim),
        control: rgb(c.control),
        control_text: rgb(match appearance {
            Appearance::HighContrast(system) => system.button_text,
            Appearance::Normal { .. } => c.text,
        }),
        edge: rgb(c.control_edge),
        under: rgb(c.control_under),
        hover: rgb(c.hover),
        accent: rgb(c.accent),
    }
}

fn name(f: Feature) -> &'static str {
    match f {
        Feature::Clock => "taskbar clock",
        Feature::Bar => "command bar",
    }
}

fn taken(f: Feature) -> String {
    let program = match f {
        Feature::Clock => "ElevenClock-rs",
        Feature::Bar => "Blurt",
    };
    match f {
        // Settings needs the clock's part of the program too.
        Feature::Clock => format!("{program} is already running. Close it, then try again."),
        Feature::Bar => format!(
            "{program} is already running. Close it, then turn on the {} in SlickClock.",
            name(f)
        ),
    }
}

fn tell(host: usize, news: News) {
    INBOX.lock().unwrap_or_else(|e| e.into_inner()).push(news);
    // SAFETY: posting is allowed from any thread, and a window that is gone only makes it fail.
    unsafe {
        PostMessageW(host as HWND, NEWS, 0, 0);
    }
}

/// The feature's main window, if it is open in this program and not in an older, separate one.
fn window_of(f: Feature) -> Option<HWND> {
    own_window(match f {
        Feature::Clock => instance::HOST_CLASS,
        Feature::Bar => BAR_CLASS,
    })
}

fn own_window(class: &str) -> Option<HWND> {
    let class = wide(class);
    let mut at = null_mut();
    loop {
        // SAFETY: the class name outlives the call; a window that closes meanwhile only ends the search.
        unsafe {
            at = FindWindowExW(null_mut(), at, class.as_ptr(), null());
            if at.is_null() {
                return None;
            }
            let mut owner = 0;
            GetWindowThreadProcessId(at, &mut owner);
            if owner == GetCurrentProcessId() {
                return Some(at);
            }
        }
    }
}

fn is_running(f: Feature) -> bool {
    MODEL.with_borrow(|m| m.is_running(f))
}

fn later(what: Later) {
    LATER.with_borrow_mut(|l| l.push(what));
    deliver();
}

/// Try everything in `LATER`, and come back soon for what is left.
fn deliver() {
    let mut left = Vec::new();
    for item in LATER.take() {
        let f = match &item {
            Later::Stop(f) => *f,
            Later::ShowClock(_)
            | Later::ShowSettings(_)
            | Later::ShowClockSettings
            | Later::ShowGuide
            | Later::ShowCalendar => Feature::Clock,
            Later::Line(_) => Feature::Bar,
        };
        if !is_running(f) {
            continue;
        }
        let Some(window) = window_of(f) else {
            left.push(item);
            continue;
        };
        match &item {
            // SAFETY: posting to a window that has just closed only fails.
            Later::Stop(_) => unsafe {
                PostMessageW(window, WM_CLOSE, 0, 0);
            },
            // SAFETY: as above.
            Later::ShowClock(on) => unsafe {
                PostMessageW(window, instance::WM_SHOW_CLOCK, usize::from(*on), 0);
            },
            // SAFETY: as above.
            Later::ShowSettings(at) => unsafe {
                let (page, field) = at.map_or((0, 0), |at| {
                    (usize::from(at.page) + 1, isize::from(at.field as i16) + 1)
                });
                PostMessageW(window, instance::WM_SHOW_SETTINGS, page, field);
            },
            // SAFETY: as above.
            Later::ShowClockSettings => unsafe {
                PostMessageW(window, instance::WM_SHOW_CLOCK_SETTINGS, 0, 0);
            },
            // SAFETY: as above.
            Later::ShowGuide => unsafe {
                PostMessageW(window, instance::WM_SHOW_GUIDE, 0, 0);
            },
            // SAFETY: as above.
            Later::ShowCalendar => unsafe {
                PostMessageW(window, instance::WM_SHOW_CALENDAR, 0, 0);
            },
            Later::Line(line) => {
                bar::send_to_bar(window, line);
            }
        }
    }
    let waiting = LATER.with_borrow_mut(|l| {
        left.append(l);
        *l = left;
        !l.is_empty()
    });
    // SAFETY: a timer on our own window.
    unsafe {
        if waiting {
            SetTimer(HOST.get(), RETRY, RETRY_MS, None);
        } else {
            KillTimer(HOST.get(), RETRY);
        }
    }
}

/// SlickClock was started again, or its icon clicked: bring up the bar, or else the settings.
fn open(line: String) {
    if is_running(Feature::Bar) {
        later(Later::Line(line));
    } else if !line.is_empty() {
        show("The command bar is off. Turn it on in SlickClock's settings, then try again.");
    } else {
        show_settings(None);
    }
}

fn show_settings(at: Option<Place>) {
    act(MODEL.with_borrow_mut(|m| m.settings(at)));
}

/// What the command bar would otherwise show in a window of its own.
fn wanted(what: Open) {
    match what {
        Open::Settings => show_settings(Some(settings::bar_options())),
        Open::Words => show_settings(Some(settings::all_words())),
        Open::Help => show_settings(Some(settings::help())),
        Open::NewWord(word) => {
            show_settings(Some(settings::new_word(word)));
            asked(Ask::SaveSoon);
        }
        Open::EditWord(word) => show_settings(Some(settings::edit_word(word))),
        Open::Calendar => act(MODEL.with_borrow_mut(Model::calendar)),
        Open::ClockSettings => act(MODEL.with_borrow_mut(Model::clock_settings)),
    }
}

fn set_clock_opens_bar(on: bool) {
    settings::set_clock_opens_bar(on);
    CLOCK_OPENS_BAR.store(on, Ordering::Relaxed);
}

fn asked(ask: Ask) {
    match ask {
        Ask::Clock(on) => switch(Feature::Clock, on),
        Ask::Bar(on) => switch(Feature::Bar, on),
        // SAFETY: a timer on our own window, which starts again with every letter.
        Ask::SaveSoon => unsafe {
            SetTimer(HOST.get(), SAVE, SAVE_MS, None);
        },
        Ask::Line(line) => open(line),
        Ask::ClockOpensBar(on) => {
            match bar::store().change_settings(|s| s.clock_opens_bar = on) {
                Ok(()) => set_clock_opens_bar(on),
                Err(e) => {
                    set_clock_opens_bar(CLOCK_OPENS_BAR.load(Ordering::Relaxed));
                    show(&format!(
                        "SlickClock could not save the clock shortcut.\n{e}"
                    ));
                }
            }
            publish(false);
        }
        Ask::Chime { on, ahead } => {
            time_chime(on, ahead);
            if let Err(e) = bar::store().change_settings(|s| (s.chime, s.chime_ahead) = (on, ahead))
            {
                show(&format!("SlickClock could not save the chime.\n{e}"));
            }
        }
        Ask::Welcomed => {
            if let Err(e) = bar::store().change_settings(|s| s.welcomed = true) {
                show(&format!(
                    "SlickClock could not save that you have seen the guide, so it will open again.\n{e}"
                ));
            }
        }
        // SAFETY: a timer on our own window, which starts again with every close.
        Ask::Closed => unsafe {
            SetTimer(HOST.get(), RELEASE, RELEASE_MS, None);
        },
        Ask::Delete(name) => {
            if confirm(&format!("Delete the word \"{name}\"?")) {
                settings::delete();
                show_settings(Some(settings::all_words()));
            }
        }
        Ask::ClearHistory => {
            if confirm("Clear the history of what you typed in the bar?") {
                settings::clear_history();
                publish(false);
            }
        }
        Ask::Go(place) => show_settings(Some(place)),
        Ask::MoveNotes { usual } => bar::move_notes(settings_window(), usual),
        Ask::Browse => {
            if let Some(path) = bar::pick_target(settings_window()) {
                settings::set_target(&path.to_string_lossy());
                asked(Ask::SaveSoon);
                publish(false);
            }
        }
        Ask::ExportListed => bar::export_words(settings_window(), &settings::listed_words()),
        Ask::Copy(text) => {
            if !bar::set_clipboard(settings_window(), &text) {
                show("The clipboard is busy; try again");
            }
        }
        Ask::FromProgram => match bar::pick_running(settings_window()) {
            Ok(Some(path)) => {
                settings::set_target(&path.to_string_lossy());
                asked(Ask::SaveSoon);
                publish(false);
            }
            Ok(None) => {}
            Err(why) => show(&why),
        },
    }
}

/// Turn a feature on or off, unless it is already that way.
fn switch(f: Feature, on: bool) {
    if MODEL.with_borrow(|m| m.is_on(f)) != on {
        act(MODEL.with_borrow_mut(|m| m.toggle(f)));
    } else {
        publish(false);
    }
}

// ---- tray icon and menu ----

fn tray(show: bool) {
    // SAFETY: `n` is filled in for the size it states, and the icon lives until we exit.
    unsafe {
        let mut n: NOTIFYICONDATAW = std::mem::zeroed();
        n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = HOST.get();
        n.uID = 1;
        if !show {
            Shell_NotifyIconW(NIM_DELETE, &n);
            return;
        }
        n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        n.uCallbackMessage = TRAY;
        n.hIcon = ICON.get();
        for (to, from) in n.szTip.iter_mut().zip("SlickClock".encode_utf16()) {
            *to = from;
        }
        Shell_NotifyIconW(NIM_ADD, &n);
        // Version 4 also reports the keyboard, and where the icon is.
        n.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &n);
    }
}

fn menu(at: POINT) {
    const CLOCK: usize = 1;
    const BAR: usize = 2;
    const TYPE: usize = 3;
    const WORDS: usize = 4;
    const NOTES: usize = 5;
    const SETTINGS: usize = 6;
    const QUIT: usize = 7;
    const RELEASES: usize = 8;
    let component = |status: ComponentStatus<'_>, label: &str, retry: &str| match status {
        ComponentStatus::Enabled => (format!("{label} (on)"), MF_CHECKED, None),
        ComponentStatus::Disabled => (format!("{label} (off)"), 0, None),
        ComponentStatus::Failed(why) => {
            let reason = why
                .lines()
                .next()
                .filter(|line| !line.is_empty())
                .unwrap_or("Could not start. Check the command bar profile.");
            let reason = clock_windows::support::redact(reason).replace('&', "&&");
            (retry.to_owned(), 0, Some(reason))
        }
    };
    let (clock, bar) = MODEL.with_borrow(|m| {
        (
            component(
                m.status(Feature::Clock),
                "Taskbar &clock",
                "Retry taskbar &clock",
            ),
            component(m.status(Feature::Bar), "Command &bar", "Retry command &bar"),
        )
    });
    let bar_on = bar.1 == MF_CHECKED;
    let notes_on = bar_on && bar::options().is_ok_and(|o| o.notes);
    let need = |on| if on { 0 } else { MF_GRAYED };
    let items = [
        Some((CLOCK, clock.0.as_str(), clock.1)),
        clock.2.as_deref().map(|reason| (0, reason, MF_GRAYED)),
        Some((BAR, bar.0.as_str(), bar.1)),
        bar.2.as_deref().map(|reason| (0, reason, MF_GRAYED)),
        Some((0, "", 0)),
        Some((TYPE, "&Type a command", need(bar_on))),
        Some((WORDS, "&Words...", 0)),
        Some((NOTES, "&Notes", need(notes_on))),
        Some((SETTINGS, "&Settings...", 0)),
        Some((
            RELEASES,
            concat!("SlickClock ", env!("CARGO_PKG_VERSION"), " &downloads..."),
            0,
        )),
        Some((0, "", 0)),
        Some((QUIT, "&Quit SlickClock", 0)),
    ];
    // SAFETY: the labels outlive the calls that copy them, and the menu is destroyed after use.
    let pick = unsafe {
        let menu = CreatePopupMenu();
        for (id, label, flags) in items.into_iter().flatten() {
            if label.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            } else {
                AppendMenuW(menu, MF_STRING | flags, id, wide(label).as_ptr());
            }
        }
        // Both needed so that the menu closes when someone clicks elsewhere.
        SetForegroundWindow(HOST.get());
        // Above the pointer, and for the left button only: a double right-click would otherwise land on Quit.
        let pick = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN,
            at.x,
            at.y,
            0,
            HOST.get(),
            null(),
        );
        PostMessageW(HOST.get(), WM_NULL, 0, 0);
        DestroyMenu(menu);
        pick as usize
    };
    match pick {
        CLOCK => act(MODEL.with_borrow_mut(|m| m.toggle(Feature::Clock))),
        BAR => act(MODEL.with_borrow_mut(|m| m.toggle(Feature::Bar))),
        TYPE => open(String::new()),
        WORDS => wanted(Open::Words),
        NOTES => open("jot".into()),
        SETTINGS => show_settings(None),
        RELEASES => {
            // SAFETY: the string outlives the call. The fixed URL is for SlickClock's releases.
            let opened = unsafe {
                ShellExecuteW(
                    HOST.get(),
                    null(),
                    wide("https://github.com/tjorim/slickclock/releases").as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                )
            };
            if opened as isize <= 32 {
                show("Could not open the SlickClock downloads page.");
            }
        }
        QUIT => act(MODEL.with_borrow_mut(Model::quit)),
        _ => {}
    }
}

unsafe extern "system" fn host_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        NEWS => {
            let news = std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()));
            for n in news {
                match n {
                    News::Ended(f, how) => act(MODEL.with_borrow_mut(|m| m.ended(f, how))),
                    News::Launched(line) => open(line),
                    News::Asked(ask) => asked(ask),
                    News::Wanted(what) => wanted(what),
                    News::ClockClicked => {
                        if is_running(Feature::Bar) {
                            later(Later::Line(String::new()));
                        }
                    }
                }
            }
        }
        WM_COPYDATA => {
            // SAFETY: this is the current system-marshalled WM_COPYDATA message.
            let Some(line) = (unsafe { bar::command::receive_line(l, LINE) }) else {
                return 0;
            };
            tell(h as usize, News::Launched(line));
            return 1;
        }
        TRAY => {
            let at = POINT {
                x: (w & 0xFFFF) as i16 as i32,
                y: (w >> 16 & 0xFFFF) as i16 as i32,
            };
            match l as u32 & 0xFFFF {
                WM_CONTEXTMENU => menu(at),
                NIN_SELECT | NIN_KEYSELECT => open(String::new()),
                _ => {}
            }
        }
        WM_TIMER if w == RETRY => deliver(),
        WM_TIMER if w == SETTLE => publish(true),
        WM_TIMER if w == CHIME => chime(),
        WM_TIMER if w == SAVE => {
            // SAFETY: a timer on our own window.
            unsafe { KillTimer(h, SAVE) };
            settings::flush();
            publish(false);
        }
        WM_TIMER if w == RELEASE => {
            // SAFETY: a timer on our own window.
            unsafe { KillTimer(h, RELEASE) };
            // One that is open again needs it, and asks again when it closes.
            if settings_window().is_null() {
                release_free_memory();
            }
        }
        WM_ENDSESSION if w != 0 => {
            settings::flush();
        }
        WM_CLOSE => act(MODEL.with_borrow_mut(Model::quit)),
        WM_DESTROY => {
            settings::flush();
            tray(false);
            // SAFETY: ends this thread's own message loop.
            unsafe { PostQuitMessage(0) }
        }
        _ if m == TASKBAR.get() && m != 0 => tray(true),
        // SAFETY: the default handling of a message we were given.
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    }
    0
}

/// Give memory that is free, but that the heap still holds, back to Windows. Settings leaves a lot of it.
fn release_free_memory() {
    let how = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    // SAFETY: a live structure of the length given, which is only read, and the process heap, which always exists.
    // A refusal leaves the heap as it is.
    unsafe {
        HeapSetInformation(
            GetProcessHeap(),
            HeapOptimizeResources,
            (&raw const how).cast(),
            size_of_val(&how),
        );
    }
}

// ---- the chime ----

/// It hangs on our own window, so it goes on with the clock and the command bar off.
fn time_chime(on: bool, ahead: u8) {
    CHIMING.with_borrow_mut(|c| c.0 = ahead);
    // SAFETY: a timer on our own window.
    unsafe {
        if on {
            SetTimer(HOST.get(), CHIME, CHIME_MS, None);
        } else {
            KillTimer(HOST.get(), CHIME);
        }
    }
}

fn chime() {
    // SAFETY: fills the structure it is given.
    let local = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    // Counted from a fixed moment, so it does not go back when the clocks do.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 60);
    if CHIMING.with_borrow_mut(|c| c.1.due(now, u32::from(local.wMinute), c.0)) {
        bar::hourly_chime();
        // The bar shows it too, so a muted computer still has the hour.
        bar::chime();
    }
}

// ---- files and messages ----

fn save(on: Switches) -> io::Result<()> {
    bar::store().change_settings(|s| (s.clock, s.command_bar) = (on.clock, on.bar))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn show(message: &str) {
    let (text, title) = (wide(message), wide("SlickClock"));
    // SAFETY: both strings end in a zero and outlive this call, which waits for the person.
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        );
    }
}

/// Null if it is closed.
fn settings_window() -> HWND {
    own_window("ElevenClock-rs.Settings").unwrap_or(null_mut())
}

fn confirm(question: &str) -> bool {
    let (text, title) = (wide(question), wide("SlickClock"));
    // SAFETY: both strings end in a zero and outlive this call, which waits for the person.
    unsafe {
        MessageBoxW(
            settings_window(),
            text.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND,
        ) == IDYES
    }
}
