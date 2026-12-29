//! The bar itself. Rule for this file: never call Windows from inside `app(..)`, because Windows may
//! call straight back into our window procedures, which borrow the same state.
mod drop;
mod exec;
mod notes;
mod util;

use crate::{complete, config::{self, Config}, engine::*, history::History, idle, store::{read, same_text, write, Place, Store, Take}, words::{self, Word}};
use std::{cell::{Cell, RefCell}, collections::VecDeque, path::PathBuf, ptr::{null, null_mut}, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};
use util::*;
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*,
    System::{DataExchange::COPYDATASTRUCT, Environment::GetCommandLineW, Ole::*, Threading::{CreateMutexW, GetCurrentThreadId}},
    UI::{Controls::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

/// Things that arrive from other programs, handled once those programs are no longer waiting for us.
enum Mail { Line(String), File(String), Text(String), ForNotes(String) }

#[derive(Default)]
struct App {
    mail: VecDeque<Mail>,
    cfg: Config,
    words: Vec<Word>,
    history: History,
    queue: VecDeque<(Instant, Action)>,
    /// A message under the bar, and when to take it down.
    flash: Option<(String, Instant)>,
    /// Words that need input, and whether to run them as administrator. The bar asks for the first one.
    questions: VecDeque<(Word, bool)>,
    cpu_last: (u64, u64),
    cpu: u64,
}

thread_local! {
    static APP: RefCell<App> = RefCell::default();
    static BAR: Cell<HWND> = const { Cell::new(null_mut()) };
    static EDIT: Cell<HWND> = const { Cell::new(null_mut()) };
    static EDIT_PROC: Cell<WNDPROC> = const { Cell::new(None) };
    static ICON: Cell<HICON> = const { Cell::new(null_mut()) };
    static FONT: Cell<HFONT> = const { Cell::new(null_mut()) };
    static BRUSH: Cell<HBRUSH> = const { Cell::new(null_mut()) };
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// The window to return to.
    static BEFORE: Cell<HWND> = const { Cell::new(null_mut()) };
    static WITHIN: RefCell<Option<Within>> = const { RefCell::new(None) };
    static QUITTING: Cell<bool> = const { Cell::new(false) };
}

fn app<R>(f: impl FnOnce(&mut App) -> R) -> R { APP.with_borrow_mut(f) }
fn icon() -> HICON { ICON.get() }
/// The name people know the program by.
const NAME: &str = "SlickClock";
/// Leave this to the rest of SlickClock.
fn leave(what: Open) { WITHIN.with_borrow(|w| if let Some(w) = w { (w.open)(what) }) }
fn looks() -> Looks { WITHIN.with_borrow(|w| w.as_ref().map_or(Looks::NONE, |w| (w.looks)())) }
fn words() -> Vec<Word> { app(|a| a.words.clone()) }

const WAKE: u32 = WM_APP + 2;
const MAIL: u32 = WM_APP + 3;
const RELOAD: u32 = WM_APP + 4;
const MOVE_NOTES: u32 = WM_APP + 5;
/// The bar's window class, for programs that need to find it.
pub const BAR_CLASS: &str = "BlurtBar";
/// Marks a WM_COPYDATA message as a command line from another thread.
const LINE: usize = 0x424C_5254;
const TICK: usize = 1;
const QUEUE: usize = 2;
const STRIPE: i32 = 9;

/// Whatever follows the program name, quotes and all.
pub fn command_line() -> String {
    unsafe {
        let raw = GetCommandLineW();
        let raw = std::slice::from_raw_parts(raw, (0..).take_while(|i| *raw.add(*i) != 0).count());
        split_command(&String::from_utf16_lossy(raw)).1
    }
}

fn other_bar() -> HWND { unsafe { FindWindowW(wide(BAR_CLASS).as_ptr(), null()) } }

/// Give the line to a bar that is already open, or bring that bar up if the line is empty.
/// False if there is none.
pub fn hand_over(line: &str) -> bool {
    let other = other_bar();
    if other.is_null() { return false }
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        if line.is_empty() { PostMessageW(other, WAKE, 0, 0); } else {
            let w = wide(line);
            let d = COPYDATASTRUCT { dwData: LINE, cbData: (w.len() * 2) as u32, lpData: w.as_ptr() as *mut _ };
            SendMessageTimeoutW(other, WM_COPYDATA, 0, &d as *const _ as isize, SMTO_ABORTIFHUNG, 5000, null_mut());
        }
    }
    true
}

/// Where everything is kept.
pub fn store() -> Store { Store::new(app_data().join(NAME)) }
fn app_data() -> PathBuf { std::env::var_os("APPDATA").map_or_else(exe_dir, PathBuf::from) }

/// Copy what older versions left behind, the first time. Nothing else may use the files before this.
pub fn bring_over() -> std::io::Result<()> {
    // Beside the program if `blurt.ini` is there, which made Blurt portable.
    let here = exe_dir();
    store().bring_over(&if here.join("blurt.ini").exists() { here } else { app_data().join("Blurt") })
}

/// The options as they are in the file, or the usual ones if there is no file yet.
pub fn options() -> std::io::Result<Config> { Ok(store().settings()?.options) }

/// Change one option in the file, and have the open bar, if there is one, use it at once.
pub fn set_option(key: &str, value: &str) -> std::io::Result<()> {
    store().change_settings(|s| s.options.set(key, value))?;
    refresh(0);
    Ok(())
}
/// Have the open bar read its options (0) or words (1) again.
fn refresh(what: WPARAM) {
    let bar = other_bar();
    if !bar.is_null() { unsafe { PostMessageW(bar, RELOAD, what, 0); } }
}

/// Change, add or remove one word in the file, as `words::change` does, and have the open bar use it at
/// once. An error of the kind `NotFound` means that `old` is not there any more.
pub fn change_word(old: Option<&Word>, new: Option<Word>) -> std::io::Result<()> {
    // Such changes come a few letters at a time, so keep the words as they were before the first.
    static KEPT: AtomicBool = AtomicBool::new(false);
    store().change_words(!KEPT.load(Ordering::Relaxed), |list| {
        words::change(list, old, new).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "The word was changed elsewhere."))
    })?;
    KEPT.store(true, Ordering::Relaxed);
    refresh(1);
    Ok(())
}

/// What the bar needs from the rest of the program.
pub struct Within {
    /// For the bar's own windows. It has to last as long as the program.
    pub icon: HICON,
    /// The colors of Settings, as Windows wants them now.
    pub looks: Box<dyn Fn() -> Looks>,
    /// Called on the bar's thread, which should not be kept waiting.
    pub open: Box<dyn Fn(Open)>,
}
/// Colors for a window, each `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Looks {
    pub dark: bool,
    pub high_contrast: bool,
    pub window: u32,
    /// What stands on the window, and its edge.
    pub card: u32,
    pub line: u32,
    pub text: u32,
    pub dim: u32,
    /// Fields and buttons, with their edge and the lower edge of a field.
    pub control: u32,
    pub control_text: u32,
    pub edge: u32,
    pub under: u32,
    pub hover: u32,
    pub accent: u32,
}
impl Looks {
    const NONE: Self = Self {
        dark: false, high_contrast: false, window: 0, card: 0, line: 0, text: 0, dim: 0, control: 0, control_text: 0, edge: 0, under: 0, hover: 0, accent: 0,
    };
}
/// Windows that are not the bar's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    /// The options, for `setup`.
    Settings,
    Words,
    Help,
    /// A new word, with what is already known about it.
    NewWord(Word),
    Calendar,
}

/// Let someone pick a program or document for a word. `owner` cannot be used meanwhile.
pub fn pick_target(owner: HWND) -> Option<PathBuf> { pick_file(owner, "All files|*.*", None, None) }

/// Have the open bar ask where to keep the notes, or put them in the usual place again. `owner` cannot be used while
/// it asks something.
pub fn move_notes(owner: HWND, usual: bool) {
    let bar = other_bar();
    if !bar.is_null() { unsafe { PostMessageW(bar, MOVE_NOTES, usual as usize, owner as isize); } }
}

/// How a run came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// It was asked to quit.
    Quit,
    /// Another copy is open or starting, so this one did nothing.
    Taken,
    /// It could not read its files, and has said so.
    Failed,
}

/// Run the bar on this thread until it quits. The program needs a manifest that asks for version 6 of the common
/// controls. To run the bar again later, use a new thread: its state belongs to the thread.
pub fn run(within: Within) -> End {
    unsafe {
        // The separate Blurt of before used this name too, and would fight us for the hotkeys.
        let once = CreateMutexW(null(), 0, wide("BlurtSingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(once);
            return End::Taken;
        }
        let ole = OleInitialize(null_mut()) >= 0;
        ICON.set(within.icon);
        WITHIN.set(Some(within));
        let end = session();
        for h in [FONT.replace(null_mut()), BRUSH.replace(null_mut())] { if !h.is_null() { DeleteObject(h); } }
        if ole { OleUninitialize() }
        CloseHandle(once);
        end
    }
}

fn session() -> End {
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: 8, dwICC: ICC_STANDARD_CLASSES });
        let at = match load() {
            Ok(at) => at,
            Err(e) => {
                complain(null_mut(), &format!("The command bar could not read its files, so it stopped rather than overwrite them.\n\n{e}"));
                return End::Failed;
            }
        };
        register(BAR_CLASS, Some(bar_proc), icon(), null_mut());
        let bar = create(WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_ACCEPTFILES, BAR_CLASS, NAME, WS_POPUP | WS_CLIPCHILDREN, [0, 0, px(420), px(34)], null_mut(), 0);
        let edit = create(0, "EDIT", "", WS_CHILD | ES_AUTOHSCROLL as u32, [0; 4], bar, 1);
        send(edit, EM_SETLIMITTEXT, 8000, 0);
        BAR.set(bar);
        EDIT.set(edit);
        let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize);
        EDIT_PROC.set(std::mem::transmute::<isize, WNDPROC>(old));

        restore_place(at);
        apply_config();
        drop::accept(bar, false);
        SetTimer(bar, TICK, 1000, None);
        // A message shows it by itself.
        if app(|a| !a.cfg.auto_hide) { ShowWindow(bar, SW_SHOWNOACTIVATE); }
        stack();
        run_hook("_startup", "");

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        // The program may live on without us, so take the other windows along while OLE is still there.
        for h in our_windows() { DestroyWindow(h); }
    }
    End::Quit
}

/// The notes, a question and the like: every window of ours on this thread.
fn our_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, list: LPARAM) -> BOOL {
        let mut c = [0u16; 32];
        GetClassNameW(h, c.as_mut_ptr(), 32);
        if unwide(&c).starts_with("Blurt") { (*(list as *mut Vec<HWND>)).push(h) }
        1
    }
    let mut list = Vec::new();
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), &mut list as *mut _ as isize); }
    list
}

/// Read the files, and say where the bar was.
fn load() -> std::io::Result<Option<Place>> {
    let store = store();
    let (settings, words, history) = (store.settings()?, store.words()?, History::load(&store.history()?));
    app(|a| { a.cfg = settings.options; a.words = words; a.history = history });
    Ok(settings.place)
}

fn save_history() {
    let t = app(|a| a.history.dump());
    if store().save_history(&t).is_err() { flash("History could not be saved") }
}

// ---- looks and place ----

fn bgr(c: u32) -> COLORREF { (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF }

fn set_font(name: &str, size: i32) {
    let old = FONT.replace(font(name, size));
    send(EDIT.get(), WM_SETFONT, FONT.get() as usize, 1);
    // Setting the font adds margins; without them, typed and idle text line up.
    send(EDIT.get(), EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize, 0);
    if !old.is_null() { unsafe { DeleteObject(old); } }
}
fn apply_config() {
    let c = app(|a| a.cfg.clone());
    unsafe {
        set_font(&c.font, c.font_size);
        let b = BRUSH.replace(CreateSolidBrush(bgr(c.background)));
        if !b.is_null() { DeleteObject(b); }
        stack();
        opacity();

        let bar = BAR.get();
        let bind = |id: i32, wanted: &str, spare: &dyn Fn(u32) -> u32| -> Option<String> {
            UnregisterHotKey(bar, id);
            let (mods, key) = config::hotkey(wanted)?;
            if RegisterHotKey(bar, id, mods | MOD_NOREPEAT, key) != 0 { return Some(wanted.into()) }
            [spare(mods), mods | config::SHIFT].into_iter().find(|m| RegisterHotKey(bar, id, m | MOD_NOREPEAT, key) != 0).map(|m| {
                let names = [(config::WIN, "Win+"), (config::CTRL, "Ctrl+"), (config::ALT, "Alt+"), (config::SHIFT, "Shift+")];
                names.iter().filter(|n| m & n.0 != 0).map(|n| n.1).collect::<String>() + wanted.rsplit('+').next().unwrap_or("").trim()
            })
        };
        let main = bind(1, &c.hotkey, &|_| config::ALT);
        bind(2, if c.notes { &c.notes_hotkey } else { "" }, &|_| config::WIN | config::SHIFT);
        if main.is_none() { flash(&format!("Hotkey {} is not available; change it in setup", c.hotkey)) }
        else if main.as_deref() != Some(&c.hotkey) { flash(&format!("{} is taken, so use {}", c.hotkey, main.as_deref().unwrap_or(""))) }
    }
    layout();
}
/// Only the text shows. Not while there is a message or question.
fn text_only() -> bool { !ACTIVE.get() && app(|a| a.cfg.text_only && a.flash.is_none() && a.questions.is_empty()) }
fn opacity() {
    let (c, back) = app(|a| (if ACTIVE.get() { a.cfg.opacity } else { a.cfg.idle_opacity }, a.cfg.background));
    // Windows leaves out every pixel of this color, and clicks there go to what is behind.
    let how = if text_only() { LWA_ALPHA | LWA_COLORKEY } else { LWA_ALPHA };
    unsafe { SetLayeredWindowAttributes(BAR.get(), bgr(back), (c as u32 * 255 / 100) as u8, how); }
}
fn line_height() -> i32 {
    unsafe {
        let dc = GetDC(BAR.get());
        let old = SelectObject(dc, FONT.get());
        let mut t: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(dc, &mut t);
        SelectObject(dc, old);
        ReleaseDC(BAR.get(), dc);
        t.tmHeight
    }
}
fn rect() -> RECT { unsafe { let mut r = std::mem::zeroed(); GetWindowRect(BAR.get(), &mut r); r } }

fn layout() {
    let (r, line) = (rect(), line_height());
    let row = line + px(12);
    let h = if note().is_some() { row + line + px(4) } else { row };
    let w = r.right - r.left;
    let left = px(STRIPE + 9) + prompt_width();
    unsafe {
        MoveWindow(EDIT.get(), left, px(6), w - left - px(9), line, 1);
        if r.bottom - r.top != h { SetWindowPos(BAR.get(), null_mut(), 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
        InvalidateRect(BAR.get(), null(), 0);
    }
    // A message or question may have come or gone.
    opacity();
}
/// What the line below the bar says, if it is there: a message, or else what the word is for.
fn note() -> Option<String> {
    app(|a| match (&a.flash, a.questions.front()) {
        (Some(f), _) => Some(f.0.clone()),
        (None, Some((w, _))) if w.notes.trim().is_empty() => Some("Type the rest, then press Enter".into()),
        (None, Some((w, _))) => Some(w.notes.clone()),
        (None, None) => None,
    })
}
/// The name of the word that needs input, in front of where it is typed.
fn prompt() -> Option<String> { app(|a| a.questions.front().map(|(w, _)| w.aliases().next().unwrap_or("").to_owned())) }
/// How much room that takes, with the gap after it. A long name leaves most of the bar to type in.
fn prompt_width() -> i32 {
    let Some(name) = prompt() else { return 0 };
    let r = rect();
    let name = wide(&name);
    let mut size = SIZE { cx: 0, cy: 0 };
    unsafe {
        let dc = GetDC(BAR.get());
        let old = SelectObject(dc, FONT.get());
        GetTextExtentPoint32W(dc, name.as_ptr(), name.len() as i32 - 1, &mut size);
        SelectObject(dc, old);
        ReleaseDC(BAR.get(), dc);
    }
    size.cx.min((r.right - r.left) * 2 / 5) + px(10)
}
fn asking() -> bool { app(|a| !a.questions.is_empty()) }

fn flash(s: &str) {
    app(|a| a.flash = Some((s.to_owned(), Instant::now() + Duration::from_secs(5))));
    unsafe { ShowWindow(BAR.get(), SW_SHOWNOACTIVATE); }
    layout();
}
fn unflash() { if app(|a| a.flash.take().is_some()) { layout() } }

/// Make the font and the height for a screen with this scaling.
fn fit(dpi: u32) {
    if SCALE.replace(dpi) == dpi { return }
    let (name, size) = app(|a| (a.cfg.font.clone(), a.cfg.font_size));
    set_font(&name, size);
    layout();
}
/// Move, keeping the bar on a monitor. Without a width it keeps its own, scaled to that monitor.
fn place(x: i32, y: i32, width: Option<i32>) {
    let to = POINT { x, y };
    // The whole monitor, because some people keep the bar on top of the taskbar.
    let a = monitor(to);
    let (r, before, now) = (rect(), SCALE.get(), dpi_at(to));
    // First, so that Windows has nothing left to change when the bar gets there.
    fit(now);
    let width = width.unwrap_or(crate::place::rescale(r.right - r.left, before, now));
    let r = rect();
    let (w, h) = (width.clamp(px(120), (a.right - a.left).max(px(120))), r.bottom - r.top);
    unsafe { SetWindowPos(BAR.get(), null_mut(), x.min(a.right - w).max(a.left), y.min(a.bottom - h).max(a.top), w, h, SWP_NOZORDER | SWP_NOACTIVATE); }
}
fn restore_place(at: Option<Place>) {
    match at {
        Some(p) => place(p.x, p.y, Some(p.width)),
        None => {
            let corner = POINT { x: 0, y: 0 };
            let (a, width) = (work_area(corner), 420 * dpi_at(corner) as i32 / 96);
            place((a.left + a.right - width) / 2, a.top + (a.bottom - a.top) / 4, Some(width))
        }
    }
}
fn save_place() {
    let r = rect();
    let _ = store().change_settings(|s| s.place = Some(Place { x: r.left, y: r.top, width: r.right - r.left }));
}

// ---- coming and going ----

fn activate() {
    unsafe {
        let (bar, front) = (BAR.get(), GetForegroundWindow());
        if front != bar { BEFORE.set(front) }
        if app(|a| a.cfg.chase_cursor) { let p = cursor(); place(p.x, p.y, None) }
        else { let r = rect(); place(r.left, r.top, None) }
        ShowWindow(bar, SW_SHOW);
        SetForegroundWindow(bar);
        wake_edit();
    }
}
fn wake_edit() {
    ACTIVE.set(true);
    opacity();
    unsafe {
        ShowWindow(EDIT.get(), SW_SHOW);
        SetFocus(EDIT.get());
        InvalidateRect(BAR.get(), null(), 0);
    }
    send(EDIT.get(), EM_SETSEL, 0, -1);
}
fn rest() {
    if !ACTIVE.replace(false) { return }
    app(|a| a.history.rewind());
    opacity();
    unsafe {
        ShowWindow(EDIT.get(), SW_HIDE);
        if app(|a| a.cfg.auto_hide && a.flash.is_none() && a.questions.is_empty()) { ShowWindow(BAR.get(), SW_HIDE); }
        InvalidateRect(BAR.get(), null(), 0);
    }
}
fn stack() {
    let z = if app(|a| a.cfg.stay_on_top) { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe { SetWindowPos(BAR.get(), z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
}
/// The taskbar is also always on top, and covers us when clicked. Come back above it, but fight nobody else.
fn above_taskbar() {
    let r = rect();
    unsafe {
        let over = WindowFromPoint(POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 });
        let mut c = [0u16; 32];
        GetClassNameW(GetAncestor(over, GA_ROOT), c.as_mut_ptr(), 32);
        if IsWindowVisible(BAR.get()) != 0 && matches!(unwide(&c).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") { stack() }
    }
}
/// Rest, and give the keyboard back to whoever had it.
fn dismiss() {
    rest();
    unsafe { if GetForegroundWindow() == BAR.get() && IsWindow(BEFORE.get()) != 0 { SetForegroundWindow(BEFORE.get()); } }
}

// ---- doing things ----

/// Lend the engine a copy of what it needs, so it may read the clipboard freely.
fn engine<R>(f: impl FnOnce(&Engine) -> R) -> R {
    let (words, ext) = app(|a| (a.words.clone(), a.cfg.web_extensions.clone()));
    f(&Engine { words: &words, web_extensions: &ext, host: &exec::Real })
}
fn run_word(w: &Word, args: &str, admin: bool) { enqueue(engine(|e| e.word(w, args, admin))) }
fn run_hook(name: &str, args: &str) { if let Some(s) = engine(|e| e.named(name, args)) { enqueue(s) } }

fn post(m: Mail) {
    app(|a| a.mail.push_back(m));
    unsafe { PostMessageW(BAR.get(), MAIL, 0, 0); }
}
fn open_mail() {
    while let Some(m) = app(|a| a.mail.pop_front()) {
        match m {
            Mail::Line(s) => {
                let steps = engine(|e| e.run(&s, false));
                // An answer is shown in the bar, so bring it up.
                if steps.iter().any(|s| matches!(s.action, Action::Answer(_))) { drop_questions(); activate() }
                enqueue(steps);
            }
            Mail::File(f) => new_word_for(&f),
            Mail::ForNotes(s) => notes::insert(&s),
            Mail::Text(s) => {
                let s = s.trim();
                if is_url(s) && !s.contains(char::is_whitespace) {
                    leave(Open::NewWord(Word { name: link_name(s), target: s.into(), ..Default::default() }));
                } else if notes_are_on() {
                    match notes::append(s) { Ok(()) => flash("Added to your notes"), Err(e) => flash(&format!("Could not add that to your notes: {e}")) }
                }
            }
        }
    }
}
fn new_word_for(path: &str) {
    let name: String = PathBuf::from(path).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
        .chars().filter(|c| !c.is_whitespace() && !"[],".contains(*c)).collect();
    leave(Open::NewWord(Word { name, target: path.into(), ..Default::default() }));
}

fn submit(line: &str, remember: bool, admin: bool) {
    let line = line.trim().to_owned();
    unflash();
    let steps = engine(|e| e.run(&line, admin));
    if steps.is_empty() { return }
    if remember { app(|a| a.history.push(&line)); save_history(); }
    let stays = matches!(steps[0].action, Action::Answer(_) | Action::Fail(_) | Action::Ask(..));
    if !stays { set_text(EDIT.get(), ""); rest(); }
    enqueue(steps);
}
/// Ask for a word's input, after any question that is already there.
fn ask(w: Word, admin: bool) {
    app(|a| a.questions.push_back((w, admin)));
    if app(|a| a.questions.len()) == 1 { show_first_question() }
}
fn show_first_question() {
    app(|a| a.history.rewind());
    unflash();
    set_text(EDIT.get(), "");
    layout();
    // Not when we have the keyboard: the bar could jump to the pointer.
    if ACTIVE.get() { wake_edit() } else { activate() }
}
/// Run the word with what was typed, or without input leave it. Then ask the next question, if any.
fn answer(input: &str, admin: bool) {
    let Some((w, always)) = app(|a| a.questions.pop_front()) else { return };
    set_text(EDIT.get(), "");
    let more = asking();
    if more { show_first_question() } else { layout() }
    // The new program may only come forward while we are in front.
    if input.is_empty() { if !more { dismiss() } } else { if !more { rest() } run_word(&w, input, admin || always) }
}
/// The bar is needed for something else.
fn drop_questions() { if app(|a| std::mem::take(&mut a.questions)).front().is_some() { layout() } }

fn enqueue(steps: Vec<Step>) {
    app(|a| {
        let mut at = a.queue.back().map_or_else(Instant::now, |q| q.0.max(Instant::now()));
        for s in steps { at += Duration::from_secs(s.wait as u64); a.queue.push_back((at, s.action)); }
    });
    pump();
}
fn pump() {
    while let Some(a) = app(|a| if a.queue.front().is_some_and(|q| q.0 <= Instant::now()) { a.queue.pop_front() } else { None }) { perform(a.1) }
    unsafe {
        match app(|a| a.queue.front().map(|q| q.0)) {
            Some(t) => { SetTimer(BAR.get(), QUEUE, t.saturating_duration_since(Instant::now()).as_millis() as u32 + 10, None); }
            None => { KillTimer(BAR.get(), QUEUE); }
        }
    }
}
fn perform(action: Action) {
    let result = match action {
        Action::Answer(s) => {
            set_text(EDIT.get(), &s);
            let n = s.encode_utf16().count();
            send(EDIT.get(), EM_SETSEL, n, n as isize);
            Ok(())
        }
        Action::Builtin(b) => { builtin(b); Ok(()) }
        Action::Open { target, params, dir, show, admin, typed } => match (exec::open(&target, &params, &dir, show, admin), typed) {
            (Err(_), Some(line)) => {
                // The whole line may be a path with spaces in it.
                if line.contains(' ') && std::path::Path::new(&line).exists() { exec::open(&line, "", "", show, admin) }
                else {
                    let steps = engine(|e| e.fallback(&line));
                    if matches!(steps[0].action, Action::Fail(_)) { drop_questions(); set_text(EDIT.get(), &line); activate(); }
                    enqueue(steps);
                    Ok(())
                }
            }
            (r, _) => r,
        },
        Action::Copy(s) => {
            let ok = set_clipboard(BAR.get(), &s);
            dismiss();
            if ok { Ok(()) } else { Err("The clipboard is busy; try again".into()) }
        }
        Action::CopyFile(p) => match read(&PathBuf::from(p.trim())) {
            Ok(Some(s)) if set_clipboard(BAR.get(), &s) => Ok(()),
            Ok(Some(_)) => Err("The clipboard is busy; try again".into()),
            _ => Err(format!("Could not read {p}")),
        },
        Action::System(s) => exec::system(BAR.get(), s),
        Action::SetPos(x, y, w) => { place(x, y, w); save_place(); layout(); Ok(()) }
        Action::Calendar => { leave(Open::Calendar); Ok(()) }
        Action::Ask(w, admin) => { ask(*w, admin); Ok(()) }
        Action::Fail(e) => Err(e),
    };
    if let Err(e) = result { flash(&e) }
}
fn builtin(b: Builtin) {
    match b {
        Builtin::Add => leave(Open::NewWord(Word::default())),
        Builtin::Setup => leave(Open::Settings),
        Builtin::Notes => if notes_are_on() { notes::show() },
        Builtin::Help => leave(Open::Help),
        Builtin::Import => import(BAR.get()),
        Builtin::Export => export(BAR.get()),
        Builtin::Hide => { dismiss(); unsafe { ShowWindow(BAR.get(), SW_HIDE); } }
        Builtin::Quit => {
            // Asked to quit again while a question below is still open: show that one.
            if QUITTING.replace(true) { return show_question() }
            let go = notes::save() || confirm(BAR.get(), "Your notes could not be saved. Quit anyway?");
            QUITTING.set(false);
            if go { save_place(); unsafe { DestroyWindow(BAR.get()); } }
        }
        Builtin::Corner => {
            let r = rect();
            let a = work_area(POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 });
            let x = if r.left + r.right < a.left + a.right { a.left } else { a.right - (r.right - r.left) };
            let y = if r.top + r.bottom < a.top + a.bottom { a.top } else { a.bottom - (r.bottom - r.top) };
            place(x, y, None);
            save_place();
        }
        Builtin::SavePos => {
            let r = rect();
            leave(Open::NewWord(Word { name: "place".into(), target: "@setpos@".into(), params: format!("{},{},{}", r.left, r.top, r.right - r.left), notes: "Move the bar here".into(), ..Default::default() }));
        }
    }
}
/// Bring the message that is waiting for an answer to the front.
fn show_question() {
    unsafe {
        let top = GetLastActivePopup(BAR.get());
        if !top.is_null() && top != BAR.get() { SetForegroundWindow(top); }
    }
}
/// The options changed.
fn reload() {
    let cfg = match options() { Ok(c) => c, Err(e) => return flash(&format!("Could not read the options: {e}")) };
    let (notes, hide) = (cfg.notes, cfg.auto_hide);
    let hid = app(|a| std::mem::replace(&mut a.cfg, cfg)).auto_hide;
    apply_config();
    // Only when this option changed, so that a bar put away with `hide` stays away.
    if hide != hid && !ACTIVE.get() && app(|a| a.flash.is_none() && a.questions.is_empty()) {
        unsafe { ShowWindow(BAR.get(), if hide { SW_HIDE } else { SW_SHOWNOACTIVATE }); }
    }
    if !notes && !notes::shut() { flash("Your notes could not be saved, so they stay open") }
}
fn notes_are_on() -> bool {
    let on = app(|a| a.cfg.notes);
    if !on { flash("Notes are off; turn them on in setup") }
    on
}
const PACKS: &str = "Word packs|*.qrs;*.srl|All files|*.*";
fn import(owner: HWND) {
    // An existing SlickRun library is the most likely thing to bring over.
    let theirs = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("SlickRun")).filter(|p| p.exists());
    let Some(p) = pick_file(owner, PACKS, theirs.as_deref(), None) else { return };
    let found = match read(&p) { Ok(t) => words::parse(&t.unwrap_or_default()), Err(e) => return complain(owner, &format!("Could not read that file.\n{e}")) };
    if found.is_empty() { return complain(owner, "There are no words in that file.") }
    let names = words::clashes(&words(), &found);
    let keep = if names.is_empty() { words::Keep::Mine } else { match ask_clash(owner, &names) { Some(k) => k, None => return } };
    let mut parts = Vec::new();
    // Merge with the file: Settings may have changed it a moment ago.
    let done = store().change_words(true, |mine| {
        let r = words::merge(&mine, found, keep);
        parts = vec![(r.added, "added"), (r.replaced, "replaced"), (r.kept, "left as yours"), (r.same, "already here")];
        Ok(r.words)
    });
    match done {
        Err(e) => complain(owner, &format!("Your words could not be saved.\n{e}")),
        Ok(list) => {
            app(|a| a.words = list);
            flash(&format!("Import: {}", parts.iter().filter(|p| p.0 > 0).map(|p| format!("{} {}", p.0, p.1)).collect::<Vec<_>>().join(", ")));
        }
    }
}
fn ask_clash(owner: HWND, names: &[String]) -> Option<words::Keep> {
    let n = names.len();
    let mut list = names.iter().take(12).map(String::as_str).collect::<Vec<_>>().join("\n");
    if n > 12 { list += &format!("\n...and {} more", n - 12) }
    let head = if n == 1 { "1 imported word clashes with yours".into() } else { format!("{n} imported words clash with yours") };
    question(owner, "Import words", &head, &format!("They share a name, or are another version of a word you have:\n\n{list}"), &[
        ("Keep mine\nAdd only the words that do not clash.", words::Keep::Mine),
        ("Use the imported ones\nThey take over those names. Your other names for a word stay.", words::Keep::Theirs),
        ("Keep both\nTyping a shared name will run both words.", words::Keep::Both),
    ])
}
/// Ask a question with answers that need explaining: each has a title, and below it what it does.
fn question<T: Copy>(owner: HWND, title: &str, head: &str, body: &str, answers: &[(&str, T)]) -> Option<T> {
    let (title, head, body) = (wide(title), wide(head), wide(body));
    let labels: Vec<_> = answers.iter().map(|a| wide(a.0)).collect();
    let buttons: Vec<TASKDIALOG_BUTTON> = labels.iter().enumerate().map(|(i, l)| TASKDIALOG_BUTTON { nButtonID: 101 + i as i32, pszButtonText: l.as_ptr() }).collect();
    unsafe {
        let mut c: TASKDIALOGCONFIG = std::mem::zeroed();
        c.cbSize = size_of::<TASKDIALOGCONFIG>() as u32;
        c.hwndParent = owner;
        c.dwFlags = TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION;
        c.dwCommonButtons = TDCBF_CANCEL_BUTTON;
        c.pszWindowTitle = title.as_ptr();
        c.pszMainInstruction = head.as_ptr();
        c.pszContent = body.as_ptr();
        c.cButtons = buttons.len() as u32;
        c.pButtons = buttons.as_ptr();
        c.nDefaultButton = 101;
        let mut pick = 0;
        if TaskDialogIndirect(&c, &mut pick, null_mut(), null_mut()) < 0 { complain(owner, "A question could not be shown, so nothing was changed.") }
        answers.get(usize::try_from(pick - 101).ok()?).map(|a| a.1)
    }
}
/// Keep the notes in a file that someone picks, or in the usual one again.
fn move_notes_now(owner: HWND, usual: bool) {
    let s = store();
    let to = if usual { s.usual_notes_file() } else {
        match pick_place(owner, "Text files|*.txt", "notes.txt", "Where to keep your notes") { Some(p) => p, None => return }
    };
    let failed = |e| complain(owner, &format!("Your notes stay where they are.\n{e}"));
    let (to, there) = match s.look_at(&to) { Ok(found) => found, Err(e) => return failed(e) };
    if s.notes_file().is_ok_and(|now| now == to) { return }
    let take = match s.notes() {
        Err(e) => {
            if !confirm(owner, &format!("Your notes cannot be read now, so they cannot be taken along.\n{e}\n\nUse {} without them?", to.display())) { return }
            Take::Theirs
        }
        Ok(_) if usual => Take::Mine,
        Ok(mine) if there.trim().is_empty() || mine.trim().is_empty() || same_text(&mine, &there) => Take::Both,
        Ok(_) => {
            let answer = question(owner, "Notes", "There are notes in that file already", &to.display().to_string(), &[
                ("Keep both\nAdds your notes to the end of that file.", Take::Both),
                ("Use the notes in that file\nYour notes stay in the file they are in now, but SlickClock no longer shows them.", Take::Theirs),
            ]);
            match answer { Some(t) => t, None => return }
        }
    };
    // Someone can go on typing while a question is open.
    if !notes::save() && take != Take::Theirs { return complain(owner, "Your last changes could not be saved, so your notes stay where they are.") }
    if let Err(e) = s.move_notes(&to, take) { return failed(e) }
    notes::reread();
    reload();
    flash(&if usual { "Your notes are in the usual place again".to_owned() } else { format!("Your notes are now in {}", to.display()) });
}
fn export(owner: HWND) {
    let Some(p) = pick_file(owner, PACKS, None, Some("words.qrs")) else { return };
    match write(&p, &words::serialize(&words())) { Ok(()) => flash("Words exported"), Err(e) => complain(owner, &format!("Could not write that file.\n{e}")) }
}

// ---- windows ----

fn menu(items: &[(usize, &str)], at: POINT) -> usize {
    unsafe {
        let m = CreatePopupMenu();
        for (id, s) in items {
            if s.is_empty() { AppendMenuW(m, MF_SEPARATOR, 0, null()); } else { AppendMenuW(m, MF_STRING, *id, wide(s).as_ptr()); }
        }
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, at.x, at.y, 0, BAR.get(), null());
        DestroyMenu(m);
        r as usize
    }
}
fn main_menu() {
    unsafe { SetForegroundWindow(BAR.get()); }
    let mut items = vec![(1, "Type a command"), (2, "New word..."), (3, "Words..."), (10, "Settings..."), (4, "Notes"), (5, "Calendar"), (0, ""), (6, "Move to corner"), (7, "Hide"), (8, "Help"), (0, ""), (9, "Quit SlickClock")];
    if !app(|a| a.cfg.notes) { items.retain(|i| i.0 != 4) }
    match menu(&items, cursor()) {
        1 => activate(),
        2 => builtin(Builtin::Add),
        3 => leave(Open::Words),
        4 => builtin(Builtin::Notes),
        5 => leave(Open::Calendar),
        6 => builtin(Builtin::Corner),
        7 => builtin(Builtin::Hide),
        8 => builtin(Builtin::Help),
        9 => builtin(Builtin::Quit),
        10 => builtin(Builtin::Setup),
        _ => {}
    }
}
fn below_bar() -> POINT { let r = rect(); POINT { x: r.left + px(STRIPE), y: r.bottom } }
fn choose(list: &[String]) -> Option<usize> {
    if list.is_empty() { flash("No matches"); return None }
    let labels: Vec<String> = list.iter().take(40).map(|s| s.replace('&', "&&").replace('\t', " ")).collect();
    let items: Vec<(usize, &str)> = labels.iter().enumerate().map(|(i, s)| (i + 1, s.as_str())).collect();
    menu(&items, below_bar()).checked_sub(1)
}

fn paint() {
    unsafe {
        let bar = BAR.get();
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(bar, &mut ps);
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(bar, &mut r);
        let n = now();
        let (cfg, cpu, message) = app(|a| (a.cfg.clone(), a.cpu, a.flash.is_some()));
        let (note, prompt, room) = (note(), prompt(), prompt_width());
        FillRect(dc, &r, BRUSH.get());
        let bare = text_only();
        if !bare {
            let accent = CreateSolidBrush(bgr(cfg.accent));
            FillRect(dc, &RECT { right: px(STRIPE), ..r }, accent);
            DeleteObject(accent);
        }
        SetBkMode(dc, TRANSPARENT as _);
        let font = if bare { plain(FONT.get()) } else { FONT.get() };
        let old = SelectObject(dc, font);
        let line = line_height();
        let draw = |s: &str, left: i32, top: i32, right: i32, color: u32| {
            SetTextColor(dc, bgr(color));
            let mut t = RECT { left, top, right, bottom: top + line };
            DrawTextW(dc, wide(s).as_ptr(), -1, &mut t, DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        };
        let (left, right) = (px(STRIPE + 9), r.right - px(6));
        if let Some(s) = &prompt { draw(s, left, px(6), left + room - px(10), cfg.accent) }
        if !ACTIVE.get() {
            // A question that waits shows what was typed so far.
            let s = if prompt.is_some() { text(EDIT.get()) } else { idle::render(&cfg.idle, &n, |k| exec::fact(k, cpu)) };
            draw(&s, left + room, px(6), right, cfg.text);
        }
        if let Some(s) = note { draw(&s, left, line + px(10), right, if message { cfg.accent } else { cfg.text }) }
        SelectObject(dc, old);
        if bare { DeleteObject(font); }
        EndPaint(bar, &ps);
    }
}

unsafe extern "system" fn bar_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if BAR.get().is_null() { return DefWindowProcW(h, m, w, l) }
    match m {
        WM_PAINT => paint(),
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => {
            let (t, b) = app(|a| (a.cfg.text, a.cfg.background));
            SetTextColor(w as HDC, bgr(t));
            SetBkColor(w as HDC, bgr(b));
            return BRUSH.get() as isize;
        }
        WM_HOTKEY if w == 1 => if ACTIVE.get() && GetForegroundWindow() == h { dismiss() } else { activate() },
        WM_HOTKEY => notes::show(),
        WAKE => activate(),
        MAIL => open_mail(),
        RELOAD if w == 1 => match store().words() {
            Ok(list) => app(|a| a.words = list),
            Err(e) => flash(&format!("Could not read the words: {e}")),
        },
        RELOAD => reload(),
        MOVE_NOTES => move_notes_now(l as HWND, w == 1),
        WM_COPYDATA => {
            let d = &*(l as *const COPYDATASTRUCT);
            if d.dwData != LINE || d.lpData.is_null() || d.cbData > 64 * 1024 { return 0 }
            let s = unwide(std::slice::from_raw_parts(d.lpData as *const u16, d.cbData as usize / 2));
            post(Mail::Line(s));
            return 1;
        }
        WM_ACTIVATE => if w & 0xFFFF == 0 { rest() } else { wake_edit() },
        WM_LBUTTONDOWN => activate(),
        WM_RBUTTONUP | WM_NCRBUTTONUP | WM_CONTEXTMENU => main_menu(),
        WM_TIMER if w == QUEUE => pump(),
        WM_TIMER => {
            let mut last = app(|a| a.cpu_last);
            let busy = exec::cpu(&mut last);
            let over = app(|a| { a.cpu_last = last; a.cpu = busy; a.flash.as_ref().is_some_and(|f| f.1 <= Instant::now()) });
            if over {
                unflash();
                if !ACTIVE.get() && app(|a| a.cfg.auto_hide && a.questions.is_empty()) { ShowWindow(h, SW_HIDE); }
            }
            if app(|a| a.cfg.stay_on_top) { above_taskbar() }
            if !ACTIVE.get() { InvalidateRect(h, null(), 0); }
        }
        WM_NCHITTEST if !app(|a| a.cfg.locked) => {
            let (x, r) = ((l & 0xFFFF) as i16 as i32, rect());
            return (if x < r.left + px(STRIPE) { HTCAPTION } else if x >= r.right - px(6) { HTRIGHT } else { HTCLIENT }) as isize;
        }
        WM_GETMINMAXINFO => (*(l as *mut MINMAXINFO)).ptMinTrackSize.x = px(120),
        WM_SIZE => layout(),
        // Dragged to another screen, or the scaling of this one was changed. `place` has already done it.
        WM_DPICHANGED => if (w & 0xFFFF) as u32 != SCALE.get() {
            let to = &*(l as *const RECT);
            fit((w & 0xFFFF) as u32);
            let r = rect();
            SetWindowPos(h, null_mut(), to.left, to.top, to.right - to.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        WM_EXITSIZEMOVE => save_place(),
        WM_DISPLAYCHANGE => {
            let r = rect();
            place(r.left, r.top, None);
            run_hook("_displaychange", &format!("{}x{}", l & 0xFFFF, l >> 16 & 0xFFFF));
        }
        WM_DROPFILES => {
            let mut b = [0u16; 4096];
            DragQueryFileW(w as HDROP, 0, b.as_mut_ptr(), b.len() as u32);
            DragFinish(w as HDROP);
            new_word_for(&unwide(&b));
        }
        // Tapping Alt would open a menu we do not have, leaving the bar deaf until the next key.
        WM_SYSCOMMAND if w & 0xFFF0 == SC_KEYMENU as usize => {}
        // Alt+F4 puts the bar away; `quit` closes the program.
        WM_SYSCOMMAND if w & 0xFFF0 == SC_CLOSE as usize => dismiss(),
        WM_CLOSE => builtin(Builtin::Quit),
        WM_SETTINGCHANGE => {
            // Compare up to the first difference, so that a shorter name is never read past its end.
            if l != 0 && wide("Environment").iter().enumerate().all(|(i, c)| *(l as *const u16).add(i) == *c) { exec::refresh_environment() }
        }
        WM_ENDSESSION if w != 0 => { notes::save(); save_place() }
        WM_DESTROY => { RevokeDragDrop(h); PostQuitMessage(0) }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

/// The selection, in characters.
fn caret(t: &str) -> (usize, usize) {
    let (mut a, mut b) = (0u32, 0u32);
    send(EDIT.get(), EM_GETSEL, &mut a as *mut u32 as usize, &mut b as *mut u32 as isize);
    let chars = |units: u32| { let mut n = 0; t.chars().take_while(|c| { n += c.len_utf16(); n <= units as usize }).count() };
    (chars(a), chars(b))
}
fn put(t: &str, from: usize, to: usize) {
    let units = |n: usize| t.chars().take(n).map(char::len_utf16).sum::<usize>();
    if text(EDIT.get()) != t { set_text(EDIT.get(), t) }
    send(EDIT.get(), EM_SETSEL, units(from), units(to) as isize);
}
fn put_end(t: &str) { let n = t.chars().count(); put(t, n, n) }

fn paste() {
    let s = clipboard().split(['\r', '\n', '\t']).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    app(|a| a.history.rewind());
    send(EDIT.get(), EM_REPLACESEL, 1, wide(&s).as_ptr() as isize);
}

fn autocomplete() {
    if asking() { return }
    let typed = text(EDIT.get());
    let n = typed.chars().count();
    if caret(&typed) != (n, n) { return }
    if let Some(full) = app(|a| complete::suggest(&typed, a.cfg.suggest, &a.history, &a.words, exec::complete_path)) { put(&full, n, full.chars().count()) }
}

/// Returns true if the key was ours.
fn key(k: u16) -> bool {
    let e = EDIT.get();
    let (ctrl, alt, shift) = (down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT));
    let t = text(e);
    // Where these keys are depends on the keyboard. AltGr arrives as Ctrl+Alt and must keep typing characters.
    if ctrl && !alt {
        let is = |c: char| unsafe {
            let s = VkKeyScanW(c as u16);
            s != -1 && (s & 0xFF) as u16 == k && s >> 8 & 7 == shift as i16
        };
        if is('/') { put_end(&t.replace('\\', "/")); return true }
        if is('\\') { put_end(&t.replace('/', "\\")); return true }
    }
    if asking() {
        match k {
            VK_RETURN => { let t = t.trim(); if !t.is_empty() { answer(t, ctrl && shift) } return true }
            VK_ESCAPE if t.is_empty() => { answer("", false); return true }
            // These are about commands, and this is not one.
            VK_UP | VK_DOWN | VK_F3 => return true,
            VK_DELETE if ctrl => return true,
            VK_F | VK_M | VK_S if alt && !ctrl => return true,
            _ => {}
        }
    }
    match k {
        VK_RETURN if alt => {
            // Alt+Enter hands the line to the `_a` word.
            match engine(|x| x.named("_a", t.trim())) {
                Some(s) => { set_text(e, ""); rest(); enqueue(s) }
                None => flash("Make a word called _a to use Alt+Enter"),
            }
        }
        VK_RETURN if ctrl && shift => submit(&t, true, true),
        VK_RETURN if ctrl => {
            let t = t.trim();
            if !t.is_empty() { submit(&if t.contains(['.', ' ']) { t.to_owned() } else { format!("https://www.{t}.com") }, true, false) }
        }
        VK_RETURN => submit(&t, !shift, false),
        VK_ESCAPE => if t.is_empty() { dismiss() } else { set_text(e, ""); unflash(); app(|a| a.history.rewind()) },
        VK_UP | VK_F3 => {
            // Leave out a suggestion that is showing; only the typed part counts.
            let typed: String = t.chars().take(caret(&t).0).collect();
            if let Some(s) = app(|a| a.history.older(&typed).map(str::to_owned)) { put_end(&s) }
        }
        VK_DOWN => if let Some(s) = app(|a| a.history.newer().map(str::to_owned)) { put_end(&s) },
        VK_TAB | VK_RIGHT | VK_LEFT if k == VK_TAB || (ctrl && !shift) => {
            let (a, b) = caret(&t);
            let n = t.chars().count();
            // While a suggestion is showing, step through it and leave the rest suggested.
            if (k == VK_TAB && shift) || k == VK_LEFT { let p = complete::prev_stop(&t, a); put(&t, p, p) }
            else { let p = complete::next_stop(&t, a); if a != b { put(&t, p, n) } else { put(&t, p, p) } }
        }
        VK_DELETE if ctrl && shift => { app(|a| a.history.clear()); save_history(); set_text(e, ""); flash("History cleared") }
        VK_DELETE if ctrl => { app(|a| a.history.remove(&t)); save_history(); set_text(e, "") }
        VK_F1 => { rest(); leave(Open::Help) }
        VK_A if ctrl && !alt => put(&t, 0, t.chars().count()),
        VK_C if ctrl && !alt && t.starts_with('=') && { let c = caret(&t); c.0 == c.1 } => { set_clipboard(BAR.get(), &t[1..]); }
        VK_T if ctrl && !alt => put_end(&complete::transpose(&t)),
        VK_K if ctrl && !alt => put_end(&engine(|x| x.expand_vars(&t))),
        VK_I | VK_F if ctrl && !alt => if let Some(p) = pick_file(BAR.get(), "All files|*.*", None, None) {
            let p = p.to_string_lossy().into_owned();
            let p = wide(&if p.contains(' ') { format!("\"{p}\"") } else { p });
            send(e, EM_REPLACESEL, 1, p.as_ptr() as isize);
        },
        VK_F | VK_M if alt && !ctrl => {
            let list: Vec<String> = if k == VK_M && t.is_empty() { complete::names(&words()).into_iter().map(str::to_owned).collect() }
                else { app(|a| complete::matches(&t, shift || k == VK_M, &a.history, &a.words).into_iter().map(str::to_owned).collect()) };
            if let Some(i) = choose(&list) { put_end(&list[i]) }
        }
        VK_S if alt && !ctrl => {
            let list = exec::start_menu(&t);
            if let Some(i) = choose(&list.iter().map(|x| x.0.clone()).collect::<Vec<_>>()) { submit(&format!("\"{}\"", list[i].1), false, false) }
        }
        _ => return false,
    }
    true
}

unsafe extern "system" fn edit_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // Ctrl+V, Shift+Insert and the like. The control alone would stop at the first line break.
        WM_PASTE => { paste(); return 0 }
        WM_CHAR if w == 22 => { paste(); return 0 }
        WM_KEYDOWN if w as u16 == VK_INSERT && down(VK_SHIFT) => { paste(); return 0 }
        WM_KEYDOWN | WM_SYSKEYDOWN => if key(w as u16) { return 0 },
        // Characters belonging to keys handled above; the control would beep at them.
        WM_CHAR if w < 32 && !matches!(w, 3 | 8 | 22 | 24 | 26) || w == 127 => return 0,
        WM_CHAR if w == 3 && text(h).starts_with('=') && { let c = caret(&text(h)); c.0 == c.1 } => return 0,
        WM_SYSCHAR if w != 32 => return 0,
        WM_CHAR => {
            let r = CallWindowProcW(EDIT_PROC.get(), h, m, w, l);
            app(|a| a.history.rewind());
            if w >= 32 { autocomplete() }
            return r;
        }
        WM_CONTEXTMENU => { main_menu(); return 0 }
        _ => {}
    }
    CallWindowProcW(EDIT_PROC.get(), h, m, w, l)
}
