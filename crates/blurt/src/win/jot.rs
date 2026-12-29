//! The scratch pad, and a read-only sibling that shows help.
use super::{icon, util::*};
use std::{cell::{Cell, RefCell}, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};
use windows_sys::Win32::{System::Ole::RevokeDragDrop, UI::Controls::*};

thread_local! {
    static WIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static PAD: Cell<HWND> = const { Cell::new(null_mut()) };
    static FIND: Cell<HWND> = const { Cell::new(null_mut()) };
    /// The window to return to.
    static BEFORE: Cell<HWND> = const { Cell::new(null_mut()) };
    static OLD: Cell<WNDPROC> = const { Cell::new(None) };
    static OPENED_AS: RefCell<String> = const { RefCell::new(String::new()) };
    static SAVED: RefCell<String> = const { RefCell::new(String::new()) };
}
const FIND_ID: usize = 10;
const UNDO_ID: usize = 11;

fn path() -> std::path::PathBuf { data_dir().join("jot.txt") }

pub fn show() {
    unsafe {
        let front = GetForegroundWindow();
        if front != WIN.get() { BEFORE.set(if front == super::BAR.get() { super::BEFORE.get() } else { front }) }
        if !WIN.get().is_null() {
            ShowWindow(WIN.get(), SW_RESTORE);
            SetForegroundWindow(WIN.get());
            return;
        }
        let content = match read(&path()) {
            Ok(t) => t.unwrap_or_default(),
            Err(e) => return complain(null_mut(), &format!("Could not read your notes, so Jot will not open.\n{e}")),
        };
        register("BlurtJot", Some(proc), icon(), (COLOR_BTNFACE + 1) as HBRUSH);
        let h = create(0, "BlurtJot", "Jot", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, centred(px(560), px(440)), null_mut(), 0);
        let f = font("Segoe UI", 10);
        let find = create(WS_EX_CLIENTEDGE, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32, [0; 4], h, FIND_ID);
        send(find, EM_SETCUEBANNER, 1, wide("Find in notes").as_ptr() as isize);
        let undo = create(0, "BUTTON", "Undo changes", WS_CHILD | WS_VISIBLE | WS_TABSTOP, [0; 4], h, UNDO_ID);
        let pad = create(0, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32, [0; 4], h, 12);
        send(pad, EM_SETLIMITTEXT, 0, 0);
        for c in [find, undo, pad] { send(c, WM_SETFONT, f as usize, 1); }
        let content = content.replace("\r\n", "\n").replace('\n', "\r\n");
        set_text(pad, &content);
        OPENED_AS.set(content.clone());
        SAVED.set(content);
        WIN.set(h);
        PAD.set(pad);
        FIND.set(find);
        for c in [find, pad] {
            let old = SetWindowLongPtrW(c, GWLP_WNDPROC, keys as *const () as isize);
            OLD.set(std::mem::transmute::<isize, WNDPROC>(old));
        }
        super::drop::accept(h, true);
        SetTimer(h, 1, 2000, None);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        SetFocus(pad);
        let n = GetWindowTextLengthW(pad) as usize;
        send(pad, EM_SETSEL, n, n as isize);
        send(pad, EM_SCROLLCARET, 0, 0);
    }
}

/// Put dropped text in the open window, at the cursor.
pub fn insert(s: &str) {
    if WIN.get().is_null() { return }
    let s = s.replace("\r\n", "\n").replace('\n', "\r\n");
    send(PAD.get(), EM_REPLACESEL, 1, wide(&s).as_ptr() as isize);
    unsafe { SetForegroundWindow(WIN.get()); SetFocus(PAD.get()); }
}
/// Add text on a line of its own at the end, whether or not the window is open.
pub fn append(s: &str) -> std::io::Result<()> {
    let open = !WIN.get().is_null();
    let old = if open { text(PAD.get()) } else { read(&path())?.unwrap_or_default() };
    let gap = if old.is_empty() || old.ends_with('\n') { "" } else { "\r\n" };
    let new = format!("{gap}{}\r\n", s.trim().replace("\r\n", "\n").replace('\n', "\r\n"));
    if !open { return write(&path(), &(old + &new)) }
    let n = old.encode_utf16().count();
    send(PAD.get(), EM_SETSEL, n, n as isize);
    send(PAD.get(), EM_REPLACESEL, 1, wide(&new).as_ptr() as isize);
    if save() { Ok(()) } else { Err(std::io::Error::other("the notes file could not be written")) }
}

/// Save and close the window. False if the notes could not be saved, and then it stays open.
pub fn shut() -> bool {
    if !save() { return false }
    if !WIN.get().is_null() { unsafe { DestroyWindow(WIN.get()); } }
    true
}

pub fn save() -> bool {
    if WIN.get().is_null() { return true }
    let t = text(PAD.get());
    if SAVED.with_borrow(|s| *s == t) { return true }
    match write(&path(), &t) {
        Ok(()) => { SAVED.set(t); true }
        Err(_) => { set_text(WIN.get(), "Jot - NOT SAVED, will keep trying"); false }
    }
}

/// Search forward from `from` (UTF-16 units), wrapping round.
fn find(from: usize) {
    let lower = |s: String| -> Vec<u16> {
        // One unit in, one unit out, so positions still line up.
        s.encode_utf16().map(|c| char::from_u32(c as u32).and_then(|c| { let mut l = c.to_lowercase(); l.next().filter(|_| l.next().is_none()) }).map_or(c, |l| if l as u32 > 0xFFFF { c } else { l as u32 as u16 })).collect()
    };
    let (hay, needle) = (lower(text(PAD.get())), lower(text(FIND.get())));
    if needle.is_empty() { return }
    let starts: Vec<usize> = hay.windows(needle.len()).enumerate().filter(|(_, w)| *w == needle).map(|(i, _)| i).collect();
    if let Some(i) = starts.iter().find(|i| **i >= from).or(starts.first()) {
        send(PAD.get(), EM_SETSEL, *i, (*i + needle.len()) as isize);
        send(PAD.get(), EM_SCROLLCARET, 0, 0);
    }
}
fn selection() -> (u32, u32) {
    let (mut a, mut b) = (0u32, 0u32);
    send(PAD.get(), EM_GETSEL, &mut a as *mut u32 as usize, &mut b as *mut u32 as isize);
    (a, b)
}

unsafe extern "system" fn keys(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ctrl = down(VK_CONTROL) && !down(VK_MENU);
    if m == WM_KEYDOWN {
        match w as u16 {
            VK_ESCAPE => { PostMessageW(WIN.get(), WM_CLOSE, 0, 0); return 0 }
            VK_F if ctrl => { SetFocus(FIND.get()); send(FIND.get(), EM_SETSEL, 0, -1); return 0 }
            VK_A if ctrl => { send(h, EM_SETSEL, 0, -1); return 0 }
            VK_D if ctrl && h == PAD.get() => {
                let s = wide(&crate::idle::render("{isodate} {time}", &now(), |_| None));
                send(h, EM_REPLACESEL, 1, s.as_ptr() as isize);
                return 0;
            }
            VK_F3 => { find(selection().1 as usize); return 0 }
            VK_RETURN if h == FIND.get() => { find(selection().1 as usize); return 0 }
            VK_TAB if h == FIND.get() => { SetFocus(PAD.get()); return 0 }
            _ => {}
        }
    }
    // The matching character messages, which would otherwise beep.
    if m == WM_CHAR && (matches!(w, 1 | 4 | 6 | 27) || (h == FIND.get() && matches!(w, 9 | 13))) { return 0 }
    CallWindowProcW(OLD.get(), h, m, w, l)
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_SIZE => {
            let (cw, ch, top) = ((l & 0xFFFF) as i32, (l >> 16 & 0xFFFF) as i32, px(34));
            let b = px(110);
            MoveWindow(GetDlgItem(h, FIND_ID as i32), px(5), px(5), cw - b - px(15), px(24), 1);
            MoveWindow(GetDlgItem(h, UNDO_ID as i32), cw - b - px(5), px(5), b, px(24), 1);
            MoveWindow(GetDlgItem(h, 12), 0, top, cw, ch - top, 1);
        }
        WM_SETFOCUS => { SetFocus(PAD.get()); }
        WM_COMMAND if w & 0xFFFF == FIND_ID && (w >> 16) as u32 == EN_CHANGE && !WIN.get().is_null() => find(selection().0 as usize),
        WM_COMMAND if w & 0xFFFF == UNDO_ID => {
            if confirm(h, "Put the notes back as they were when you opened Jot?") {
                set_text(PAD.get(), &OPENED_AS.with_borrow(String::clone));
            }
            SetFocus(PAD.get());
        }
        WM_TIMER => { if save() { set_text(h, "Jot") } }
        WM_CLOSE => {
            if save() || confirm(h, "Your notes could not be saved. Close and lose the changes?") {
                // Otherwise Windows hands the keyboard to our own bar.
                if GetForegroundWindow() == h && IsWindow(BEFORE.get()) != 0 { SetForegroundWindow(BEFORE.get()); }
                DestroyWindow(h);
            }
        }
        WM_DESTROY => { RevokeDragDrop(h); WIN.set(null_mut()) }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

pub fn show_help() {
    unsafe {
        register("BlurtHelp", Some(help_proc), icon(), (COLOR_WINDOW + 1) as HBRUSH);
        let h = create(0, "BlurtHelp", "Blurt help", WS_OVERLAPPEDWINDOW, centred(px(620), px(600)), null_mut(), 0);
        let e = create(0, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_VSCROLL | (ES_MULTILINE | ES_READONLY) as u32, [0; 4], h, 1);
        send(e, WM_SETFONT, font("Consolas", 10) as usize, 1);
        set_text(e, &include_str!("../../HELP.txt").replace("\r\n", "\n").replace('\n', "\r\n"));
        let mut r = std::mem::zeroed();
        GetClientRect(h, &mut r);
        MoveWindow(e, px(8), px(8), r.right - px(8), r.bottom - px(8), 1);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
    }
}
unsafe extern "system" fn help_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_SIZE { MoveWindow(GetDlgItem(h, 1), px(8), px(8), (l & 0xFFFF) as i32 - px(8), (l >> 16 & 0xFFFF) as i32 - px(8), 1); }
    DefWindowProcW(h, m, w, l)
}
