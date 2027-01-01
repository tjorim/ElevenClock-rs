use clock_core::datetime::{in_zone, Civil};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use time::OffsetDateTime;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*,
        SystemInformation::GetSystemTime, Time::SystemTimeToTzSpecificLocalTime,
    },
    UI::{
        Controls::Dialogs::*,
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        Shell::{DragQueryFileW, HDROP},
        WindowsAndMessaging::*,
    },
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn unwide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}
thread_local! {
    /// The scaling that the bar's font and sizes are made for: that of the screen it is on.
    pub static SCALE: Cell<u32> = Cell::new(unsafe { GetDpiForSystem() }.max(96));
}
/// Scale a 96-dpi length to the screen that the bar is on.
pub fn px(n: i32) -> i32 {
    n * SCALE.get() as i32 / 96
}
/// The scaling of the monitor nearest to a point.
pub fn dpi_at(p: POINT) -> u32 {
    let (mut x, mut y) = (96, 96);
    // It leaves both as they are if it fails.
    unsafe {
        GetDpiForMonitor(
            MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST),
            MDT_EFFECTIVE_DPI,
            &mut x,
            &mut y,
        );
    }
    x.max(96)
}
pub fn down(key: u16) -> bool {
    unsafe { GetKeyState(key as i32) < 0 }
}

pub fn text(h: HWND) -> String {
    String::from_utf16_lossy(&units(h))
}
/// The text as Windows has it.
pub fn units(h: HWND) -> Vec<u16> {
    unsafe {
        let mut b = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
        b.truncate(n as usize);
        b
    }
}
pub fn set_text(h: HWND, s: &str) {
    unsafe {
        SetWindowTextW(h, wide(s).as_ptr());
    }
}
pub fn send(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(h, msg, w, l) }
}

pub fn complain(owner: HWND, s: &str) {
    unsafe {
        MessageBoxW(
            owner,
            wide(s).as_ptr(),
            wide(super::name()).as_ptr(),
            MB_OK | MB_ICONWARNING,
        );
    }
}
pub fn confirm(owner: HWND, s: &str) -> bool {
    unsafe {
        MessageBoxW(
            owner,
            wide(s).as_ptr(),
            wide(super::name()).as_ptr(),
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES
    }
}

pub fn font(name: &str, points: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -(points * SCALE.get() as i32 / 72),
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            OUT_DEFAULT_PRECIS as _,
            CLIP_DEFAULT_PRECIS as _,
            CLEARTYPE_QUALITY as _,
            0,
            wide(name).as_ptr(),
        )
    }
}

/// A copy of a font without the colored edges that only suit a background we know.
pub fn plain(font: HFONT) -> HFONT {
    unsafe {
        let mut f: LOGFONTW = std::mem::zeroed();
        GetObjectW(font, size_of::<LOGFONTW>() as i32, (&raw mut f).cast());
        f.lfQuality = ANTIALIASED_QUALITY as _;
        CreateFontIndirectW(&f)
    }
}

pub fn register(class: &str, proc: WNDPROC, icon: HICON, background: HBRUSH) {
    unsafe {
        let name = wide(class);
        let c = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(null()),
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: background,
            lpszMenuName: null(),
            lpszClassName: name.as_ptr(),
        };
        RegisterClassW(&c);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn create(
    ex: u32,
    class: &str,
    title: &str,
    style: u32,
    r: [i32; 4],
    parent: HWND,
    id: usize,
) -> HWND {
    unsafe {
        CreateWindowExW(
            ex,
            wide(class).as_ptr(),
            wide(title).as_ptr(),
            style,
            r[0],
            r[1],
            r[2],
            r[3],
            parent,
            id as HMENU,
            GetModuleHandleW(null()),
            null(),
        )
    }
}

/// Work area of the monitor nearest to a point.
pub fn work_area(p: POINT) -> RECT {
    unsafe {
        let mut m: MONITORINFO = std::mem::zeroed();
        m.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut m);
        m.rcWork
    }
}
pub fn cursor() -> POINT {
    let mut p = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut p);
    }
    p
}
/// The whole monitor, taskbar included.
pub fn monitor(p: POINT) -> RECT {
    unsafe {
        let mut m: MONITORINFO = std::mem::zeroed();
        m.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut m);
        m.rcMonitor
    }
}
/// Where `r` can go now, or None if no screen shows any of it.
pub fn still_there(r: [i32; 4]) -> Option<[i32; 4]> {
    let all = RECT {
        left: r[0],
        top: r[1],
        right: r[0].saturating_add(r[2]),
        bottom: r[1].saturating_add(r[3]),
    };
    if unsafe { MonitorFromRect(&all, MONITOR_DEFAULTTONULL) }.is_null() {
        return None;
    }
    let a = work_area(POINT {
        x: r[0].saturating_add(r[2] / 2),
        y: r[1].saturating_add(r[3] / 2),
    });
    Some(crate::place::within(r, [a.left, a.top, a.right, a.bottom]))
}
/// Position for a window of this 96-dpi size, centred where the mouse is but not under the bar.
pub fn centred(w: i32, h: i32) -> [i32; 4] {
    let dpi = dpi_at(cursor()) as i32;
    let (w, h, gap) = (w * dpi / 96, h * dpi / 96, 8 * dpi / 96);
    let a = work_area(cursor());
    let (x, y) = (
        (a.left + a.right - w) / 2,
        ((a.top + a.bottom - h) / 2).max(a.top),
    );
    let mut bar = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let shown = unsafe {
        IsWindowVisible(super::BAR.get()) != 0 && GetWindowRect(super::BAR.get(), &mut bar) != 0
    };
    let beside = bar.right <= x || bar.left >= x + w;
    let y = if shown && !beside {
        crate::place::clear_of(y, h, (bar.top, bar.bottom), (a.top, a.bottom), gap)
    } else {
        y
    };
    [x, y, w, h]
}

pub fn now() -> OffsetDateTime {
    let civil = |t: SYSTEMTIME| Civil {
        year: i32::from(t.wYear),
        month: u32::from(t.wMonth),
        day: u32::from(t.wDay),
        hour: u32::from(t.wHour),
        minute: u32::from(t.wMinute),
        second: u32::from(t.wSecond),
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: Windows fills live structures. A null zone selects the current Windows zone.
    // Resolve local time for the same reading so a DST or date boundary cannot split the sample.
    let converted = unsafe {
        GetSystemTime(&mut utc);
        SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) != 0
    };
    let at = civil(utc).as_utc().unwrap_or_else(OffsetDateTime::now_utc);
    if converted {
        in_zone(at, civil(local)).unwrap_or(at)
    } else {
        at
    }
}

pub fn clipboard() -> String {
    with_clipboard(unwide).unwrap_or_default()
}
/// A mark of the text, made without copying it. None if the clipboard is busy.
pub fn clipboard_mark() -> Option<crate::idle::Mark> {
    with_clipboard(crate::idle::mark)
}
/// Lend the clipboard text, which may go on after a closing zero. The default if there is none, and None if it is busy.
fn with_clipboard<R: Default>(f: impl FnOnce(&[u16]) -> R) -> Option<R> {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        let mut out = R::default();
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                out = f(std::slice::from_raw_parts(p, GlobalSize(h) / 2));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        Some(out)
    }
}
/// Files that were copied, as in Explorer.
pub fn clipboard_files() -> Vec<String> {
    const CF_HDROP: u32 = 15;
    let mut out = Vec::new();
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return out;
        }
        let h = GetClipboardData(CF_HDROP) as HDROP;
        if !h.is_null() {
            for i in 0..DragQueryFileW(h, u32::MAX, null_mut(), 0) {
                let mut b = vec![0u16; DragQueryFileW(h, i, null_mut(), 0) as usize + 1];
                if DragQueryFileW(h, i, b.as_mut_ptr(), b.len() as u32) > 0 {
                    out.push(unwide(&b))
                }
            }
        }
        CloseClipboard();
    }
    out
}
/// The text on the clipboard, or else the files on it.
pub fn clipboard_or_files() -> String {
    let text = clipboard();
    if text.is_empty() {
        crate::engine::file_list(&clipboard_files())
    } else {
        text
    }
}
// A window handle is only passed on to Windows, never dereferenced here.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn set_clipboard(owner: HWND, s: &str) -> bool {
    let w = wide(s);
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        let p = if h.is_null() {
            null_mut()
        } else {
            GlobalLock(h) as *mut u16
        };
        let mut ok = false;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
            GlobalUnlock(h);
            ok = !SetClipboardData(13, h).is_null();
        }
        CloseClipboard();
        ok
    }
}

/// `filter` is `Label|*.ext|Label|*.ext`.
pub fn pick_file(
    owner: HWND,
    filter: &str,
    start: Option<&Path>,
    save_as: Option<&str>,
) -> Option<PathBuf> {
    pick(owner, filter, start, save_as, None)
}
/// Pick a new file or one that exists, which will not be replaced.
pub fn pick_place(owner: HWND, filter: &str, name: &str, title: &str) -> Option<PathBuf> {
    pick(owner, filter, None, Some(name), Some(title))
}
fn pick(
    owner: HWND,
    filter: &str,
    start: Option<&Path>,
    save_as: Option<&str>,
    title: Option<&str>,
) -> Option<PathBuf> {
    unsafe {
        let mut buf = [0u16; 4096];
        if let Some(n) = save_as {
            let w = wide(n);
            buf[..w.len()].copy_from_slice(&w)
        }
        let filter: Vec<u16> = filter
            .encode_utf16()
            .map(|c| if c == b'|' as u16 { 0 } else { c })
            .chain([0, 0])
            .collect();
        let dir = start.map(|p| wide(&p.to_string_lossy()));
        let ext = wide(save_as.and_then(|n| n.rsplit_once('.')).map_or("", |n| n.1));
        let title = title.map(wide);
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = buf.as_mut_ptr();
        o.nMaxFile = buf.len() as u32;
        o.lpstrInitialDir = dir.as_ref().map_or(null(), |d| d.as_ptr());
        o.Flags = OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
        let ok = if save_as.is_some() {
            o.lpstrDefExt = ext.as_ptr();
            o.Flags |= OFN_PATHMUSTEXIST;
            match &title {
                Some(t) => o.lpstrTitle = t.as_ptr(),
                None => o.Flags |= OFN_OVERWRITEPROMPT,
            }
            GetSaveFileNameW(&mut o)
        } else {
            o.Flags |= OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut o)
        };
        (ok != 0).then(|| PathBuf::from(unwide(&buf)))
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned))
        .unwrap_or_default()
}
