//! The notes window: a line to search with, a button and the notes, in the colors of Settings.
use crate::{notes::{merge, patch}, store::Frame};
use super::{bgr, icon, util::*, Looks};
use std::{cell::{Cell, RefCell}, ptr::{null, null_mut}, time::SystemTime};
use windows_sys::Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};
use windows_sys::Win32::{System::Ole::RevokeDragDrop, UI::{Controls::*, Shell::{DefSubclassProc, SetWindowSubclass}}};

thread_local! {
    static WIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static PAD: Cell<HWND> = const { Cell::new(null_mut()) };
    static FIND: Cell<HWND> = const { Cell::new(null_mut()) };
    static UNDO: Cell<HWND> = const { Cell::new(null_mut()) };
    /// The window to return to.
    static BEFORE: Cell<HWND> = const { Cell::new(null_mut()) };
    static OPENED_AS: RefCell<String> = const { RefCell::new(String::new()) };
    /// What is in the file, as far as we know, and its stamp then.
    static SAVED: RefCell<String> = const { RefCell::new(String::new()) };
    static STAMP: Cell<Option<(SystemTime, u64)>> = const { Cell::new(None) };
    static LOOKS: Cell<Looks> = const { Cell::new(Looks::NONE) };
    /// Behind the line to search with, and behind the notes.
    static BRUSHES: Cell<[HBRUSH; 2]> = const { Cell::new([null_mut(); 2]) };
    static FONT: Cell<HFONT> = const { Cell::new(null_mut()) };
    /// The pointer is on the button.
    static OVER: Cell<bool> = const { Cell::new(false) };
    static BAR_SHOWS: Cell<bool> = const { Cell::new(true) };
}
const FIND_ID: usize = 10;
const UNDO_ID: usize = 11;
const PAD_ID: usize = 12;

/// Scale a 96-dpi length to the screen that this window is on.
fn dip(n: i32) -> i32 { n * unsafe { GetDpiForWindow(WIN.get()) }.max(96) as i32 / 96 }

pub fn show() {
    unsafe {
        let front = GetForegroundWindow();
        if front != WIN.get() { BEFORE.set(if front == super::BAR.get() { super::BEFORE.get() } else { front }) }
        if !WIN.get().is_null() {
            if IsIconic(WIN.get()) != 0 { ShowWindow(WIN.get(), SW_RESTORE); }
            SetForegroundWindow(WIN.get());
            return;
        }
        let stamp = super::store().notes_stamp();
        let content = match super::store().notes() {
            Ok(t) => t,
            Err(e) => return complain(null_mut(), &format!("Could not read your notes, so they will not open.\n{e}")),
        };
        register("BlurtNotes", Some(proc), icon(), null_mut());
        let last = super::store().settings().ok().and_then(|s| s.notes_window);
        let at = last.and_then(|f| still_there([f.x, f.y, f.width, f.height])).unwrap_or_else(|| centred(620, 480));
        let h = create(0, "BlurtNotes", "Notes", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, at, null_mut(), 0);
        WIN.set(h);
        let find = create(0, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32, [0; 4], h, FIND_ID);
        let undo = create(0, "BUTTON", "Undo changes", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32, [0; 4], h, UNDO_ID);
        let pad = create(0, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32, [0; 4], h, PAD_ID);
        send(pad, EM_SETLIMITTEXT, 0, 0);
        PAD.set(pad);
        FIND.set(find);
        UNDO.set(undo);
        BAR_SHOWS.set(true);
        dress();
        fit();
        let content = lines(&content);
        set_text(pad, &content);
        OPENED_AS.set(content.clone());
        SAVED.set(content);
        STAMP.set(stamp);
        for c in [find, undo, pad] { SetWindowSubclass(c, Some(keys), 1, 0); }
        super::drop::accept(h, true);
        SetTimer(h, 1, 2000, None);
        ShowWindow(h, if last.is_some_and(|f| f.maximized) { SW_SHOWMAXIMIZED } else { SW_SHOW });
        SetForegroundWindow(h);
        SetFocus(pad);
        let n = GetWindowTextLengthW(pad) as usize;
        send(pad, EM_SETSEL, n, n as isize);
        scroll_bar();
        send(pad, EM_SCROLLCARET, 0, 0);
    }
}

// ---- looks ----

/// Take on the colors that Windows has now.
fn dress() {
    let (h, c) = (WIN.get(), super::looks());
    LOOKS.set(c);
    unsafe {
        for old in BRUSHES.replace([CreateSolidBrush(bgr(c.control)), CreateSolidBrush(bgr(c.card))]) { if !old.is_null() { DeleteObject(old); } }
        let dark = c.dark as BOOL;
        DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), size_of::<BOOL>() as u32);
        // For the scroll bar.
        SetWindowTheme(PAD.get(), wide(if c.dark { "DarkMode_Explorer" } else { "Explorer" }).as_ptr(), null());
        RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_ERASE);
    }
}

/// The frames of the line to search with, the button and the notes.
fn frames() -> [RECT; 3] {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(WIN.get(), &mut r); }
    let (edge, tall, button) = (dip(14), dip(32), dip(122));
    let (right, below) = (r.right - edge, edge + tall);
    [
        RECT { left: edge, top: edge, right: right - button - dip(8), bottom: below },
        RECT { left: right - button, top: edge, right, bottom: below },
        RECT { left: edge, top: below + dip(10), right, bottom: r.bottom - edge },
    ]
}

/// Make the font for this screen.
fn fit() {
    unsafe {
        let f = CreateFontW(-dip(14), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as _, OUT_DEFAULT_PRECIS as _, CLIP_DEFAULT_PRECIS as _,
            CLEARTYPE_QUALITY as _, 0, wide("Segoe UI Variable Text").as_ptr());
        for c in [FIND.get(), UNDO.get(), PAD.get()] { send(c, WM_SETFONT, f as usize, 1); }
        let old = FONT.replace(f);
        if !old.is_null() { DeleteObject(old); }
    }
    arrange();
}
fn arrange() {
    let [find, undo, pad] = frames();
    let line = line_height();
    unsafe {
        MoveWindow(FIND.get(), find.left + dip(10), (find.top + find.bottom - line) / 2, find.right - find.left - dip(20), line, 1);
        MoveWindow(UNDO.get(), undo.left, undo.top, undo.right - undo.left, undo.bottom - undo.top, 1);
        // The scroll bar stands closer to the edge than the text.
        MoveWindow(PAD.get(), pad.left + dip(12), pad.top + dip(10), pad.right - pad.left - dip(16), pad.bottom - pad.top - dip(20), 1);
        InvalidateRect(WIN.get(), null(), 0);
    }
    scroll_bar();
}
fn line_height() -> i32 {
    unsafe {
        let dc = GetDC(PAD.get());
        let old = SelectObject(dc, FONT.get());
        let mut t: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(dc, &mut t);
        SelectObject(dc, old);
        ReleaseDC(PAD.get(), dc);
        t.tmHeight.max(1)
    }
}
/// Only show the scroll bar when there is something to scroll. Lines wrap at another place without it, but
/// they never get shorter with it, so this cannot go back and forth.
fn scroll_bar() {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(PAD.get(), &mut r); }
    let wanted = send(PAD.get(), EM_GETLINECOUNT, 0, 0) as i32 > r.bottom / line_height();
    if BAR_SHOWS.replace(wanted) != wanted { unsafe { ShowScrollBar(PAD.get(), SB_VERT, wanted as BOOL); } }
}

/// A box with round corners.
fn frame(dc: HDC, r: RECT, fill: u32, edge: u32) {
    unsafe {
        let (brush, pen) = (CreateSolidBrush(bgr(fill)), CreatePen(PS_SOLID, dip(1), bgr(edge)));
        let (b, p) = (SelectObject(dc, brush), SelectObject(dc, pen));
        RoundRect(dc, r.left, r.top, r.right, r.bottom, dip(8), dip(8));
        SelectObject(dc, b);
        SelectObject(dc, p);
        DeleteObject(brush);
        DeleteObject(pen);
    }
}
fn fill(dc: HDC, r: RECT, color: u32) {
    unsafe {
        let b = CreateSolidBrush(bgr(color));
        FillRect(dc, &r, b);
        DeleteObject(b);
    }
}
fn paint(h: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(h, &mut ps);
        let (c, mut r) = (LOOKS.get(), std::mem::zeroed());
        GetClientRect(h, &mut r);
        // All at once, so that nothing flickers while the window changes size.
        let (off, bits) = (CreateCompatibleDC(dc), CreateCompatibleBitmap(dc, r.right, r.bottom));
        let old = SelectObject(off, bits);
        fill(off, r, c.window);
        let [find, _, pad] = frames();
        frame(off, find, c.control, c.edge);
        // The stronger lower edge that fields have in Settings.
        let typing = GetFocus() == FIND.get();
        let tall = dip(if typing { 2 } else { 1 });
        fill(off, RECT { left: find.left + dip(3), right: find.right - dip(3), top: find.bottom - tall, bottom: find.bottom }, if typing { c.accent } else { c.under });
        frame(off, pad, c.card, c.line);
        BitBlt(dc, 0, 0, r.right, r.bottom, off, 0, 0, SRCCOPY);
        SelectObject(off, old);
        DeleteObject(bits);
        DeleteDC(off);
        EndPaint(h, &ps);
    }
}
fn paint_button(d: &DRAWITEMSTRUCT) {
    let (c, down, focused) = (LOOKS.get(), d.itemState & ODS_SELECTED != 0, d.itemState & ODS_FOCUS != 0);
    fill(d.hDC, d.rcItem, c.window);
    let back = if (OVER.get() || down) && !c.high_contrast { c.hover } else { c.control };
    let edge = if focused || (OVER.get() && c.high_contrast) { c.accent } else { c.edge };
    frame(d.hDC, d.rcItem, back, edge);
    unsafe {
        let old = SelectObject(d.hDC, FONT.get());
        SetBkMode(d.hDC, TRANSPARENT as _);
        SetTextColor(d.hDC, bgr(if down { c.dim } else { c.control_text }));
        let mut r = d.rcItem;
        DrawTextW(d.hDC, wide(&text(d.hwndItem)).as_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        SelectObject(d.hDC, old);
    }
}

// ---- text ----

/// Put dropped text in the open window, at the cursor. False if the notes are not open.
pub fn insert(s: &str) -> bool {
    if WIN.get().is_null() { return false }
    let s = lines(s);
    send(PAD.get(), EM_REPLACESEL, 1, wide(&s).as_ptr() as isize);
    unsafe { SetForegroundWindow(WIN.get()); SetFocus(PAD.get()); }
    true
}
/// Add text on a line of its own at the end, whether or not the window is open.
pub fn append(s: &str) -> std::io::Result<()> {
    let open = !WIN.get().is_null();
    let old = if open { text(PAD.get()) } else { super::store().notes()? };
    let gap = if old.is_empty() || old.ends_with('\n') { "" } else { "\r\n" };
    let new = format!("{gap}{}\r\n", lines(s.trim()));
    if !open { return super::store().save_notes(&(old + &new)) }
    let n = old.encode_utf16().count();
    send(PAD.get(), EM_SETSEL, n, n as isize);
    send(PAD.get(), EM_REPLACESEL, 1, wide(&new).as_ptr() as isize);
    if save() { Ok(()) } else { Err(std::io::Error::other("the notes file could not be written")) }
}

/// Remember where the window is, and where it goes back to if it fills the screen or is minimized.
fn keep_place(h: HWND) {
    let (frame, maximized) = unsafe {
        let mut p: WINDOWPLACEMENT = std::mem::zeroed();
        p.length = size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(h, &mut p) == 0 { return }
        let mut r = p.rcNormalPosition;
        let away = IsIconic(h) != 0;
        if IsZoomed(h) == 0 && !away {
            if GetWindowRect(h, &mut r) == 0 { return }
        } else {
            // This one is counted from the corner of the work area.
            let middle = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
            let (work, all) = (work_area(middle), monitor(middle));
            OffsetRect(&mut r, work.left - all.left, work.top - all.top);
        }
        (r, IsZoomed(h) != 0 || away && p.flags & WPF_RESTORETOMAXIMIZED != 0)
    };
    let at = Frame { x: frame.left, y: frame.top, width: frame.right - frame.left, height: frame.bottom - frame.top, maximized };
    // It is only where a window goes, so nobody needs to hear that it failed.
    let _ = super::store().change_settings(|s| s.notes_window = Some(at));
}

/// Save and close the window. False if the notes could not be saved, and then it stays open.
pub fn shut() -> bool {
    if !save() { return false }
    if !WIN.get().is_null() { unsafe { DestroyWindow(WIN.get()); } }
    true
}

/// Save what was typed, and show what changed in the file. Another computer or program may have written it.
pub fn save() -> bool {
    if WIN.get().is_null() { return true }
    let (ours, base, store) = (text(PAD.get()), SAVED.with_borrow(String::clone), super::store());
    let typed = ours != base;
    // Before reading, so that a change right after it is seen the next time.
    let stamp = store.notes_stamp();
    if !typed && stamp == STAMP.get() { return true }
    let theirs = match store.notes_now() {
        Ok(Some(t)) => lines(&t),
        // It is gone. What is here goes back only once there is something to save.
        Ok(None) if !typed => { STAMP.set(stamp); return true }
        Ok(None) => base.clone(),
        Err(_) => { if typed { unsaved() } return !typed }
    };
    let new = merge(&base, &ours, &theirs);
    if theirs != base {
        change_to(&ours, &new);
        OPENED_AS.set(theirs.clone());
        SAVED.set(theirs.clone());
    }
    if !typed || new == theirs && theirs != base { STAMP.set(stamp); return true }
    match store.save_notes(&new) {
        Ok(()) => { SAVED.set(new); STAMP.set(store.notes_stamp()); true }
        Err(_) => { unsaved(); false }
    }
}
fn unsaved() { set_text(WIN.get(), "Notes - NOT SAVED, will keep trying") }
fn lines(s: &str) -> String { s.replace("\r\n", "\n").replace('\n', "\r\n") }

/// Show other text, but leave the cursor and what is on the screen where they are.
fn change_to(old: &str, new: &str) {
    if old == new { return }
    let (pad, p, (from, to)) = (PAD.get(), patch(old, new), selection());
    let top = send(pad, EM_GETFIRSTVISIBLELINE, 0, 0);
    send(pad, WM_SETREDRAW, 0, 0);
    send(pad, EM_SETSEL, p.start, p.end as isize);
    let text: Vec<u16> = p.text.iter().copied().chain([0]).collect();
    send(pad, EM_REPLACESEL, 1, text.as_ptr() as isize);
    send(pad, EM_SETSEL, p.moved(from as usize), p.moved(to as usize) as isize);
    send(pad, EM_LINESCROLL, 0, top - send(pad, EM_GETFIRSTVISIBLELINE, 0, 0));
    send(pad, WM_SETREDRAW, 1, 0);
    unsafe { InvalidateRect(pad, null(), 1); }
    scroll_bar();
}
/// The notes are in another file now. Show what is in it.
pub fn reread() {
    if WIN.get().is_null() { return }
    let stamp = super::store().notes_stamp();
    match super::store().notes() {
        Ok(t) => {
            let (t, ours) = (lines(&t), text(PAD.get()));
            // What could not be saved is in no file, so it comes along.
            let unsaved = SAVED.with_borrow(|s| *s != ours);
            change_to(&ours, &if unsaved { merge("", &ours, &t) } else { t.clone() });
            OPENED_AS.set(t.clone());
            SAVED.set(t);
            STAMP.set(stamp);
        }
        Err(e) => complain(WIN.get(), &format!("Could not read your notes.\n{e}")),
    }
}

/// Write the selected text in capitals or in small letters, and leave it selected.
fn change_case(capitals: bool) {
    let (from, to) = selection();
    if from == to { return }
    let all: Vec<u16> = text(PAD.get()).encode_utf16().collect();
    let Some(part) = all.get(from as usize..to as usize).map(String::from_utf16_lossy) else { return };
    let new = if capitals { part.to_uppercase() } else { part.to_lowercase() };
    if new == part { return }
    let new = wide(&new);
    send(PAD.get(), EM_REPLACESEL, 1, new.as_ptr() as isize);
    send(PAD.get(), EM_SETSEL, from as usize, from as isize + new.len() as isize - 1);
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

unsafe extern "system" fn keys(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    let ctrl = down(VK_CONTROL) && !down(VK_MENU);
    let (find_box, undo, pad) = (FIND.get(), UNDO.get(), PAD.get());
    match m {
        WM_KEYDOWN => match w as u16 {
            VK_ESCAPE => { PostMessageW(WIN.get(), WM_CLOSE, 0, 0); return 0 }
            VK_F if ctrl => { SetFocus(find_box); send(find_box, EM_SETSEL, 0, -1); return 0 }
            VK_A if ctrl && h != undo => { send(h, EM_SETSEL, 0, -1); return 0 }
            VK_D if ctrl && h == pad => {
                let s = wide(&crate::idle::render("{isodate} {time}", &now(), |_| None));
                send(h, EM_REPLACESEL, 1, s.as_ptr() as isize);
                return 0;
            }
            VK_U if ctrl && h == pad => { change_case(down(VK_SHIFT)); return 0 }
            VK_F3 => { find(selection().1 as usize); return 0 }
            VK_RETURN if h == find_box => { find(selection().1 as usize); return 0 }
            VK_RETURN if h == undo => { send(h, BM_CLICK, 0, 0); return 0 }
            // In the notes, Tab types a tab.
            VK_TAB if h != pad => {
                let back = down(VK_SHIFT);
                SetFocus(if h == undo && back { find_box } else if h == find_box && !back { undo } else { pad });
                return 0;
            }
            _ => {}
        },
        // The matching character messages, which would otherwise beep.
        WM_CHAR if matches!(w, 1 | 4 | 6 | 21 | 27) || (h != pad && matches!(w, 9 | 13)) => return 0,
        // The hint of an edit control has one gray, which is hard to read when dark.
        WM_PAINT if h == find_box && GetWindowTextLengthW(h) == 0 => {
            let done = DefSubclassProc(h, m, w, l);
            HideCaret(h);
            let (dc, mut r) = (GetDC(h), std::mem::zeroed());
            GetClientRect(h, &mut r);
            let old = SelectObject(dc, FONT.get());
            SetBkMode(dc, TRANSPARENT as _);
            SetTextColor(dc, bgr(LOOKS.get().dim));
            DrawTextW(dc, wide("Find in notes").as_ptr(), -1, &mut r, DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, old);
            ReleaseDC(h, dc);
            ShowCaret(h);
            return done;
        }
        // The field has another edge while it is typed in.
        WM_SETFOCUS | WM_KILLFOCUS if h == find_box => { InvalidateRect(WIN.get(), &frames()[0], 0); }
        WM_MOUSEMOVE if h == undo && !OVER.replace(true) => {
            TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
            InvalidateRect(h, null(), 0);
        }
        WM_MOUSELEAVE if h == undo => { OVER.set(false); InvalidateRect(h, null(), 0); }
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Not while the window is being made.
    if WIN.get() != h || PAD.get().is_null() { return DefWindowProcW(h, m, w, l) }
    match m {
        WM_SIZE if w != SIZE_MINIMIZED as usize => arrange(),
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            fit();
        }
        WM_GETMINMAXINFO => (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: dip(320), y: dip(200) },
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_DRAWITEM => { paint_button(&*(l as *const DRAWITEMSTRUCT)); return 1 }
        WM_CTLCOLOREDIT => {
            let (c, [field, notes]) = (LOOKS.get(), BRUSHES.get());
            let searching = l as HWND == FIND.get();
            SetTextColor(w as HDC, bgr(if searching { c.control_text } else { c.text }));
            SetBkColor(w as HDC, bgr(if searching { c.control } else { c.card }));
            return if searching { field } else { notes } as isize;
        }
        // Light or dark mode, the accent color or high contrast.
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => if super::looks() != LOOKS.get() { dress() },
        WM_SETFOCUS => { SetFocus(PAD.get()); }
        WM_COMMAND if w & 0xFFFF == FIND_ID && (w >> 16) as u32 == EN_CHANGE => {
            // The hint comes or goes.
            InvalidateRect(FIND.get(), null(), 1);
            find(selection().0 as usize)
        }
        WM_COMMAND if w & 0xFFFF == PAD_ID && (w >> 16) as u32 == EN_CHANGE => scroll_bar(),
        WM_COMMAND if w & 0xFFFF == UNDO_ID && (w >> 16) as u32 == BN_CLICKED => {
            if confirm(h, "Put the notes back as they were when you opened them?") {
                set_text(PAD.get(), &OPENED_AS.with_borrow(String::clone));
                scroll_bar();
            }
            SetFocus(PAD.get());
        }
        WM_TIMER => { if save() { set_text(h, "Notes") } }
        WM_CLOSE => {
            if save() || confirm(h, "Your notes could not be saved. Close and lose the changes?") {
                // Otherwise Windows hands the keyboard to our own bar.
                if GetForegroundWindow() == h && IsWindow(BEFORE.get()) != 0 { SetForegroundWindow(BEFORE.get()); }
                DestroyWindow(h);
            }
        }
        // Windows can end the program without closing the window.
        WM_EXITSIZEMOVE => keep_place(h),
        WM_DESTROY => {
            keep_place(h);
            RevokeDragDrop(h);
            for w in [&WIN, &PAD, &FIND, &UNDO] { w.set(null_mut()) }
            OVER.set(false);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}
