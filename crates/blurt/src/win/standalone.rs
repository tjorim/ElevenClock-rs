//! The word editor, options and the calendar.
use super::{icon, util::*, Open};
use crate::words::{Show, Word};
use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Controls::*, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};

thread_local! {
    static EDITOR: Cell<HWND> = const { Cell::new(null_mut()) };
    /// List rows to library positions.
    static ROWS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// The word being edited; None for a new one.
    static CURRENT: Cell<Option<usize>> = const { Cell::new(None) };
    /// The form as last loaded, to notice unsaved edits.
    static LOADED: RefCell<Word> = RefCell::new(Word::default());
    static DIALOGS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

/// Tab, Enter and Esc handling for our form windows.
pub fn dialog_message(m: &MSG) -> bool {
    DIALOGS
        .with_borrow(Vec::clone)
        .iter()
        .any(|h| unsafe { IsDialogMessageW(*h, m) != 0 })
}
/// `ex` is WS_EX_TOPMOST for small windows that come and go. The editor stays open beside other work, so
/// it must not sit on top of Notes, where it would catch things being dropped.
fn dialog(ex: u32, class: &str, title: &str, proc: WNDPROC, w: i32, h: i32) -> HWND {
    register(class, proc, icon(), (COLOR_BTNFACE + 1) as HBRUSH);
    let hw = create(
        ex,
        class,
        title,
        WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
        centred(px(w), px(h)),
        null_mut(),
        0,
    );
    DIALOGS.with_borrow_mut(|d| d.push(hw));
    hw
}
fn forget(h: HWND) {
    DIALOGS.with_borrow_mut(|d| d.retain(|x| *x != h))
}

const LIST: usize = 100;
const NAME: usize = 101;
const TARGET: usize = 102;
const PARAMS: usize = 103;
const DIR: usize = 104;
const NOTES: usize = 105;
const SHOW: usize = 106;
const RUN_AS: usize = 107;
const NEW: usize = 110;
const DELETE: usize = 111;
const TEST: usize = 112;
const BROWSE: usize = 113;
const IMPORT: usize = 114;
const EXPORT: usize = 115;
const OPTIONS: usize = 116;

fn item(id: usize) -> HWND {
    unsafe { GetDlgItem(EDITOR.get(), id as i32) }
}

/// Open the editor, on a new word if one is given.
fn editor(new: Option<Word>) {
    if EDITOR.get().is_null() {
        build_editor()
    }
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
        unsafe {
            SetFocus(item(NAME));
        }
    }
}

fn build_editor() {
    let h = dialog(0, "BlurtWords", "Blurt words", Some(editor_proc), 700, 440);
    EDITOR.set(h);
    let f = unsafe { GetStockObject(DEFAULT_GUI_FONT) } as usize;
    let add = |ex: u32, class: &str, title: &str, style: u32, r: [i32; 4], id: usize| {
        let c = create(
            ex,
            class,
            title,
            WS_CHILD | WS_VISIBLE | style,
            r.map(px),
            h,
            id,
        );
        send(c, WM_SETFONT, f, 1);
        c
    };
    let button = |t: &str, r, id| add(0, "BUTTON", t, WS_TABSTOP, r, id);
    add(
        WS_EX_CLIENTEDGE,
        "LISTBOX",
        "",
        WS_TABSTOP | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
        [12, 12, 190, 316],
        LIST,
    );
    for (i, (label, id)) in [
        ("&Name (commas for aliases)", NAME),
        ("&Opens (file, folder, address or @macro@)", TARGET),
        ("&Parameters ($W$ and $I$ ask for input)", PARAMS),
        ("&Start in folder", DIR),
        ("N&otes (shown when asking for input)", NOTES),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 10 + i as i32 * 50;
        add(0, "STATIC", label, 0, [216, y, 300, 18], 0);
        let w = if id == TARGET { 380 } else { 462 };
        let e = add(
            WS_EX_CLIENTEDGE,
            "EDIT",
            "",
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            [216, y + 18, w, 24],
            id,
        );
        send(e, EM_SETLIMITTEXT, 8000, 0);
    }
    button("&Browse...", [602, 78, 76, 24], BROWSE);
    add(0, "STATIC", "&Window", 0, [216, 267, 52, 18], 0);
    let c = add(
        0,
        "COMBOBOX",
        "",
        WS_TABSTOP | CBS_DROPDOWNLIST as u32,
        [270, 263, 110, 120],
        SHOW,
    );
    for s in ["Normal", "Minimized", "Maximized"] {
        send(c, CB_ADDSTRING, 0, wide(s).as_ptr() as isize);
    }
    let run = add(
        0,
        "COMBOBOX",
        "",
        WS_TABSTOP | CBS_DROPDOWNLIST as u32,
        [400, 263, 200, 120],
        RUN_AS,
    );
    for s in ["Current user", "Administrator", "Another user"] {
        send(run, CB_ADDSTRING, 0, wide(s).as_ptr() as isize);
    }
    add(
        0,
        "BUTTON",
        "Sa&ve",
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [216, 300, 100, 28],
        IDOK as usize,
    );
    button("&Try it", [326, 300, 80, 28], TEST);
    button("&Delete", [416, 300, 80, 28], DELETE);
    button("N&ew word", [12, 336, 90, 26], NEW);
    button("&Import...", [112, 336, 90, 26], IMPORT);
    button("E&xport...", [216, 336, 90, 26], EXPORT);
    button("Option&s", [316, 336, 100, 26], OPTIONS);
    button("Close", [598, 368, 80, 28], IDCANCEL as usize);
    CURRENT.set(None);
    fill_list();
    load(&Word::default());
}
/// Another part of the program changed the words: find the one in the form again.
pub fn words_changed() {
    if EDITOR.get().is_null() {
        return;
    }
    if CURRENT.get().is_some() {
        let loaded = LOADED.with_borrow(Word::clone);
        CURRENT.set(super::words().iter().position(|w| *w == loaded));
        // Gone or changed. Keep what was typed over it, which is then saved as a new word.
        if CURRENT.get().is_none() && form() == loaded {
            load(&Word::default())
        }
    }
    fill_list();
}

fn fill_list() {
    let words = super::words();
    let mut rows: Vec<usize> = (0..words.len()).collect();
    rows.sort_by_key(|i| words[*i].name.to_lowercase());
    send(item(LIST), LB_RESETCONTENT, 0, 0);
    for i in &rows {
        send(
            item(LIST),
            LB_ADDSTRING,
            0,
            wide(&words[*i].name).as_ptr() as isize,
        );
    }
    ROWS.set(rows);
    select_current();
}
fn select_current() {
    let row = CURRENT
        .get()
        .and_then(|c| ROWS.with_borrow(|r| r.iter().position(|i| *i == c)));
    send(item(LIST), LB_SETCURSEL, row.unwrap_or(usize::MAX), 0);
}
fn load(w: &Word) {
    for (id, v) in [
        (NAME, &w.name),
        (TARGET, &w.target),
        (PARAMS, &w.params),
        (DIR, &w.dir),
        (NOTES, &w.notes),
    ] {
        set_text(item(id), v)
    }
    send(item(SHOW), CB_SETCURSEL, w.show as usize, 0);
    send(
        item(RUN_AS),
        CB_SETCURSEL,
        if w.other_user { 2 } else { w.admin as usize },
        0,
    );
    LOADED.set(w.clone());
}
fn form() -> Word {
    let t = |id| text(item(id)).trim().to_owned();
    let mut word = Word {
        name: t(NAME),
        target: t(TARGET),
        params: t(PARAMS),
        dir: t(DIR),
        notes: t(NOTES),
        show: match send(item(SHOW), CB_GETCURSEL, 0, 0) {
            1 => Show::Minimized,
            2 => Show::Maximized,
            _ => Show::Normal,
        },
        ..LOADED.with_borrow(Word::clone)
    };
    let choice = send(item(RUN_AS), CB_GETCURSEL, 0, 0);
    word.set_run_as(choice == 1, choice == 2);
    word
}
fn may_leave() -> bool {
    let mut was = LOADED.with_borrow(Word::clone);
    for s in [
        &mut was.name,
        &mut was.target,
        &mut was.params,
        &mut was.dir,
        &mut was.notes,
    ] {
        *s = s.trim().to_owned()
    }
    form() == was || confirm(EDITOR.get(), "Discard the changes to this word?")
}
fn save() {
    let h = EDITOR.get();
    let w = form();
    if let Some(why) = crate::words::problem(&w) {
        return complain(h, &why);
    }
    let old = CURRENT.get().map(|_| LOADED.with_borrow(Word::clone));
    match super::change_word(old.as_ref(), Some(w.clone())) {
        Ok(()) => {
            CURRENT.set(Some(CURRENT.get().unwrap_or_else(|| super::words().len())));
            load(&w);
        }
        Err(e) => complain(h, &e.to_string()),
    }
}

unsafe extern "system" fn editor_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => match (w & 0xFFFF, (w >> 16) as u32) {
            (LIST, LBN_SELCHANGE) => {
                let row = send(item(LIST), LB_GETCURSEL, 0, 0);
                let pick = ROWS.with_borrow(|r| r.get(row as usize).copied());
                if pick == CURRENT.get() {
                    return 0;
                }
                if may_leave() {
                    CURRENT.set(pick);
                    if let Some(x) = pick.and_then(|i| super::words().get(i).cloned()) {
                        load(&x)
                    }
                } else {
                    select_current()
                }
            }
            (NEW, _) => {
                if may_leave() {
                    CURRENT.set(None);
                    select_current();
                    load(&Word::default());
                    SetFocus(item(NAME));
                }
            }
            (DELETE, _) => {
                if CURRENT.get().is_some() {
                    let old = LOADED.with_borrow(Word::clone);
                    if confirm(h, &format!("Delete {}?", old.name)) {
                        match super::change_word(Some(&old), None) {
                            Ok(()) => {
                                CURRENT.set(None);
                                load(&Word::default());
                            }
                            Err(e) => complain(h, &e.to_string()),
                        }
                    }
                }
            }
            (TEST, _) => {
                let x = form();
                if !x.target.is_empty() {
                    super::run_word(&x, "", super::RunAs::Normal, None)
                }
            }
            (BROWSE, _) => {
                if let Some(p) = super::pick_target(h) {
                    set_text(item(TARGET), &p.to_string_lossy())
                }
            }
            (IMPORT, _) => super::import(h),
            (EXPORT, _) => super::export(h),
            (OPTIONS, _) => settings(),
            (1, _) => save(),
            (2, _) => {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            _ => {}
        },
        WM_CLOSE => {
            if may_leave() {
                DestroyWindow(h);
            }
        }
        WM_DESTROY => {
            forget(h);
            EDITOR.set(null_mut())
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

fn calendar() {
    let h = dialog(
        WS_EX_TOPMOST,
        "BlurtCalendar",
        "Calendar",
        Some(calendar_proc),
        300,
        260,
    );
    let c = create(
        0,
        "SysMonthCal32",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | MCS_WEEKNUMBERS,
        [0; 4],
        h,
        60,
    );
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        send(c, MCM_GETMINREQRECT, 0, &mut r as *mut RECT as isize);
        MoveWindow(c, 0, 0, r.right, r.bottom, 1);
        AdjustWindowRect(&mut r, WS_POPUP | WS_CAPTION | WS_SYSMENU, 0);
        SetWindowPos(
            h,
            null_mut(),
            0,
            0,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOMOVE | SWP_NOZORDER,
        );
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        SetFocus(c);
    }
}
unsafe extern "system" fn calendar_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND if w & 0xFFFF == 2 => {
            DestroyWindow(h);
        }
        WM_DESTROY => forget(h),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

pub fn may_close() -> bool {
    EDITOR.get().is_null() || may_leave()
}

pub fn open(what: Open) {
    match what {
        Open::Settings => settings(),
        Open::Words => editor(None),
        Open::NewWord(w) => editor(Some(w)),
        Open::EditWord(w) => {
            editor(None);
            if may_leave() {
                CURRENT.set(super::words().iter().position(|x| *x == w));
                load(&w);
                select_current();
            }
        }
        Open::Calendar => calendar(),
        Open::ClockSettings => {}
        Open::Help => unsafe {
            MessageBoxW(
                super::BAR.get(),
                wide(concat!(
                    "Press the bar hotkey, type a word or a path and press Enter.\n",
                    "Use Up and Down for history, Alt+M for words and Esc to leave.\n\n",
                    "setup    Hotkeys and appearance\nadd    Create a word\n",
                    "import / export    Word packs\njot    Notes\ncal    Calendar\n",
                    "=12*34    Calculate (Ctrl+C copies the answer)\nquit    Exit Blurt\n\n",
                    "Right-click the bar for more options."
                ))
                .as_ptr(),
                wide("Blurt help").as_ptr(),
                MB_OK,
            );
        },
    }
}

pub fn looks() -> super::Looks {
    let colour = |id| super::bgr(unsafe { GetSysColor(id) });
    super::Looks {
        dark: false,
        high_contrast: false,
        window: colour(COLOR_BTNFACE),
        card: colour(COLOR_WINDOW),
        line: colour(COLOR_3DSHADOW),
        text: colour(COLOR_WINDOWTEXT),
        dim: colour(COLOR_GRAYTEXT),
        control: colour(COLOR_BTNFACE),
        control_text: colour(COLOR_BTNTEXT),
        edge: colour(COLOR_3DSHADOW),
        under: colour(COLOR_WINDOW),
        hover: colour(COLOR_3DLIGHT),
        accent: colour(COLOR_HIGHLIGHT),
    }
}

thread_local! { static OPTIONS_WINDOW: Cell<HWND> = const { Cell::new(null_mut()) }; }

fn settings() {
    unsafe {
        if !OPTIONS_WINDOW.get().is_null() {
            SetForegroundWindow(OPTIONS_WINDOW.get());
            return;
        }
        let cfg = super::app(|a| a.cfg.clone());
        let h = dialog(
            0,
            "BlurtOptions",
            "Blurt settings",
            Some(options_proc),
            420,
            272,
        );
        OPTIONS_WINDOW.set(h);
        let add = |class, label: &str, style, r: [i32; 4], id| {
            let c = create(
                0,
                class,
                label,
                WS_CHILD | WS_VISIBLE | style,
                r.map(px),
                h,
                id,
            );
            send(c, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 1);
            c
        };
        for (i, (label, value)) in [
            ("Bar hotkey", cfg.hotkey),
            ("Notes hotkey", cfg.notes_hotkey),
            ("Idle text", cfg.idle),
        ]
        .iter()
        .enumerate()
        {
            let y = 16 + i as i32 * 34;
            add("STATIC", label, 0, [16, y, 108, 24], 0);
            add(
                "EDIT",
                value,
                WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                [130, y, 254, 24],
                10 + i,
            );
        }
        for (i, (label, on)) in [
            ("Enable Notes", cfg.notes),
            ("Hide between commands", cfg.auto_hide),
            ("Open at the pointer", cfg.chase_cursor),
        ]
        .iter()
        .enumerate()
        {
            let c = add(
                "BUTTON",
                label,
                WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                [16, 116 + i as i32 * 26, 350, 24],
                20 + i,
            );
            send(c, BM_SETCHECK, *on as usize, 0);
        }
        add("BUTTON", "Words...", WS_TABSTOP, [16, 198, 102, 28], 30);
        add(
            "BUTTON",
            "Save",
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            [164, 198, 102, 28],
            IDOK as usize,
        );
        add(
            "BUTTON",
            "Cancel",
            WS_TABSTOP,
            [278, 198, 106, 28],
            IDCANCEL as usize,
        );
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        SetFocus(GetDlgItem(h, 10));
    }
}

unsafe extern "system" fn options_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => match (w & 0xffff) as i32 {
            IDOK => {
                let read = |id| text(GetDlgItem(h, id));
                let on = |id| send(GetDlgItem(h, id), BM_GETCHECK, 0, 0) == 1;
                let (bar, notes, idle) = (read(10), read(11), read(12));
                let (enabled, hide, pointer) = (on(20), on(21), on(22));
                let key = crate::config::hotkey;
                if key(&bar).is_none()
                    || enabled && (key(&notes).is_none() || key(&bar) == key(&notes))
                {
                    complain(
                        h,
                        "Choose different valid hotkeys, for example Win+Q and Win+J.",
                    );
                    return 0;
                }
                let saved = super::store().change_settings(|s| {
                    let c = &mut s.options;
                    c.hotkey = bar;
                    c.notes_hotkey = notes;
                    c.idle = idle;
                    c.notes = enabled;
                    c.auto_hide = hide;
                    c.chase_cursor = pointer;
                });
                match saved {
                    Ok(()) => {
                        super::refresh(0);
                        DestroyWindow(h);
                    }
                    Err(e) => complain(h, &e.to_string()),
                }
            }
            IDCANCEL => {
                DestroyWindow(h);
            }
            30 => editor(None),
            _ => {}
        },
        WM_DESTROY => {
            forget(h);
            OPTIONS_WINDOW.set(null_mut());
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
