//! The word editor, the input prompt and the calendar.
use super::{Open, exec, icon, util::*};
use crate::words::{Show, Word};
use std::{cell::{Cell, RefCell}, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::{Controls::*, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*}};

thread_local! {
    static EDITOR: Cell<HWND> = const { Cell::new(null_mut()) };
    /// List rows to library positions.
    static ROWS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// The word being edited; None for a new one.
    static CURRENT: Cell<Option<usize>> = const { Cell::new(None) };
    /// The form as last loaded, to notice unsaved edits.
    static LOADED: RefCell<Word> = RefCell::new(Word::default());
    static ASKING: RefCell<Option<(Word, bool)>> = const { RefCell::new(None) };
    static DIALOGS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

/// Tab, Enter and Esc handling for our form windows.
pub fn dialog_message(m: &MSG) -> bool {
    DIALOGS.with_borrow(Vec::clone).iter().any(|h| unsafe { IsDialogMessageW(*h, m) != 0 })
}
/// `ex` is WS_EX_TOPMOST for small windows that come and go. The editor stays open beside other work, so
/// it must not sit on top of Jot, where it would catch things being dropped.
fn dialog(ex: u32, class: &str, title: &str, proc: WNDPROC, w: i32, h: i32) -> HWND {
    register(class, proc, icon(), (COLOR_BTNFACE + 1) as HBRUSH);
    let hw = create(ex, class, title, WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN, centred(px(w), px(h)), null_mut(), 0);
    DIALOGS.with_borrow_mut(|d| d.push(hw));
    hw
}
fn forget(h: HWND) { DIALOGS.with_borrow_mut(|d| d.retain(|x| *x != h)) }

const LIST: usize = 100;
const NAME: usize = 101;
const TARGET: usize = 102;
const PARAMS: usize = 103;
const DIR: usize = 104;
const NOTES: usize = 105;
const SHOW: usize = 106;
const ADMIN: usize = 107;
const NEW: usize = 110;
const DELETE: usize = 111;
const TEST: usize = 112;
const BROWSE: usize = 113;
const IMPORT: usize = 114;
const EXPORT: usize = 115;
const OPTIONS: usize = 116;
const STARTUP: usize = 117;

fn item(id: usize) -> HWND { unsafe { GetDlgItem(EDITOR.get(), id as i32) } }

/// Open the editor, on a new word if one is given.
pub fn editor(new: Option<Word>) {
    if super::elsewhere(|| new.clone().map_or(Open::Words, Open::NewWord)) { return }
    if EDITOR.get().is_null() { build_editor() }
    unsafe {
        ShowWindow(EDITOR.get(), SW_SHOW);
        SetForegroundWindow(EDITOR.get());
    }
    if let Some(w) = new {
        if may_leave() {
            CURRENT.set(None);
            fill_list();
            // Compare against an empty form, so the suggestion counts as unsaved.
            load(&w);
            LOADED.set(Word::default());
        }
        unsafe { SetFocus(item(NAME)); }
    }
}

fn build_editor() {
    let h = dialog(0, "BlurtWords", "Blurt words", Some(editor_proc), 700, 440);
    EDITOR.set(h);
    let f = font("Segoe UI", 9) as usize;
    let add = |ex: u32, class: &str, title: &str, style: u32, r: [i32; 4], id: usize| {
        let c = create(ex, class, title, WS_CHILD | WS_VISIBLE | style, r.map(px), h, id);
        send(c, WM_SETFONT, f, 1);
        c
    };
    let button = |t: &str, r, id| add(0, "BUTTON", t, WS_TABSTOP, r, id);
    add(WS_EX_CLIENTEDGE, "LISTBOX", "", WS_TABSTOP | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32, [12, 12, 190, 316], LIST);
    for (i, (label, id)) in [("&Name (commas for aliases)", NAME), ("&Opens (file, folder, address or @macro@)", TARGET),
        ("&Parameters ($W$ and $I$ ask for input)", PARAMS), ("&Start in folder", DIR), ("N&otes (shown when asking for input)", NOTES)].into_iter().enumerate() {
        let y = 10 + i as i32 * 50;
        add(0, "STATIC", label, 0, [216, y, 300, 18], 0);
        let w = if id == TARGET { 380 } else { 462 };
        let e = add(WS_EX_CLIENTEDGE, "EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32, [216, y + 18, w, 24], id);
        send(e, EM_SETLIMITTEXT, 8000, 0);
    }
    button("&Browse...", [602, 78, 76, 24], BROWSE);
    add(0, "STATIC", "&Window", 0, [216, 267, 52, 18], 0);
    let c = add(0, "COMBOBOX", "", WS_TABSTOP | CBS_DROPDOWNLIST as u32, [270, 263, 110, 120], SHOW);
    for s in ["Normal", "Minimized", "Maximized"] { send(c, CB_ADDSTRING, 0, wide(s).as_ptr() as isize); }
    add(0, "BUTTON", "Run as &administrator", WS_TABSTOP | BS_AUTOCHECKBOX as u32, [400, 264, 200, 22], ADMIN);
    add(0, "BUTTON", "Sa&ve", WS_TABSTOP | BS_DEFPUSHBUTTON as u32, [216, 300, 100, 28], IDOK as usize);
    button("&Try it", [326, 300, 80, 28], TEST);
    button("&Delete", [416, 300, 80, 28], DELETE);
    button("N&ew word", [12, 336, 90, 26], NEW);
    button("&Import...", [112, 336, 90, 26], IMPORT);
    button("E&xport...", [216, 336, 90, 26], EXPORT);
    button("Option&s file", [316, 336, 100, 26], OPTIONS);
    // Inside another program, that program is the one to start.
    if super::alone() {
        let s = add(0, "BUTTON", "Start Blurt when I sign in to Windows", WS_TABSTOP | BS_AUTOCHECKBOX as u32, [12, 372, 300, 22], STARTUP);
        send(s, BM_SETCHECK, exec::starts_with_windows() as usize, 0);
    }
    button("Close", [598, 368, 80, 28], IDCANCEL as usize);
    CURRENT.set(None);
    fill_list();
    load(&Word::default());
}

/// Let go of the word being edited. False if the person would rather keep editing.
pub fn settle() -> bool {
    if EDITOR.get().is_null() { return true }
    if !may_leave() { return false }
    CURRENT.set(None);
    load(&Word::default());
    true
}

/// Bring the message that is waiting for an answer to the front.
pub fn show_question() {
    unsafe {
        for owner in [EDITOR.get(), super::BAR.get()] {
            let top = GetLastActivePopup(owner);
            if !top.is_null() && top != owner { SetForegroundWindow(top); return }
        }
    }
}

/// Another part of the program changed the words: find the one in the form again.
pub fn words_changed() {
    if EDITOR.get().is_null() { return }
    if CURRENT.get().is_some() {
        let loaded = LOADED.with_borrow(Word::clone);
        CURRENT.set(super::words().iter().position(|w| *w == loaded));
        // Gone or changed. Keep what was typed over it, which is then saved as a new word.
        if CURRENT.get().is_none() && form() == loaded { load(&Word::default()) }
    }
    fill_list();
}

pub fn refresh() { if !EDITOR.get().is_null() { fill_list() } }

fn fill_list() {
    let words = super::words();
    let mut rows: Vec<usize> = (0..words.len()).collect();
    rows.sort_by_key(|i| words[*i].name.to_lowercase());
    send(item(LIST), LB_RESETCONTENT, 0, 0);
    for i in &rows { send(item(LIST), LB_ADDSTRING, 0, wide(&words[*i].name).as_ptr() as isize); }
    ROWS.set(rows);
    select_current();
}
fn select_current() {
    let row = CURRENT.get().and_then(|c| ROWS.with_borrow(|r| r.iter().position(|i| *i == c)));
    send(item(LIST), LB_SETCURSEL, row.unwrap_or(usize::MAX), 0);
}
fn load(w: &Word) {
    for (id, v) in [(NAME, &w.name), (TARGET, &w.target), (PARAMS, &w.params), (DIR, &w.dir), (NOTES, &w.notes)] { set_text(item(id), v) }
    send(item(SHOW), CB_SETCURSEL, w.show as usize, 0);
    send(item(ADMIN), BM_SETCHECK, w.admin as usize, 0);
    LOADED.set(w.clone());
}
fn form() -> Word {
    let t = |id| text(item(id)).trim().to_owned();
    Word {
        name: t(NAME), target: t(TARGET), params: t(PARAMS), dir: t(DIR), notes: t(NOTES),
        show: match send(item(SHOW), CB_GETCURSEL, 0, 0) { 1 => Show::Minimized, 2 => Show::Maximized, _ => Show::Normal },
        admin: send(item(ADMIN), BM_GETCHECK, 0, 0) == 1,
        extra: LOADED.with_borrow(|w| w.extra.clone()),
    }
}
fn may_leave() -> bool {
    let mut was = LOADED.with_borrow(Word::clone);
    for s in [&mut was.name, &mut was.target, &mut was.params, &mut was.dir, &mut was.notes] { *s = s.trim().to_owned() }
    form() == was || confirm(EDITOR.get(), "Discard the changes to this word?")
}
fn save() {
    let h = EDITOR.get();
    let w = form();
    if let Some(why) = crate::words::problem(&w) { return complain(h, &why) }
    let mut words = super::words();
    let at = match CURRENT.get().filter(|i| *i < words.len()) {
        Some(i) => { words[i] = w.clone(); i }
        None => { words.push(w.clone()); words.len() - 1 }
    };
    if super::set_words(words) {
        CURRENT.set(Some(at));
        load(&w);
        fill_list();
    }
}

unsafe extern "system" fn editor_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => match (w & 0xFFFF, (w >> 16) as u32) {
            (LIST, LBN_SELCHANGE) => {
                let row = send(item(LIST), LB_GETCURSEL, 0, 0);
                let pick = ROWS.with_borrow(|r| r.get(row as usize).copied());
                if pick == CURRENT.get() { return 0 }
                if may_leave() {
                    CURRENT.set(pick);
                    if let Some(x) = pick.and_then(|i| super::words().get(i).cloned()) { load(&x) }
                } else { select_current() }
            }
            (NEW, _) => if may_leave() { CURRENT.set(None); select_current(); load(&Word::default()); SetFocus(item(NAME)); },
            (DELETE, _) => {
                let mut words = super::words();
                if let Some(i) = CURRENT.get().filter(|i| *i < words.len()) {
                    if confirm(h, &format!("Delete \"{}\"?", words[i].name)) {
                        words.remove(i);
                        if super::set_words(words) { CURRENT.set(None); load(&Word::default()); fill_list(); }
                    }
                }
            }
            (TEST, _) => { let x = form(); if !x.target.is_empty() { super::run_word(&x, "", false) } }
            (BROWSE, _) => if let Some(p) = super::pick_target(h) { set_text(item(TARGET), &p.to_string_lossy()) },
            (IMPORT, _) => super::import(h),
            (EXPORT, _) => super::export(h),
            (OPTIONS, _) => super::edit_options(),
            (STARTUP, _) => {
                let on = send(item(STARTUP), BM_GETCHECK, 0, 0) == 1;
                if !exec::set_start_with_windows(on) { complain(h, "Windows refused to change the startup setting.") }
            }
            (1, _) => save(),
            (2, _) => { PostMessageW(h, WM_CLOSE, 0, 0); }
            _ => {}
        },
        WM_CLOSE => if may_leave() { DestroyWindow(h); },
        WM_DESTROY => { forget(h); EDITOR.set(null_mut()) }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

pub fn ask(word: Word, admin: bool) {
    let h = dialog(WS_EX_TOPMOST, "BlurtAsk", word.aliases().next().unwrap_or("Blurt"), Some(ask_proc), 420, 140);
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

pub fn calendar() {
    if super::elsewhere(|| Open::Calendar) { return }
    let h = dialog(WS_EX_TOPMOST, "BlurtCalendar", "Calendar", Some(calendar_proc), 300, 260);
    let c = create(0, "SysMonthCal32", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | MCS_WEEKNUMBERS, [0; 4], h, 60);
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        send(c, MCM_GETMINREQRECT, 0, &mut r as *mut RECT as isize);
        MoveWindow(c, 0, 0, r.right, r.bottom, 1);
        AdjustWindowRect(&mut r, WS_POPUP | WS_CAPTION | WS_SYSMENU, 0);
        SetWindowPos(h, null_mut(), 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        SetFocus(c);
    }
}
unsafe extern "system" fn calendar_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND if w & 0xFFFF == 2 => { DestroyWindow(h); }
        WM_DESTROY => forget(h),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
