use std::{io, path::{Path, PathBuf}, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*,
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, SystemInformation::GetLocalTime},
    UI::{Controls::Dialogs::*, HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
pub fn unwide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}
/// Scale a 96-dpi length to this screen.
pub fn px(n: i32) -> i32 { n * unsafe { GetDpiForSystem() } as i32 / 96 }
pub fn down(key: u16) -> bool { unsafe { GetKeyState(key as i32) < 0 } }

pub fn text(h: HWND) -> String {
    unsafe {
        let mut b = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
        String::from_utf16_lossy(&b[..n as usize])
    }
}
pub fn set_text(h: HWND, s: &str) { unsafe { SetWindowTextW(h, wide(s).as_ptr()); } }
pub fn send(h: HWND, msg: u32, w: usize, l: isize) -> isize { unsafe { SendMessageW(h, msg, w, l) } }

pub fn complain(owner: HWND, s: &str) {
    unsafe { MessageBoxW(owner, wide(s).as_ptr(), wide(super::name()).as_ptr(), MB_OK | MB_ICONWARNING); }
}
pub fn confirm(owner: HWND, s: &str) -> bool {
    unsafe { MessageBoxW(owner, wide(s).as_ptr(), wide(super::name()).as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES }
}

pub fn font(name: &str, points: i32) -> HFONT {
    unsafe {
        CreateFontW(-(points * GetDpiForSystem() as i32 / 72), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as _,
            OUT_DEFAULT_PRECIS as _, CLIP_DEFAULT_PRECIS as _, CLEARTYPE_QUALITY as _, 0, wide(name).as_ptr())
    }
}

pub fn register(class: &str, proc: WNDPROC, icon: HICON, background: HBRUSH) {
    unsafe {
        let name = wide(class);
        let c = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW, lpfnWndProc: proc, cbClsExtra: 0, cbWndExtra: 0,
            hInstance: GetModuleHandleW(null()), hIcon: icon, hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: background, lpszMenuName: null(), lpszClassName: name.as_ptr(),
        };
        RegisterClassW(&c);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn create(ex: u32, class: &str, title: &str, style: u32, r: [i32; 4], parent: HWND, id: usize) -> HWND {
    unsafe {
        CreateWindowExW(ex, wide(class).as_ptr(), wide(title).as_ptr(), style, r[0], r[1], r[2], r[3], parent,
            id as HMENU, GetModuleHandleW(null()), null())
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
    unsafe { GetCursorPos(&mut p); }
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
/// Position for a window of this size, centred where the mouse is but not under the bar.
pub fn centred(w: i32, h: i32) -> [i32; 4] {
    let a = work_area(cursor());
    let (x, y) = ((a.left + a.right - w) / 2, ((a.top + a.bottom - h) / 2).max(a.top));
    let mut bar = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let shown = unsafe { IsWindowVisible(super::BAR.get()) != 0 && GetWindowRect(super::BAR.get(), &mut bar) != 0 };
    let beside = bar.right <= x || bar.left >= x + w;
    let y = if shown && !beside { crate::place::clear_of(y, h, (bar.top, bar.bottom), (a.top, a.bottom), px(8)) } else { y };
    [x, y, w, h]
}

pub fn now() -> crate::idle::Now {
    unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        crate::idle::Now { year: t.wYear as i32, month: t.wMonth as u32, day: t.wDay as u32, hour: t.wHour as u32, minute: t.wMinute as u32, second: t.wSecond as u32 }
    }
}

pub fn clipboard() -> String {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        let mut out = String::new();
        if OpenClipboard(null_mut()) == 0 { return out }
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                out = unwide(std::slice::from_raw_parts(p, GlobalSize(h) / 2));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}
pub fn set_clipboard(owner: HWND, s: &str) -> bool {
    let w = wide(s);
    unsafe {
        if OpenClipboard(owner) == 0 { return false }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        let p = if h.is_null() { null_mut() } else { GlobalLock(h) as *mut u16 };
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
pub fn pick_file(owner: HWND, filter: &str, start: Option<&Path>, save_as: Option<&str>) -> Option<PathBuf> {
    unsafe {
        let mut buf = [0u16; 4096];
        if let Some(n) = save_as { let w = wide(n); buf[..w.len()].copy_from_slice(&w) }
        let filter: Vec<u16> = filter.encode_utf16().map(|c| if c == b'|' as u16 { 0 } else { c }).chain([0, 0]).collect();
        let dir = start.map(|p| wide(&p.to_string_lossy()));
        let ext = wide("qrs");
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
            o.Flags |= OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST;
            GetSaveFileNameW(&mut o)
        } else {
            o.Flags |= OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut o)
        };
        (ok != 0).then(|| PathBuf::from(unwide(&buf)))
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned)).unwrap_or_default()
}
/// Beside the program if `blurt.ini` is there (portable), otherwise in the user's profile.
pub fn data_dir() -> PathBuf {
    let here = exe_dir();
    if here.join("blurt.ini").exists() { return here }
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or(here).join("Blurt")
}
/// None if the file does not exist. Other errors matter: we must not overwrite a file we failed to read.
pub fn read(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(crate::words::decode(&b))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
/// Write beside the file, then swap it in, so a crash cannot leave half a file.
pub fn write(path: &Path, s: &str) -> io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(s.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}
