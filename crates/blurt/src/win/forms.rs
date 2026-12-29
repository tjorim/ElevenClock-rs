//! The window that asks for a word's input.
use super::{icon, util::*};
use crate::words::Word;
use std::{cell::RefCell, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*}};

thread_local! {
    static ASKING: RefCell<Option<(Word, bool)>> = const { RefCell::new(None) };
    static DIALOGS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

/// Tab, Enter and Esc handling for our form windows.
pub fn dialog_message(m: &MSG) -> bool {
    DIALOGS.with_borrow(Vec::clone).iter().any(|h| unsafe { IsDialogMessageW(*h, m) != 0 })
}
fn dialog(class: &str, title: &str, proc: WNDPROC, w: i32, h: i32) -> HWND {
    register(class, proc, icon(), (COLOR_BTNFACE + 1) as HBRUSH);
    let hw = create(WS_EX_TOPMOST, class, title, WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN, centred(px(w), px(h)), null_mut(), 0);
    DIALOGS.with_borrow_mut(|d| d.push(hw));
    hw
}
fn forget(h: HWND) { DIALOGS.with_borrow_mut(|d| d.retain(|x| *x != h)) }

pub fn ask(word: Word, admin: bool) {
    let h = dialog("BlurtAsk", word.aliases().next().unwrap_or(super::NAME), Some(ask_proc), 420, 140);
    let f = font("Segoe UI", 10) as usize;
    let label = if word.notes.is_empty() { "Input" } else { &word.notes };
    let e = create(WS_EX_CLIENTEDGE, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32, [14, 36, 380, 26].map(px), h, 50);
    for c in [
        e, create(0, "STATIC", label, WS_CHILD | WS_VISIBLE | 0x80 /* SS_NOPREFIX */, [14, 12, 380, 20].map(px), h, 0),
        create(0, "BUTTON", "Go", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32, [314, 70, 80, 26].map(px), h, IDOK as usize),
    ] { send(c, WM_SETFONT, f, 1); }
    ASKING.set(Some((word, admin)));
    unsafe {
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        SetFocus(e);
    }
}
unsafe extern "system" fn ask_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND if w & 0xFFFF == 1 => {
            let input = text(GetDlgItem(h, 50));
            if input.trim().is_empty() { return 0 }
            let asked = ASKING.take();
            // Run while this window is still in front, so the new program may come forward.
            if let Some((word, admin)) = asked { super::run_word(&word, input.trim(), admin) }
            DestroyWindow(h);
        }
        WM_COMMAND if w & 0xFFFF == 2 => { DestroyWindow(h); }
        WM_DESTROY => forget(h),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
