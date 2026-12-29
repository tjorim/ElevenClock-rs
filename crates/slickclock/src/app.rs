//! Runs the clock on the main thread and the command bar on a second one, and stops them together.
use crate::start::{Start, decide};
use clock_windows::{
    PlatformError,
    instance::{self, Acquired, InstanceGuard, LaunchMode, Role},
    preferences_store::{LocalPreferencesStore, PreferenceSession, UnavailableStore},
    runtime::native::{self as clock, ExitAction},
    taskbar::helper,
};
use std::{
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MessageBoxW, PostMessageW, WM_CLOSE,
};

const PAUSE: Duration = Duration::from_millis(100);

pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let line = match Role::from_args(args) {
        // The clock starts this same program again, as a helper that finds the taskbar.
        Role::DiscoveryHelper { generation } => {
            return ExitCode::from(u8::try_from(helper::run(generation)).unwrap_or(1));
        }
        Role::Application(LaunchMode::Startup) => String::new(),
        Role::Application(LaunchMode::Interactive) => blurt::win::command_line(),
    };
    match start(&line) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            show(&e);
            ExitCode::FAILURE
        }
    }
}

fn start(line: &str) -> Result<(), String> {
    let guard = match instance::acquire().map_err(|e| e.to_string())? {
        Acquired::Primary(guard) => Some(guard),
        Acquired::Existing(_) => None,
    };
    let guard = match (decide(guard.is_none(), blurt::win::is_running()), guard) {
        (Start::Both, Some(guard)) => guard,
        (Start::Blocked(name), _) => {
            return Err(format!("{name} is already running. Close it first, then start SlickClock."));
        }
        _ => {
            blurt::win::hand_over(line);
            return Ok(());
        }
    };

    let exit = both(line, &guard);
    drop(guard);
    if exit.map_err(|e| e.to_string())? == ExitAction::Restart {
        let again = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe).arg(instance::STARTUP_MARKER).spawn()
        });
        again.map_err(|e| format!("SlickClock could not restart itself. Please start it again.\n{e}"))?;
    }
    Ok(())
}

fn both(line: &str, guard: &InstanceGuard) -> Result<ExitAction, PlatformError> {
    let clock_done = AtomicBool::new(false);
    let title = guard.names().window_title.clone();
    thread::scope(|s| {
        let bar = s.spawn(|| {
            blurt::win::run(line);
            // `quit` in the bar ends the clock too. Its window may not exist yet, so keep looking.
            while !clock_done.load(Ordering::Acquire) && !close_clock(&title) {
                thread::sleep(PAUSE);
            }
        });
        let exit = run_clock(guard);
        clock_done.store(true, Ordering::Release);
        // Ask once: the bar may stop to ask about notes it could not save.
        while !bar.is_finished() && !blurt::win::close() {
            thread::sleep(PAUSE);
        }
        exit
    })
}

fn run_clock(guard: &InstanceGuard) -> Result<ExitAction, PlatformError> {
    // Start quietly: opening the clock's settings on every launch would cover the bar.
    match LocalPreferencesStore::new() {
        Ok(store) => clock::run(PreferenceSession::open(store), LaunchMode::Startup, guard),
        Err(_) => clock::run(PreferenceSession::open(UnavailableStore), LaunchMode::Startup, guard),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn show(message: &str) {
    let (text, title) = (wide(message), wide("SlickClock"));
    // SAFETY: both strings end in a zero and outlive this call, which waits for the person.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND);
    }
}

fn close_clock(title: &str) -> bool {
    let (class, title) = (wide(instance::HOST_CLASS), wide(title));
    // SAFETY: both strings end in a zero and outlive the calls; a stale window only makes the post fail.
    unsafe {
        let host = FindWindowW(class.as_ptr(), title.as_ptr());
        !host.is_null() && PostMessageW(host, WM_CLOSE, 0, 0) != 0
    }
}
