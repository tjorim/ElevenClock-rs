//! Blocking development probe; run only inside an isolated helper, never in a
//! window callback. This inventory makes no clock-only claim.
use crate::bindings::*;
use clock_core::*;
use std::{mem::size_of, time::Instant};
use windows_core::{BOOL, PCWSTR, PWSTR, w};

#[derive(Debug)]
pub struct NativeChild {
    pub class: String,
    /// `None` both when the query failed and when the window has no area.
    pub rect: Option<PhysicalRect>,
    /// `GetWindowRect` succeeded. A measured zero-area window has no hit target,
    /// so only an unmeasured child leaves the exclusion inventory incomplete.
    pub measured: bool,
    pub visible: bool,
}

#[derive(Debug)]
pub struct TaskbarObservation {
    pub snapshot: TaskbarSnapshot,
    /// The helper-local window handle. Only the UI thread's native layer keeps it,
    /// and only after revalidating class and owning process.
    pub hwnd: usize,
    pub shell_pid: u32,
    pub shell_started: u64,
    pub native_children: Vec<NativeChild>,
    pub native_inventory_incomplete: bool,
    pub uia: crate::taskbar::uia::Inventory,
    pub elapsed_micros: u128,
}

pub fn physical_rect(rect: RECT) -> Option<PhysicalRect> {
    PhysicalRect::new(
        rect.left,
        rect.top,
        rect.right.checked_sub(rect.left)?,
        rect.bottom.checked_sub(rect.top)?,
    )
    .ok()
}

fn class(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: buffer is writable for its advertised capacity.
    let count = unsafe { GetClassNameW(hwnd, PWSTR(buffer.as_mut_ptr()), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..count.max(0) as usize])
}

fn bounds(hwnd: HWND) -> Option<PhysicalRect> {
    measure(hwnd)?
}

/// `None` if the query failed; `Some(None)` for a measured zero-area window.
fn measure(hwnd: HWND) -> Option<Option<PhysicalRect>> {
    let mut rect = RECT::default();
    // SAFETY: rect lives throughout the call; stale handles fail closed.
    if !unsafe { GetWindowRect(hwnd, &mut rect) }.as_bool() {
        return None;
    }
    if rect.right == rect.left || rect.bottom == rect.top {
        return Some(None);
    }
    physical_rect(rect).map(Some)
}

/// Calls `found` for the top-level windows of a class. One that closes or moves during
/// the search can be reported twice.
fn windows_of_class(name: PCWSTR, mut found: impl FnMut(HWND)) -> windows_core::Result<()> {
    let mut after = None;
    let mut count = 0;
    loop {
        // SAFETY: read-only lookups on potentially stale windows.
        if let Some(hwnd) = unsafe { FindWindowExW(None, after, name, None) }.valid() {
            if count == 128 {
                return Err(windows_core::Error::new(
                    windows_core::HRESULT(0x80004005u32 as i32),
                    "Native taskbar enumeration limit reached",
                ));
            }
            count += 1;
            found(hwnd);
            after = Some(hwnd);
        } else if after.is_none_or(|hwnd| unsafe { IsWindow(Some(hwnd)) }.as_bool()) {
            return Ok(());
        } else {
            // The search also ends when the window it continues from has closed, and
            // the windows below that one would be missed.
            after = None;
        }
    }
}

/// Cheap top-level window inventory; no child enumeration or UI Automation.
/// Only the taskbars that the process `shell` owns: another program can have a window
/// of the same class. The app and its helper both count with this function, because
/// the app starts discovery again for as long as the two differ.
pub(crate) fn taskbar_handles(shell: Option<u32>) -> windows_core::Result<Vec<HWND>> {
    let mut handles = Vec::<HWND>::new();
    // Not EnumWindows: it can omit the taskbars of Windows 11, and asking every window
    // of every program for its class was most of the work of a clock at rest.
    for name in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        windows_of_class(name, |hwnd| {
            if !handles.contains(&hwnd) {
                handles.push(hwnd);
            }
        })?;
    }
    handles.retain(|hwnd| {
        let mut pid = 0;
        // SAFETY: read-only query on a potentially stale window.
        unsafe { GetWindowThreadProcessId(*hwnd, Some(&mut pid)) };
        shell == Some(pid)
    });
    // HWNDs are internal only; ordinal IDs remain generation-scoped. Changes
    // in unrelated window z-order must not invalidate an otherwise stable set.
    handles.sort_by_key(|hwnd| *hwnd as usize);
    Ok(handles)
}

unsafe extern "system" fn children(hwnd: HWND, param: LPARAM) -> BOOL {
    // SAFETY: EnumChildWindows synchronously invokes us with this live Vec.
    let records = unsafe { &mut *(param as *mut Vec<NativeChild>) };
    // Bound the inventory; saturation means exclusions cannot be proven.
    if records.len() >= 2048 {
        return BOOL(0);
    }
    let measured = measure(hwnd);
    records.push(NativeChild {
        class: class(hwnd),
        rect: measured.flatten(),
        measured: measured.is_some(),
        // SAFETY: IsWindowVisible accepts a potentially stale window handle.
        visible: unsafe { IsWindowVisible(hwnd) }.as_bool(),
    });
    BOOL(1)
}

pub(crate) fn shell_identity(hwnd: HWND) -> windows_core::Result<(u32, u64)> {
    let mut pid = 0;
    // SAFETY: output pointers are live; owned process handle is always closed.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION as u32, false, pid).ok()?;
        let (mut created, mut exited, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let result = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
        let closed = CloseHandle(process);
        result.ok()?;
        closed.ok()?;
        Ok((
            pid,
            (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime),
        ))
    }
}

type NativeEpoch = (
    HWND,
    (u32, u64),
    Option<PhysicalRect>,
    PhysicalRect,
    u32,
    bool,
);

fn native_epoch(hwnd: HWND) -> windows_core::Result<NativeEpoch> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: read-only queries on this helper thread with a live output buffer.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL as u32);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(windows_core::Error::from_thread());
        }
        let monitor_rect =
            physical_rect(info.rcMonitor).ok_or_else(windows_core::Error::from_thread)?;
        Ok((
            hwnd,
            shell_identity(hwnd)?,
            bounds(hwnd),
            monitor_rect,
            GetDpiForWindow(hwnd),
            IsWindowVisible(hwnd).as_bool(),
        ))
    }
}

/// Exact build and update revision, without relying on version virtualization.
pub fn os_build() -> windows_core::Result<(String, u32)> {
    let mut buffer = [0u16; 64];
    let mut bytes = size_of::<[u16; 64]>() as u32;
    let mut revision = 0u32;
    let mut revision_bytes = size_of::<u32>() as u32;
    // SAFETY: fixed buffers and matching byte lengths; reads only, no registry edits.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ as u32,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()?;
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("UBR"),
            RRF_RT_REG_DWORD as u32,
            None,
            Some((&mut revision as *mut u32).cast()),
            Some(&mut revision_bytes),
        )
        .ok()?;
    }
    let end = buffer.iter().position(|v| *v == 0).unwrap_or(buffer.len());
    Ok((String::from_utf16_lossy(&buffer[..end]), revision))
}

/// Identity of the process that owns the primary taskbar, if one exists.
pub fn current_shell() -> Option<(u32, u64)> {
    // SAFETY: class-name lookup of a top-level window; failure means no shell.
    let hwnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.valid()?;
    shell_identity(hwnd).ok()
}

/// Returns value records only. Any shell replacement during a taskbar probe
/// invalidates the complete result. IDs are local ordinals, never HWND values.
pub fn collect(generation: ShellGeneration) -> windows_core::Result<Vec<TaskbarObservation>> {
    collect_with(generation, true, &mut || {})
}

/// `uia_starting` is called once, before the first UI Automation call.
/// `with_uia = false` skips the blocking UI Automation inventory entirely and
/// gives native queries only (the fixture and native-only helper mode).
pub fn collect_with(
    generation: ShellGeneration,
    with_uia: bool,
    uia_starting: &mut dyn FnMut(),
) -> windows_core::Result<Vec<TaskbarObservation>> {
    let handles = taskbar_handles(current_shell().map(|s| s.0))?;
    let initial: Vec<_> = handles
        .iter()
        .map(|hwnd| native_epoch(*hwnd))
        .collect::<windows_core::Result<_>>()?;
    let mut observations = Vec::new();
    let mut monitors = Vec::new();
    for (index, hwnd) in handles.into_iter().enumerate() {
        let started = Instant::now();
        let identity = shell_identity(hwnd)?;
        let taskbar_rect = bounds(hwnd).ok_or_else(windows_core::Error::from_thread)?;
        // SAFETY: monitor handle used only on this thread; info has the correct size.
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL as u32) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return Err(windows_core::Error::from_thread());
        }
        let monitor_rect =
            physical_rect(info.rcMonitor).ok_or_else(windows_core::Error::from_thread)?;
        let monitor_index = if let Some(i) = monitors.iter().position(|m| *m == monitor) {
            i
        } else {
            monitors.push(monitor);
            monitors.len() - 1
        };
        let mut native_children = Vec::<NativeChild>::new();
        // SAFETY: callback borrows the vector synchronously. No HWND is published.
        unsafe {
            let _ = EnumChildWindows(
                Some(hwnd),
                Some(children),
                (&mut native_children as *mut Vec<NativeChild>) as isize,
            );
        }
        let uia = if with_uia {
            if index == 0 {
                uia_starting();
            }
            crate::taskbar::uia::inventory(hwnd)
        } else {
            crate::taskbar::uia::Inventory::default()
        };
        if shell_identity(hwnd)? != identity || bounds(hwnd) != Some(taskbar_rect) {
            return Err(windows_core::Error::new(
                windows_core::HRESULT(0x80004005u32 as i32),
                "Shell identity or taskbar geometry changed during discovery",
            ));
        }
        observations.push(TaskbarObservation {
            hwnd: hwnd as usize,
            snapshot: TaskbarSnapshot {
                key: TaskbarKey {
                    generation,
                    id: TaskbarId(index as u64 + 1),
                },
                taskbar_rect,
                clock_rect: None,
                show_desktop: None,
                monitor: MonitorId(monitor_index as u64 + 1),
                monitor_rect,
                // SAFETY: read-only query; zero remains observable, never guessed.
                dpi: unsafe { GetDpiForWindow(hwnd) },
                primary: info.dwFlags & 1 != 0,
                visibility: if unsafe { IsWindowVisible(hwnd) }.as_bool() {
                    TaskbarVisibility::Visible
                } else {
                    TaskbarVisibility::Hidden
                },
                strategy: DiscoveryStrategy::NativeChildren,
            },
            shell_pid: identity.0,
            shell_started: identity.1,
            native_children,
            native_inventory_incomplete: false,
            uia,
            elapsed_micros: started.elapsed().as_micros(),
        });
    }
    for observation in &mut observations {
        observation.native_inventory_incomplete = observation.native_children.len() >= 2048
            || observation.native_children.iter().any(|c| !c.measured);
    }
    let final_handles = taskbar_handles(current_shell().map(|s| s.0))?;
    let final_state: Vec<_> = final_handles
        .iter()
        .map(|hwnd| native_epoch(*hwnd))
        .collect::<windows_core::Result<_>>()?;
    if initial != final_state {
        return Err(windows_core::Error::new(
            windows_core::HRESULT(0x80004005u32 as i32),
            "Taskbar set or shell identity changed during discovery",
        ));
    }
    Ok(observations)
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "system" fn procedure(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // SAFETY: forwards the call's own arguments.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }

    /// A hidden window that the calling test destroys on its own thread.
    fn window(name: PCWSTR) -> HWND {
        // SAFETY: the class and the window live in this process. Registering the class
        // again fails without effect.
        let window = unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(None),
                lpszClassName: name,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_TOOLWINDOW as u32,
                name,
                w!(""),
                WS_POPUP,
                0,
                0,
                100,
                48,
                None,
                None,
                Some(GetModuleHandleW(None)),
                None,
            )
        };
        assert!(!window.is_invalid());
        window
    }

    fn destroy(window: HWND) {
        // SAFETY: created by `window` on this thread.
        unsafe { DestroyWindow(window) }.unwrap();
    }

    #[test]
    fn a_window_that_closes_during_the_search_does_not_hide_the_others() {
        let name = w!("ElevenClockRustTestClosing");
        for closing in 0..4 {
            let mut windows: Vec<_> = (0..4).map(|_| window(name)).collect();
            let mut found = Vec::new();
            windows_of_class(name, |hwnd| {
                if found.len() == closing {
                    destroy(hwnd);
                    windows.retain(|w| *w != hwnd);
                }
                if !found.contains(&hwnd) {
                    found.push(hwnd);
                }
            })
            .unwrap();
            assert_eq!(found.len(), 4);
            assert!(windows.iter().all(|w| found.contains(w)));
            windows.into_iter().for_each(destroy);
        }
    }

    #[test]
    fn a_search_that_never_settles_fails() {
        let name = w!("ElevenClockRustTestRestless");
        let mut last = window(name);
        let mut count = 0;
        let result = windows_of_class(name, |hwnd| {
            destroy(hwnd);
            last = window(name);
            count += 1;
        });
        destroy(last);
        assert!(result.is_err());
        assert_eq!(count, 128);
        // No window of the class is an answer, not a failure.
        assert!(windows_of_class(name, |_| panic!("no window is left")).is_ok());
    }

    /// This test process plays the other program: its window has a taskbar's class,
    /// but the shell does not own it.
    #[test]
    fn a_taskbar_of_another_program_is_not_the_shells() {
        let window = window(w!("Shell_SecondaryTrayWnd"));
        let ours = taskbar_handles(Some(std::process::id()));
        let shells = taskbar_handles(current_shell().map(|s| s.0));
        let without_shell = taskbar_handles(None);
        let reported = collect_with(ShellGeneration(1), false, &mut || {});
        destroy(window);

        assert_eq!(ours.unwrap(), [window]);
        assert!(!shells.unwrap().contains(&window));
        assert!(without_shell.unwrap().is_empty());
        let reported = reported.unwrap();
        assert!(reported.iter().all(|o| o.hwnd != window as usize));
    }
}
