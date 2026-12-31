//! The parts that act on the system.
use super::util::*;
use crate::engine::{on_network, Action};
use crate::{
    engine::{Host, System},
    idle,
    words::Show,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{
    cell::RefCell,
    path::Path,
    ptr::{null, null_mut},
    sync::Mutex,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::InvalidateRect,
    Security::*,
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{Com::*, Environment::*, Power::*, SystemInformation::*, Threading::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};

thread_local! {
    /// The IPv4 address at the last look. Empty without a network, and until the first look.
    static IP: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Look up the local IPv4 address again. Call this off the paint path: connecting can wait for a driver.
pub fn refresh_ip() {
    remember_ip(idle::local_ip());
}
fn remember_ip(ip: Option<String>) {
    IP.set(ip.unwrap_or_default())
}

fn cached_ip() -> String {
    IP.with(|slot| {
        let ip = slot.borrow();
        if ip.is_empty() {
            "-".into()
        } else {
            ip.clone()
        }
    })
}

fn system_drive() -> char {
    std::env::var("SystemDrive")
        .ok()
        .and_then(|s| s.chars().next())
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| c.is_ascii_alphabetic())
        .unwrap_or('C')
}

fn free_bytes(drive: char) -> Option<u64> {
    let path = wide(&format!("{drive}:\\"));
    let mut free = 0u64;
    unsafe {
        (GetDiskFreeSpaceExW(path.as_ptr(), &mut free, null_mut(), null_mut()) != 0).then_some(free)
    }
}

/// By letter. Not per thread: a bar that is switched off and on again must not ask a drive that still hangs.
static DISKS: Mutex<[idle::Disk; 26]> = Mutex::new([idle::Disk::NEW; 26]);

fn disk_space(name: &str) -> Option<String> {
    let drive = idle::disk_letter(name)?.unwrap_or_else(system_drive);
    let at = (drive as u8 - b'A') as usize;
    let (shown, ask) = DISKS.lock().unwrap()[at].look(Instant::now());
    if ask {
        let bar = super::BAR.get() as usize;
        let asked = std::thread::Builder::new().spawn(move || {
            let free = free_bytes(drive).map(idle::format_disk);
            // Without waiting for the next tick, or the first look would show "-" for a second.
            if DISKS.lock().unwrap()[at].answer(free) {
                unsafe {
                    InvalidateRect(bar as HWND, null(), 0);
                }
            }
        });
        if asked.is_err() {
            DISKS.lock().unwrap()[at].answer(None);
        }
    }
    Some(shown)
}

pub struct Real;
impl Host for Real {
    fn var(&self, name: &str) -> Option<String> {
        if name.is_empty() || name.contains(['=', '\0']) {
            return None;
        }
        std::env::var(name).ok()
    }
    fn clipboard(&self) -> String {
        clipboard_or_files()
    }
    fn exe_dir(&self) -> String {
        exe_dir().to_string_lossy().into_owned()
    }
}

pub fn open(
    target: &str,
    params: &str,
    dir: &str,
    show: Show,
    admin: bool,
    other_user: bool,
) -> Result<(), String> {
    open_with(target, params, dir, show, admin, other_user, 0)
}
fn open_with(
    target: &str,
    params: &str,
    dir: &str,
    show: Show,
    admin: bool,
    other_user: bool,
    flags: u32,
) -> Result<(), String> {
    let (file, args, verb) = (
        wide(target),
        wide(params),
        wide(if other_user { "runasuser" } else { "runas" }),
    );
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let dir = wide(if dir.is_empty() { &home } else { dir });
    unsafe {
        let mut s: SHELLEXECUTEINFOW = std::mem::zeroed();
        s.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        s.fMask = SEE_MASK_FLAG_NO_UI | flags;
        s.lpVerb = if admin || other_user {
            verb.as_ptr()
        } else {
            null()
        };
        s.lpFile = file.as_ptr();
        s.lpParameters = args.as_ptr();
        s.lpDirectory = dir.as_ptr();
        s.nShow = match show {
            Show::Normal => SW_SHOWNORMAL,
            Show::Minimized => SW_SHOWMINNOACTIVE,
            Show::Maximized => SW_SHOWMAXIMIZED,
        };
        if ShellExecuteExW(&mut s) != 0 {
            return Ok(());
        }
        match GetLastError() {
            // The person said no to the elevation prompt.
            ERROR_CANCELLED => Ok(()),
            // No program is set for this kind of file: let the person pick one.
            ERROR_NO_ASSOCIATION if !admin && !other_user => {
                let pick = wide("openas");
                s.lpVerb = pick.as_ptr();
                s.fMask = flags;
                ShellExecuteExW(&mut s);
                Ok(())
            }
            e => Err(format!(
                "Could not open {target}: {}",
                std::io::Error::from_raw_os_error(e as i32)
            )),
        }
    }
}

/// Whether opening this has to wait for the network. Windows knows the kind of a drive without asking the drive. One that
/// is not there may be a network drive that is still to be connected.
pub fn far(path: &str) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    // Missing from windows-sys 0.59.
    const DRIVE_NO_ROOT_DIR: u32 = 1;
    const DRIVE_REMOTE: u32 = 4;
    on_network(path, |drive| {
        matches!(
            unsafe { GetDriveTypeW(wide(&format!("{drive}:\\")).as_ptr()) },
            DRIVE_REMOTE | DRIVE_NO_ROOT_DIR
        )
    })
}

/// What came of opening something, and the line that is still to be tried in another way if it failed.
pub type Outcome = (Result<(), String>, Option<String>);

/// Threads that are opening something. A bar has one at most, but one that hangs outlives a bar that is turned off.
static OPENING: AtomicUsize = AtomicUsize::new(0);

/// Do an `Action::Open` on another thread, and call `done` there. False if there can be no thread now.
pub fn open_far(action: Action, done: impl FnOnce(Outcome) + Send + 'static) -> bool {
    let Action::Open {
        target,
        params,
        dir,
        show,
        admin,
        other_user,
        typed,
        ..
    } = action
    else {
        return false;
    };
    let job = move || {
        // Parts of Windows that open files need COM. The thread ends after this, so nothing may be left for later.
        let com = unsafe {
            CoInitializeEx(
                null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        } >= 0;
        let open = |target: &str, params: &str, dir: &str| {
            open_with(
                target,
                params,
                dir,
                show,
                admin,
                other_user,
                SEE_MASK_NOASYNC,
            )
        };
        let outcome = match (open(&target, &params, &dir), typed) {
            // The whole line may be a path with spaces in it.
            (Err(_), Some(line)) if line.contains(' ') && Path::new(&line).exists() => {
                (open(&line, "", ""), None)
            }
            other => other,
        };
        if com {
            unsafe { CoUninitialize() }
        }
        OPENING.fetch_sub(1, Ordering::Relaxed);
        done(outcome);
    };
    let started = OPENING.fetch_add(1, Ordering::Relaxed) < 4
        && std::thread::Builder::new().spawn(job).is_ok();
    if !started {
        OPENING.fetch_sub(1, Ordering::Relaxed);
    }
    started
}

/// Missing from windows-sys 0.59.
const SC_SCREENSAVE: usize = 0xF140;

pub fn system(bar: HWND, what: System) -> Result<(), String> {
    unsafe {
        match what {
            System::ScreenSave => {
                PostMessageW(bar, WM_SYSCOMMAND, SC_SCREENSAVE, 0);
            }
            // Closing the desktop shell window brings up the normal shutdown dialog.
            System::Shutdown => {
                let desk = FindWindowW(wide("Progman").as_ptr(), null());
                if desk.is_null() {
                    return Err("Could not find the desktop".into());
                }
                PostMessageW(desk, WM_CLOSE, 0, 0);
            }
            System::Standby | System::Hibernate => {
                let mut token = null_mut();
                if OpenProcessToken(
                    GetCurrentProcess(),
                    TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                    &mut token,
                ) != 0
                {
                    let mut p: TOKEN_PRIVILEGES = std::mem::zeroed();
                    p.PrivilegeCount = 1;
                    p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
                    LookupPrivilegeValueW(
                        null(),
                        wide("SeShutdownPrivilege").as_ptr(),
                        &mut p.Privileges[0].Luid,
                    );
                    AdjustTokenPrivileges(token, 0, &p, 0, null_mut(), null_mut());
                    CloseHandle(token);
                }
                if SetSuspendState((what == System::Hibernate) as _, 0, 0) == 0 {
                    return Err("Windows would not sleep; it may be turned off on this PC".into());
                }
            }
        }
    }
    Ok(())
}

/// Take on changed system settings such as PATH, so programs we start see them too.
pub fn refresh_environment() {
    unsafe {
        let (mut token, mut block) = (null_mut(), null_mut());
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY | TOKEN_DUPLICATE,
            &mut token,
        ) == 0
        {
            return;
        }
        if CreateEnvironmentBlock(&mut block, token, 0) != 0 {
            let mut p = block as *const u16;
            while *p != 0 {
                let len = (0..).take_while(|i| *p.add(*i) != 0).count();
                let line = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                // Names such as `=C:` are private to the command prompt.
                if let Some((k, v)) = line.split_once('=').filter(|(k, _)| !k.is_empty()) {
                    std::env::set_var(k, v)
                }
                p = p.add(len + 1);
            }
            DestroyEnvironmentBlock(block);
        }
        CloseHandle(token);
    }
}

/// Busy percentage since the last call.
pub fn cpu(last: &mut (u64, u64)) -> u64 {
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    unsafe {
        let (mut i, mut k, mut u) = std::mem::zeroed();
        GetSystemTimes(&mut i, &mut k, &mut u);
        let (idle, total) = (n(i), n(k) + n(u)); // kernel time includes idle time
        let (di, dt) = (idle.saturating_sub(last.0), total.saturating_sub(last.1));
        *last = (idle, total);
        (di * 100)
            .checked_div(dt)
            .map_or(0, |idle| 100 - idle.min(100))
    }
}
pub fn fact(name: &str, cpu: Option<u64>) -> Option<String> {
    unsafe {
        match name {
            "cpu" => Some(cpu.map_or("-".into(), |c| format!("{c}%"))),
            "mem" => {
                let mut m: MEMORYSTATUSEX = std::mem::zeroed();
                m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
                GlobalMemoryStatusEx(&mut m);
                Some(format!("{}%", m.dwMemoryLoad))
            }
            "battery" => {
                let mut p: SYSTEM_POWER_STATUS = std::mem::zeroed();
                GetSystemPowerStatus(&mut p);
                Some(if p.BatteryLifePercent > 100 {
                    "-".into()
                } else {
                    format!("{}%", p.BatteryLifePercent)
                })
            }
            "host" => std::env::var("COMPUTERNAME").ok(),
            "user" => std::env::var("USERNAME").ok(),
            "ip" => Some(cached_ip()),
            _ => disk_space(name),
        }
    }
}

/// The names in a folder. Those of folders end in a backslash.
pub fn list_folder(folder: &str) -> Vec<String> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .take(5000)
        .filter_map(|e| {
            let mut name = e.file_name().into_string().ok()?;
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                name.push('\\')
            }
            Some(name)
        })
        .collect()
}

/// Start Menu shortcuts containing `text`: (label, path).
pub fn start_menu(text: &str) -> Vec<(String, String)> {
    fn walk(dir: &Path, depth: u32, needle: &str, out: &mut Vec<(String, String)>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if depth < 6 {
                    walk(&p, depth + 1, needle, out)
                }
            } else if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
                    && stem.to_lowercase().contains(needle)
                {
                    out.push((stem.to_owned(), p.to_string_lossy().into_owned()));
                }
            }
        }
    }
    let mut out = Vec::new();
    for root in ["APPDATA", "ProgramData"]
        .iter()
        .filter_map(std::env::var_os)
    {
        walk(
            &Path::new(&root).join(r"Microsoft\Windows\Start Menu\Programs"),
            0,
            &text.trim().to_lowercase(),
            &mut out,
        );
    }
    out.sort_by_key(|x| x.0.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_goes_away_with_the_network() {
        assert_eq!(cached_ip(), "-");
        remember_ip(Some("192.168.1.4".into()));
        assert_eq!(cached_ip(), "192.168.1.4");
        remember_ip(None);
        assert_eq!(cached_ip(), "-");
    }
}
