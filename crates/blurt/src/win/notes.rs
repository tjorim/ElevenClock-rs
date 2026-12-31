//! The notes window: a line to search with, a button and the notes, in the colors of Settings.
use super::{bgr, icon, util::*, Looks};
use crate::{
    notes::{exchange, lines, merge, patch, Done, Stamp},
    store::Frame,
};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    sync::{
        mpsc::{channel, Receiver, Sender, TryRecvError},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows_sys::core::BOOL;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows_sys::Win32::{
    System::Ole::RevokeDragDrop,
    UI::{
        Controls::*,
        Shell::{DefSubclassProc, SetWindowSubclass},
    },
};

thread_local! {
    static WIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static PAD: Cell<HWND> = const { Cell::new(null_mut()) };
    static FIND: Cell<HWND> = const { Cell::new(null_mut()) };
    static UNDO: Cell<HWND> = const { Cell::new(null_mut()) };
    /// The window to return to.
    static BEFORE: Cell<HWND> = const { Cell::new(null_mut()) };
    /// What "Undo changes" puts back.
    static OPENED_AS: RefCell<Arc<str>> = RefCell::new("".into());
    /// What is in the file, as far as we know, and its stamp then. Both texts are only there while the window is open.
    static SAVED: RefCell<Arc<str>> = RefCell::new("".into());
    static STAMP: Cell<Stamp> = const { Cell::new(None) };
    /// The notes may differ from `SAVED`.
    static CHANGED: Cell<bool> = const { Cell::new(false) };
    /// The thread that saves for the timer, as long as the window is open.
    static WORKER: RefCell<Option<(Sender<Work>, Receiver<Done>)>> = const { RefCell::new(None) };
    /// The save it is doing: the text, and since when. Nothing else here uses the file before it is done.
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
    /// What the title says.
    static FAILED: Cell<bool> = const { Cell::new(false) };
    static LOOKS: Cell<Looks> = const { Cell::new(Looks::NONE) };
    /// Behind the line to search with, and behind the notes.
    static BRUSHES: Cell<[HBRUSH; 2]> = const { Cell::new([null_mut(); 2]) };
    static FONT: Cell<HFONT> = const { Cell::new(null_mut()) };
    /// The pointer is on the button.
    static OVER: Cell<bool> = const { Cell::new(false) };
    static BAR_SHOWS: Cell<bool> = const { Cell::new(true) };
    /// How many ticks are still to be skipped, while someone works in another window.
    static SKIP: Cell<u8> = const { Cell::new(0) };
}
/// Then only one tick in so many looks at the file.
const SKIPPING: u8 = 5;
const FIND_ID: usize = 10;
const UNDO_ID: usize = 11;
const PAD_ID: usize = 12;
const DONE: u32 = WM_APP + 1;

/// The text a save is writing, which `save` can still replace, and since when.
type Job = (Arc<Mutex<Arc<str>>>, Instant);
/// The text to save, which `save` can still replace, with `SAVED` and `STAMP`.
type Work = (Arc<Mutex<Arc<str>>>, Arc<str>, Stamp);

/// Scale a 96-dpi length to the screen that this window is on.
fn dip(n: i32) -> i32 {
    n * unsafe { GetDpiForWindow(WIN.get()) }.max(96) as i32 / 96
}

pub fn show() {
    unsafe {
        let front = GetForegroundWindow();
        if front != WIN.get() {
            BEFORE.set(if front == super::BAR.get() {
                super::BEFORE.get()
            } else {
                front
            })
        }
        if !WIN.get().is_null() {
            if IsIconic(WIN.get()) != 0 {
                ShowWindow(WIN.get(), SW_RESTORE);
            }
            SetForegroundWindow(WIN.get());
            return;
        }
        let stamp = super::store().notes_stamp();
        let content = match super::store().notes() {
            Ok(t) => t,
            Err(e) => {
                return complain(
                    null_mut(),
                    &format!("Could not read your notes, so they will not open.\n{e}"),
                )
            }
        };
        register("BlurtNotes", Some(proc), icon(), null_mut());
        let last = super::store().settings().ok().and_then(|s| s.notes_window);
        let at = last
            .and_then(|f| still_there([f.x, f.y, f.width, f.height]))
            .unwrap_or_else(|| centred(620, 480));
        let h = create(
            0,
            "BlurtNotes",
            "Notes",
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            at,
            null_mut(),
            0,
        );
        WIN.set(h);
        let find = create(
            0,
            "EDIT",
            "",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            [0; 4],
            h,
            FIND_ID,
        );
        let undo = create(
            0,
            "BUTTON",
            "Undo changes",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            [0; 4],
            h,
            UNDO_ID,
        );
        let pad = create(
            0,
            "EDIT",
            "",
            WS_CHILD
                | WS_VISIBLE
                | WS_VSCROLL
                | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32,
            [0; 4],
            h,
            PAD_ID,
        );
        send(pad, EM_SETLIMITTEXT, 0, 0);
        PAD.set(pad);
        FIND.set(find);
        UNDO.set(undo);
        BAR_SHOWS.set(true);
        dress();
        fit();
        let content: Arc<str> = lines(&content).into();
        // Before the text, because Windows breaks all lines again when the scroll bar takes some of their width.
        if surely_scrolls(&content) {
            show_bar(true)
        }
        set_text(pad, &content);
        keep(content.clone(), content);
        STAMP.set(stamp);
        CHANGED.set(true);
        FAILED.set(false);
        WORKER.set(worker(h));
        for c in [find, undo, pad] {
            SetWindowSubclass(c, Some(keys), 1, 0);
        }
        super::drop::accept(h, true);
        SetTimer(h, 1, 2000, None);
        ShowWindow(
            h,
            if last.is_some_and(|f| f.maximized) {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOW
            },
        );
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
        for old in BRUSHES.replace([
            CreateSolidBrush(bgr(c.control)),
            CreateSolidBrush(bgr(c.card)),
        ]) {
            if !old.is_null() {
                DeleteObject(old);
            }
        }
        let dark = c.dark as BOOL;
        DwmSetWindowAttribute(
            h,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            size_of::<BOOL>() as u32,
        );
        // For the scroll bar.
        SetWindowTheme(
            PAD.get(),
            wide(if c.dark {
                "DarkMode_Explorer"
            } else {
                "Explorer"
            })
            .as_ptr(),
            null(),
        );
        RedrawWindow(
            h,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_ERASE,
        );
    }
}

/// The frames of the line to search with, the button and the notes.
fn frames() -> [RECT; 3] {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe {
        GetClientRect(WIN.get(), &mut r);
    }
    let (edge, tall, button) = (dip(14), dip(32), dip(122));
    let (right, below) = (r.right - edge, edge + tall);
    [
        RECT {
            left: edge,
            top: edge,
            right: right - button - dip(8),
            bottom: below,
        },
        RECT {
            left: right - button,
            top: edge,
            right,
            bottom: below,
        },
        RECT {
            left: edge,
            top: below + dip(10),
            right,
            bottom: r.bottom - edge,
        },
    ]
}

/// Make the font for this screen.
fn fit() {
    unsafe {
        let f = CreateFontW(
            -dip(14),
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
            wide("Segoe UI Variable Text").as_ptr(),
        );
        for c in [FIND.get(), UNDO.get(), PAD.get()] {
            send(c, WM_SETFONT, f as usize, 1);
        }
        let old = FONT.replace(f);
        if !old.is_null() {
            DeleteObject(old);
        }
    }
    arrange();
}
fn arrange() {
    let [find, undo, pad] = frames();
    let line = line_height();
    unsafe {
        MoveWindow(
            FIND.get(),
            find.left + dip(10),
            (find.top + find.bottom - line) / 2,
            find.right - find.left - dip(20),
            line,
            1,
        );
        MoveWindow(
            UNDO.get(),
            undo.left,
            undo.top,
            undo.right - undo.left,
            undo.bottom - undo.top,
            1,
        );
        // The scroll bar stands closer to the edge than the text.
        MoveWindow(
            PAD.get(),
            pad.left + dip(12),
            pad.top + dip(10),
            pad.right - pad.left - dip(16),
            pad.bottom - pad.top - dip(20),
            1,
        );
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
    show_bar(send(PAD.get(), EM_GETLINECOUNT, 0, 0) as i32 > lines_that_fit())
}
fn show_bar(on: bool) {
    if BAR_SHOWS.replace(on) != on {
        unsafe {
            ShowScrollBar(PAD.get(), SB_VERT, on as BOOL);
        }
    }
}
fn lines_that_fit() -> i32 {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe {
        GetClientRect(PAD.get(), &mut r);
    }
    r.bottom / line_height()
}
/// The text has more lines than fit, even if none of them is too wide. Looks no further than that many lines.
fn surely_scrolls(text: &str) -> bool {
    text.split('\n').nth(lines_that_fit() as usize).is_some()
}

/// A box with round corners.
fn frame(dc: HDC, r: RECT, fill: u32, edge: u32) {
    unsafe {
        let (brush, pen) = (
            CreateSolidBrush(bgr(fill)),
            CreatePen(PS_SOLID, dip(1), bgr(edge)),
        );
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
        let (off, bits) = (
            CreateCompatibleDC(dc),
            CreateCompatibleBitmap(dc, r.right, r.bottom),
        );
        let old = SelectObject(off, bits);
        fill(off, r, c.window);
        let [find, _, pad] = frames();
        frame(off, find, c.control, c.edge);
        // The stronger lower edge that fields have in Settings.
        let typing = GetFocus() == FIND.get();
        let tall = dip(if typing { 2 } else { 1 });
        fill(
            off,
            RECT {
                left: find.left + dip(3),
                right: find.right - dip(3),
                top: find.bottom - tall,
                bottom: find.bottom,
            },
            if typing { c.accent } else { c.under },
        );
        frame(off, pad, c.card, c.line);
        BitBlt(dc, 0, 0, r.right, r.bottom, off, 0, 0, SRCCOPY);
        SelectObject(off, old);
        DeleteObject(bits);
        DeleteDC(off);
        EndPaint(h, &ps);
    }
}
fn paint_button(d: &DRAWITEMSTRUCT) {
    let (c, down, focused) = (
        LOOKS.get(),
        d.itemState & ODS_SELECTED != 0,
        d.itemState & ODS_FOCUS != 0,
    );
    fill(d.hDC, d.rcItem, c.window);
    let back = if (OVER.get() || down) && !c.high_contrast {
        c.hover
    } else {
        c.control
    };
    let edge = if focused || (OVER.get() && c.high_contrast) {
        c.accent
    } else {
        c.edge
    };
    frame(d.hDC, d.rcItem, back, edge);
    unsafe {
        let old = SelectObject(d.hDC, FONT.get());
        SetBkMode(d.hDC, TRANSPARENT as _);
        SetTextColor(d.hDC, bgr(if down { c.dim } else { c.control_text }));
        let mut r = d.rcItem;
        DrawTextW(
            d.hDC,
            wide(&text(d.hwndItem)).as_ptr(),
            -1,
            &mut r,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(d.hDC, old);
    }
}

// ---- text ----

/// Put dropped text in the open window, at the cursor. False if the notes are not open.
pub fn insert(s: &str) -> bool {
    if WIN.get().is_null() {
        return false;
    }
    let s = lines(s);
    send(PAD.get(), EM_REPLACESEL, 1, wide(&s).as_ptr() as isize);
    unsafe {
        SetForegroundWindow(WIN.get());
        SetFocus(PAD.get());
    }
    true
}
/// Add text on a line of its own at the end, whether or not the window is open.
pub fn append(s: &str) -> std::io::Result<()> {
    let open = !WIN.get().is_null();
    let old = if open {
        text(PAD.get())
    } else {
        super::store().notes()?
    };
    let gap = if old.is_empty() || old.ends_with('\n') {
        ""
    } else {
        "\r\n"
    };
    let new = format!("{gap}{}\r\n", lines(s.trim()));
    if !open {
        return super::store().save_notes(&(old + &new));
    }
    let n = old.encode_utf16().count();
    send(PAD.get(), EM_SETSEL, n, n as isize);
    send(PAD.get(), EM_REPLACESEL, 1, wide(&new).as_ptr() as isize);
    if save() {
        Ok(())
    } else {
        Err(std::io::Error::other("the notes file could not be written"))
    }
}

/// Remember where the window is, and where it goes back to if it fills the screen or is minimized.
fn keep_place(h: HWND) {
    let (frame, maximized) = unsafe {
        let mut p: WINDOWPLACEMENT = std::mem::zeroed();
        p.length = size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(h, &mut p) == 0 {
            return;
        }
        let mut r = p.rcNormalPosition;
        let away = IsIconic(h) != 0;
        if IsZoomed(h) == 0 && !away {
            if GetWindowRect(h, &mut r) == 0 {
                return;
            }
        } else {
            // This one is counted from the corner of the work area.
            let middle = POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            };
            let (work, all) = (work_area(middle), monitor(middle));
            OffsetRect(&mut r, work.left - all.left, work.top - all.top);
        }
        (
            r,
            IsZoomed(h) != 0 || away && p.flags & WPF_RESTORETOMAXIMIZED != 0,
        )
    };
    let at = Frame {
        x: frame.left,
        y: frame.top,
        width: frame.right - frame.left,
        height: frame.bottom - frame.top,
        maximized,
    };
    // It is only where a window goes, so nobody needs to hear that it failed.
    let _ = super::store().change_settings(|s| s.notes_window = Some(at));
}

/// Save and close the window. False if the notes could not be saved, and then it stays open.
pub fn shut() -> bool {
    if !save() {
        return false;
    }
    if !WIN.get().is_null() {
        unsafe {
            DestroyWindow(WIN.get());
        }
    }
    true
}

/// Save what was typed, and show what changed in the file. Another computer or program may have written it. This
/// waits for the disk; the timer does the same without waiting.
pub fn save() -> bool {
    if WIN.get().is_null() {
        return true;
    }
    // If the timer's save is not writing yet, it can take everything along.
    JOB.with_borrow(|j| {
        if let Some((ours, _)) = j {
            *ours.lock().unwrap() = text(PAD.get()).into()
        }
    });
    settle(true);
    CHANGED.set(false);
    let ours: Arc<str> = text(PAD.get()).into();
    take(exchange(
        &super::store(),
        &SAVED.with_borrow(Arc::clone),
        || ours.clone(),
        STAMP.get(),
    ))
}
/// None if Windows has no thread for us. It ends when nobody can give it work any more.
fn worker(to: HWND) -> Option<(Sender<Work>, Receiver<Done>)> {
    let ((give, work), (tell, done), store, to) =
        (channel::<Work>(), channel(), super::store(), to as usize);
    std::thread::Builder::new()
        .spawn(move || {
            for (ours, base, last) in work {
                let _ = tell.send(exchange(
                    &store,
                    &base,
                    || ours.lock().unwrap().clone(),
                    last,
                ));
                unsafe {
                    PostMessageW(to as HWND, DONE, 0, 0);
                }
            }
        })
        .ok()
        .map(|_| (give, done))
}
/// The bar is on this thread too, and must not wait for a slow disk or network every time.
fn tick() {
    settle(false);
    if JOB.with_borrow(Option::is_some) {
        return;
    }
    // Nobody types here now, so there is nothing to save, and coming back looks at once.
    if !CHANGED.get() && unsafe { GetForegroundWindow() } != WIN.get() {
        if SKIP.get() > 0 {
            return SKIP.set(SKIP.get() - 1);
        }
        SKIP.set(SKIPPING - 1);
    } else {
        SKIP.set(0)
    }
    let base = SAVED.with_borrow(Arc::clone);
    let ours = Arc::new(Mutex::new(if CHANGED.replace(false) {
        text(PAD.get()).into()
    } else {
        base.clone()
    }));
    let work = (ours.clone(), base, STAMP.get());
    if WORKER.with_borrow(|w| w.as_ref().is_some_and(|w| w.0.send(work).is_ok())) {
        JOB.set(Some((ours, Instant::now())))
    } else {
        save();
    }
}
/// Take over what the timer's save did. Without `wait`, only if it is done.
fn settle(wait: bool) {
    let Some((ours, since)) = JOB.take() else {
        return;
    };
    let done = WORKER.with_borrow(|w| match w {
        Some((_, done)) if wait => done.recv().map_err(|_| TryRecvError::Disconnected),
        Some((_, done)) => done.try_recv(),
        None => Err(TryRecvError::Disconnected),
    });
    match done {
        Ok(done) => {
            take(done);
        }
        Err(TryRecvError::Empty) => {
            // The disk may never answer. Do not let someone type for an hour without knowing.
            if since.elapsed() > Duration::from_secs(10)
                && (CHANGED.get() || SAVED.with_borrow(|s| *s != *ours.lock().unwrap()))
            {
                title(false)
            }
            JOB.set(Some((ours, since)));
        }
        Err(_) => {
            CHANGED.set(true);
            title(false)
        }
    }
}
/// Set `OPENED_AS` and `SAVED`. They can be large, so equal texts are kept only once.
fn keep(opened: Arc<str>, saved: Arc<str>) {
    OPENED_AS.set(if opened == saved {
        saved.clone()
    } else {
        opened
    });
    SAVED.set(saved);
}
/// The text was saved or not. More may have been typed since.
fn take(done: Done) -> bool {
    let mut opened = OPENED_AS.with_borrow(Arc::clone);
    if let Some((theirs, new)) = done.elsewhere {
        let now = text(PAD.get());
        change_to(&now, &merge(&done.ours, &now, &new));
        opened = theirs.into();
    }
    keep(opened, done.saved);
    STAMP.set(done.stamp);
    if !done.ok {
        CHANGED.set(true)
    }
    title(done.ok);
    done.ok
}
fn title(saved: bool) {
    if FAILED.replace(!saved) == saved {
        set_text(
            WIN.get(),
            if saved {
                "Notes"
            } else {
                "Notes - NOT SAVED, will keep trying"
            },
        )
    }
}

/// Show other text, but leave the cursor and what is on the screen where they are.
fn change_to(old: &str, new: &str) {
    if old == new {
        return;
    }
    let (pad, p, (from, to)) = (PAD.get(), patch(old, new), selection());
    let top = send(pad, EM_GETFIRSTVISIBLELINE, 0, 0);
    send(pad, WM_SETREDRAW, 0, 0);
    send(pad, EM_SETSEL, p.start, p.end as isize);
    let text: Vec<u16> = p.text.iter().copied().chain([0]).collect();
    send(pad, EM_REPLACESEL, 1, text.as_ptr() as isize);
    send(
        pad,
        EM_SETSEL,
        p.moved(from as usize),
        p.moved(to as usize) as isize,
    );
    send(
        pad,
        EM_LINESCROLL,
        0,
        top - send(pad, EM_GETFIRSTVISIBLELINE, 0, 0),
    );
    send(pad, WM_SETREDRAW, 1, 0);
    unsafe {
        InvalidateRect(pad, null(), 1);
    }
    scroll_bar();
}
/// The notes are in another file now. Show what is in it.
pub fn reread() {
    if WIN.get().is_null() {
        return;
    }
    let stamp = super::store().notes_stamp();
    match super::store().notes() {
        Ok(t) => {
            let (t, ours) = (lines(&t), text(PAD.get()));
            // What could not be saved is in no file, so it comes along.
            let unsaved = SAVED.with_borrow(|s| **s != *ours);
            change_to(
                &ours,
                &if unsaved {
                    merge("", &ours, &t)
                } else {
                    t.clone()
                },
            );
            let t: Arc<str> = t.into();
            keep(t.clone(), t);
            STAMP.set(stamp);
        }
        Err(e) => complain(WIN.get(), &format!("Could not read your notes.\n{e}")),
    }
}

/// Write the selected text in capitals or in small letters, and leave it selected.
fn change_case(capitals: bool) {
    let (from, to) = selection();
    if from == to {
        return;
    }
    let all: Vec<u16> = text(PAD.get()).encode_utf16().collect();
    let Some(part) = all
        .get(from as usize..to as usize)
        .map(String::from_utf16_lossy)
    else {
        return;
    };
    let new = if capitals {
        part.to_uppercase()
    } else {
        part.to_lowercase()
    };
    if new == part {
        return;
    }
    let new = wide(&new);
    send(PAD.get(), EM_REPLACESEL, 1, new.as_ptr() as isize);
    send(
        PAD.get(),
        EM_SETSEL,
        from as usize,
        from as isize + new.len() as isize - 1,
    );
}

/// Search forward from `from` (UTF-16 units), wrapping round.
fn find(from: usize) {
    let what = text(FIND.get());
    if what.is_empty() {
        return;
    }
    if let Some(i) = crate::notes::search(&units(PAD.get()), &what, from) {
        send(
            PAD.get(),
            EM_SETSEL,
            i,
            (i + what.encode_utf16().count()) as isize,
        );
        send(PAD.get(), EM_SCROLLCARET, 0, 0);
    }
}
fn selection() -> (u32, u32) {
    let (mut a, mut b) = (0u32, 0u32);
    send(
        PAD.get(),
        EM_GETSEL,
        &mut a as *mut u32 as usize,
        &mut b as *mut u32 as isize,
    );
    (a, b)
}

unsafe extern "system" fn keys(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let ctrl = down(VK_CONTROL) && !down(VK_MENU);
    let (find_box, undo, pad) = (FIND.get(), UNDO.get(), PAD.get());
    match m {
        WM_KEYDOWN => match w as u16 {
            VK_ESCAPE => {
                PostMessageW(WIN.get(), WM_CLOSE, 0, 0);
                return 0;
            }
            VK_F if ctrl => {
                SetFocus(find_box);
                send(find_box, EM_SETSEL, 0, -1);
                return 0;
            }
            VK_A if ctrl && h != undo => {
                send(h, EM_SETSEL, 0, -1);
                return 0;
            }
            VK_D if ctrl && h == pad => {
                let s = wide(&crate::idle::render("{isodate} {time}", &now(), |_| None));
                send(h, EM_REPLACESEL, 1, s.as_ptr() as isize);
                return 0;
            }
            VK_U if ctrl && h == pad => {
                change_case(down(VK_SHIFT));
                return 0;
            }
            VK_F3 => {
                find(selection().1 as usize);
                return 0;
            }
            VK_RETURN if h == find_box => {
                find(selection().1 as usize);
                return 0;
            }
            VK_RETURN if h == undo => {
                send(h, BM_CLICK, 0, 0);
                return 0;
            }
            // In the notes, Tab types a tab.
            VK_TAB if h != pad => {
                let back = down(VK_SHIFT);
                SetFocus(if h == undo && back {
                    find_box
                } else if h == find_box && !back {
                    undo
                } else {
                    pad
                });
                return 0;
            }
            _ => {}
        },
        // The matching character messages, which would otherwise beep.
        WM_CHAR if matches!(w, 1 | 4 | 6 | 21 | 27) || (h != pad && matches!(w, 9 | 13)) => {
            return 0
        }
        // Windows sends no EN_CHANGE for this one.
        WM_SETTEXT if h == pad => CHANGED.set(true),
        // The hint of an edit control has one gray, which is hard to read when dark.
        WM_PAINT if h == find_box && GetWindowTextLengthW(h) == 0 => {
            let done = DefSubclassProc(h, m, w, l);
            HideCaret(h);
            let (dc, mut r) = (GetDC(h), std::mem::zeroed());
            GetClientRect(h, &mut r);
            let old = SelectObject(dc, FONT.get());
            SetBkMode(dc, TRANSPARENT as _);
            SetTextColor(dc, bgr(LOOKS.get().dim));
            DrawTextW(
                dc,
                wide("Find in notes").as_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(dc, old);
            ReleaseDC(h, dc);
            ShowCaret(h);
            return done;
        }
        // The field has another edge while it is typed in.
        WM_SETFOCUS | WM_KILLFOCUS if h == find_box => {
            InvalidateRect(WIN.get(), &frames()[0], 0);
        }
        WM_MOUSEMOVE if h == undo && !OVER.replace(true) => {
            TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            });
            InvalidateRect(h, null(), 0);
        }
        WM_MOUSELEAVE if h == undo => {
            OVER.set(false);
            InvalidateRect(h, null(), 0);
        }
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Not while the window is being made.
    if WIN.get() != h || PAD.get().is_null() {
        return DefWindowProcW(h, m, w, l);
    }
    match m {
        WM_SIZE if w != SIZE_MINIMIZED as usize => arrange(),
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            fit();
        }
        WM_GETMINMAXINFO => {
            (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: dip(320),
                y: dip(200),
            }
        }
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_DRAWITEM => {
            paint_button(&*(l as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_CTLCOLOREDIT => {
            let (c, [field, notes]) = (LOOKS.get(), BRUSHES.get());
            let searching = l as HWND == FIND.get();
            SetTextColor(
                w as HDC,
                bgr(if searching { c.control_text } else { c.text }),
            );
            SetBkColor(w as HDC, bgr(if searching { c.control } else { c.card }));
            return if searching { field } else { notes } as isize;
        }
        // Light or dark mode, the accent color or high contrast.
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
            if super::looks() != LOOKS.get() {
                dress()
            }
        }
        WM_SETFOCUS => {
            SetFocus(PAD.get());
        }
        WM_COMMAND if w & 0xFFFF == FIND_ID && (w >> 16) as u32 == EN_CHANGE => {
            // The hint comes or goes.
            InvalidateRect(FIND.get(), null(), 1);
            find(selection().0 as usize)
        }
        WM_COMMAND if w & 0xFFFF == PAD_ID && (w >> 16) as u32 == EN_CHANGE => {
            CHANGED.set(true);
            scroll_bar()
        }
        WM_COMMAND if w & 0xFFFF == UNDO_ID && (w >> 16) as u32 == BN_CLICKED => {
            if confirm(h, "Put the notes back as they were when you opened them?") {
                set_text(PAD.get(), &OPENED_AS.with_borrow(Arc::clone));
                scroll_bar();
            }
            SetFocus(PAD.get());
        }
        WM_TIMER => tick(),
        WM_ACTIVATE => {
            if w & 0xFFFF != 0 && SKIP.replace(0) > 0 {
                tick()
            }
            return DefWindowProcW(h, m, w, l);
        }
        DONE => settle(false),
        WM_CLOSE => {
            if save()
                || confirm(
                    h,
                    "Your notes could not be saved. Close and lose the changes?",
                )
            {
                // Otherwise Windows hands the keyboard to our own bar.
                if GetForegroundWindow() == h && IsWindow(BEFORE.get()) != 0 {
                    SetForegroundWindow(BEFORE.get());
                }
                DestroyWindow(h);
            }
        }
        // Windows can end the program without closing the window.
        WM_EXITSIZEMOVE => keep_place(h),
        WM_DESTROY => {
            // It could still be writing when the notes are used again.
            settle(true);
            WORKER.set(None);
            keep_place(h);
            RevokeDragDrop(h);
            for w in [&WIN, &PAD, &FIND, &UNDO] {
                w.set(null_mut())
            }
            // Only now: while there is a window, a save would think that the file was empty.
            for text in [&OPENED_AS, &SAVED] {
                text.take();
            }
            OVER.set(false);
            SKIP.set(0);
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) {
        send(PAD.get(), EM_REPLACESEL, 1, wide(s).as_ptr() as isize);
    }
    /// A save as the timer does it, and what someone does before it is done.
    fn during(f: impl FnOnce()) {
        tick();
        assert!(JOB.with_borrow(Option::is_some));
        f();
        settle(true);
    }
    fn in_file() -> String {
        super::super::store().notes().unwrap()
    }
    fn kept() -> [Arc<str>; 2] {
        [&OPENED_AS, &SAVED].map(|t| t.with_borrow(Arc::clone))
    }
    fn kept_once() -> bool {
        let [opened, saved] = kept();
        Arc::ptr_eq(&opened, &saved)
    }
    /// Everything that uses the file, right after the window forgot its texts but while Windows still has it.
    unsafe extern "system" fn too_late(
        h: HWND,
        m: u32,
        w: WPARAM,
        l: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        let done = DefSubclassProc(h, m, w, l);
        if m == WM_DESTROY {
            for m in [WM_TIMER, DONE, WM_CLOSE] {
                send(h, m, 1, 0);
            }
            save();
            reread();
        }
        done
    }

    /// In a real window, because it depends on what Windows tells us about changes.
    #[test]
    fn the_timer_saves_everything() {
        let dir = std::env::temp_dir().join(format!("slickclock-{}-window", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("APPDATA", &dir);
        let store = super::super::store();
        store.save_notes("one\r\ntwo\r\n").unwrap();
        show();
        let shown = || text(PAD.get());
        assert!(kept_once());
        during(|| typed("first "));
        // Typed too late for that save, with a change elsewhere.
        assert!(!in_file().contains("first"));
        during(|| typed("second "));
        assert_eq!(in_file(), "one\r\ntwo\r\nfirst ");
        assert_eq!(
            kept().map(|t| t.to_string()),
            ["one\r\ntwo\r\n", "one\r\ntwo\r\nfirst "]
        );
        store.save_notes("zero\r\none\r\ntwo\r\nfirst ").unwrap();
        during(|| typed("third "));
        assert_eq!(shown(), "zero\r\none\r\ntwo\r\nfirst second third ");
        during(|| {});
        assert_eq!(shown(), in_file());
        // Nothing to do now, until something changes in any of these ways.
        during(|| {});
        assert!(!CHANGED.get());
        for change in [
            || set_text(PAD.get(), "set\r\n"),
            || {
                send(PAD.get(), EM_SETSEL, 0, -1);
                send(PAD.get(), WM_CLEAR, 0, 0);
            },
            || {
                send(PAD.get(), EM_UNDO, 0, 0);
            },
            || {
                send(PAD.get(), WM_CHAR, 'x' as usize, 0);
            },
            || {
                insert("dropped");
            },
            || {
                send(PAD.get(), EM_SETSEL, 0, -1);
                change_case(true);
            },
        ] {
            let before = shown();
            during(change);
            assert!(CHANGED.get() && shown() != before && in_file() == before);
            during(|| {});
            assert_eq!(in_file(), shown());
        }
        // Adding and closing wait for a save that is going on.
        during(|| append("added").unwrap());
        assert!(in_file().ends_with("added\r\n"));
        typed("a");
        tick();
        typed("b");
        assert!(shut() && JOB.with_borrow(Option::is_none) && in_file().ends_with("ab"));

        // A disk that fails, and later works.
        show();
        let block = dir.join("SlickClock\\notes.txt.tmp");
        std::fs::create_dir(&block).unwrap();
        typed("kept");
        for _ in 0..2 {
            during(|| {});
            assert!(CHANGED.get() && text(WIN.get()).contains("NOT SAVED"));
        }
        let before = in_file();
        assert!(!shut() && !WIN.get().is_null() && *kept()[1] == *before);
        std::fs::remove_dir(&block).unwrap();
        // The window still knows what was in the file, so a change elsewhere does not bring every line twice.
        store.save_notes(&format!("elsewhere\r\n{before}")).unwrap();
        during(|| {});
        assert!(
            text(WIN.get()) == "Notes"
                && in_file() == format!("elsewhere\r\n{before}kept")
                && shown() == in_file()
        );

        // The old file is left alone once the notes have moved.
        tick();
        typed(" moved");
        assert!(save());
        let to = dir.join("other.txt");
        store.move_notes(&to, crate::store::Take::Mine).unwrap();
        reread();
        during(|| typed(" on"));
        during(|| {});
        let old = std::fs::read_to_string(store.usual_notes_file()).unwrap();
        assert!(old.ends_with("abkept moved") && in_file() == old + " on");
        // Undone, or changed elsewhere with nothing typed: one text again.
        assert!(!kept_once());
        set_text(PAD.get(), &kept()[0]);
        during(|| {});
        assert!(kept_once() && in_file() == *kept()[0]);
        store.save_notes("theirs\r\n").unwrap();
        during(|| {});
        assert!(kept_once() && shown() == "theirs\r\n");
        // Closed for good while a save is going on. The texts are gone, and nothing writes that to the file.
        send(PAD.get(), EM_SETSEL, 8, 8);
        typed("last");
        tick();
        unsafe {
            SetWindowSubclass(WIN.get(), Some(too_late), 1, 0);
            DestroyWindow(WIN.get());
        }
        assert!(JOB.with_borrow(Option::is_none) && WIN.get().is_null());
        assert_eq!(kept().map(|t| t.len()), [0, 0]);
        assert_eq!(in_file(), "theirs\r\nlast");
        // Open again at once, with a change elsewhere.
        show();
        assert!(kept_once() && shown() == in_file());
        store.save_notes("zero\r\ntheirs\r\nlast").unwrap();
        during(|| typed(" one"));
        during(|| {});
        assert_eq!(
            (in_file(), shown()),
            (
                "zero\r\ntheirs\r\nlast one".into(),
                "zero\r\ntheirs\r\nlast one".into()
            )
        );
        assert!(shut() && kept().iter().all(|t| t.is_empty()));

        // The scroll bar is there when needed, however the notes got that way, and we know whether it is.
        let bar = |wanted: bool| {
            let real = unsafe { GetWindowLongW(PAD.get(), GWL_STYLE) } as u32 & WS_VSCROLL != 0;
            assert_eq!((real, BAR_SHOWS.get()), (wanted, wanted));
        };
        let size = |tall| unsafe {
            SetWindowPos(
                WIN.get(),
                null_mut(),
                0,
                0,
                dip(620),
                dip(tall),
                SWP_NOMOVE | SWP_NOZORDER,
            );
        };
        store.save_notes("").unwrap();
        show();
        size(480);
        let fit = lines_that_fit() as usize;
        assert!(fit > 5);
        assert!(shut());
        let wide = "word ".repeat(2000);
        for (notes, surely) in [
            (String::new(), false),
            ("a\r\n".repeat(fit - 1), false),
            ("a\r\n".repeat(fit), true),
            ("a\n".repeat(fit), true),
            ("a\r\n".repeat(5000), true),
            (wide.clone(), false),
        ] {
            store.save_notes(&notes).unwrap();
            show();
            let scrolls = surely || notes == wide;
            assert_eq!(surely_scrolls(&lines(&notes)), surely);
            bar(scrolls);
            let end = text(PAD.get()).len() as u32;
            assert_eq!(selection(), (end, end));
            // At the end, where the cursor is.
            let (top, all) = (
                send(PAD.get(), EM_GETFIRSTVISIBLELINE, 0, 0),
                send(PAD.get(), EM_GETLINECOUNT, 0, 0),
            );
            assert!(if scrolls {
                top > 0 && top + fit as isize >= all
            } else {
                top == 0
            });
            // Changed elsewhere, to few lines and to many.
            for (new, scrolls) in [
                ("few\r\n".into(), false),
                ("many\r\n".repeat(200), true),
                ("few\r\n".into(), false),
            ] {
                store.save_notes(&new).unwrap();
                during(|| {});
                assert_eq!(shown(), new);
                bar(scrolls);
            }
            store.save_notes(&"a\r\n".repeat(fit - 1)).unwrap();
            during(|| {});
            size(240);
            bar(true);
            size(480);
            bar(false);
            // No room for any line.
            unsafe {
                MoveWindow(PAD.get(), 0, 0, 0, 0, 0);
            }
            assert!(surely_scrolls(""));
            scroll_bar();
            bar(true);
            size(481);
            bar(false);
            size(480);
            super::fit();
            bar(false);
            assert!(shut());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
