//! The bar itself. Rule for this file: never call Windows from inside `app(..)`, because Windows may
//! call straight back into our window procedures, which borrow the same state.
mod drop;
mod exec;
mod notes;
mod sound;
mod standalone;
mod util;

use crate::{
    complete,
    config::{self, Config},
    engine::*,
    history::History,
    idle,
    store::{read, same_text, write, HistorySaver, Place, Store, Take},
    words::{self, Word},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    path::PathBuf,
    ptr::{null, null_mut},
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
/// Put this text on the clipboard. False if the clipboard is busy.
pub use util::set_clipboard;
use util::*;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        DataExchange::{
            AddClipboardFormatListener, GetClipboardOwner, RemoveClipboardFormatListener,
            COPYDATASTRUCT,
        },
        Environment::GetCommandLineW,
        LibraryLoader::GetModuleHandleW,
        Ole::*,
        SystemInformation::GetTickCount,
        Threading::{
            CreateMutexW, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
            QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::{Controls::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

use crate::folder::Folders;

/// Things that arrive from other programs, handled once those programs are no longer waiting for us.
enum Mail {
    Line(String),
    File(String),
    Text(String),
    ForNotes(String),
}

/// Something that is being opened on another thread.
struct Opening {
    came: std::sync::mpsc::Receiver<exec::Outcome>,
    word: Option<Box<Word>>,
    from: Option<String>,
    /// When it started, by the clock of `GetTickCount`, and the window that was in front.
    since: u32,
    front: HWND,
}

#[derive(Default)]
struct App {
    mail: VecDeque<Mail>,
    cfg: Config,
    /// Shared, so that a command need not copy them all. A change puts a new list here.
    words: Rc<Vec<Word>>,
    history: History,
    /// What is still to be done, and the line in the history that asked for it.
    queue: crate::queue::Queue<(Action, Option<String>)>,
    opening: Option<Opening>,
    /// A word that could not open its target, and why, until it has been asked about.
    broken: Option<(Word, String)>,
    /// A message under the bar, and when to take it down.
    flash: Option<(String, Instant)>,
    /// Until when the stripe and background stay highlighted.
    glow: Option<Instant>,
    /// Words that need input, who to run them as, and their line in the history. The bar asks for
    /// the first one.
    questions: VecDeque<(Word, RunAs, Option<String>)>,
    cpu_last: (u64, u64),
    /// None until a whole second was measured.
    cpu: Option<u64>,
    /// How many ticks ago that was read.
    cpu_age: u32,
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
    static FOLDERS: RefCell<Folders> = RefCell::default();
    static WITHIN: RefCell<Option<Within>> = const { RefCell::new(None) };
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    /// The question about a broken word is open.
    static FIXING: Cell<bool> = const { Cell::new(false) };
    /// The thread that watches the keys, and its id.
    static WATCH: RefCell<Option<(u32, std::thread::JoinHandle<()>)>> = const { RefCell::new(None) };
    /// The key the hook took and that is still down, so that holding it does not repeat.
    static HELD: Cell<u32> = const { Cell::new(0) };
    /// The mark of the clipboard text now, so that a format-only update does not flash. None if we did not look.
    static CLIP: Cell<Option<idle::Mark>> = const { Cell::new(None) };
    /// The idle text on the screen. None if the bar shows something else, or only a part of it was drawn.
    static DRAWN: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with_borrow_mut(f)
}
fn icon() -> HICON {
    ICON.get()
}
fn alone() -> bool {
    WITHIN.with_borrow(Option::is_none)
}
fn name() -> &'static str {
    if alone() {
        "Blurt"
    } else {
        "SlickClock"
    }
}
/// SlickClock supplies its own settings, help and calendar when hosting the bar.
fn leave(what: Open) {
    if alone() {
        standalone::open(what)
    } else {
        WITHIN.with_borrow(|w| (w.as_ref().unwrap().open)(what))
    }
}
fn looks() -> Looks {
    WITHIN.with_borrow(|w| w.as_ref().map_or_else(standalone::looks, |w| (w.looks)()))
}
fn words() -> Rc<Vec<Word>> {
    app(|a| a.words.clone())
}

static HISTORY: HistorySaver = HistorySaver::new();
/// How long a program may wait for the history. Most disks need less, and then the line is safe before it starts.
const PATIENCE: Duration = Duration::from_millis(50);
const UNSAVED: u32 = WM_APP + 10;
const WAKE: u32 = WM_APP + 2;
const MAIL: u32 = WM_APP + 3;
const RELOAD: u32 = WM_APP + 4;
const MOVE_NOTES: u32 = WM_APP + 5;
const BROKEN: u32 = WM_APP + 6;
const CLEAR_HISTORY: u32 = WM_APP + 7;
const CHIME: u32 = WM_APP + 8;
const FOLDER: u32 = WM_APP + 9;
/// The bar's window class, for programs that need to find it.
pub const BAR_CLASS: &str = "BlurtBar";
/// Something was opened on another thread, or not. Also the timer that looks again.
const OPENED: u32 = WM_APP + 11;
/// Marks a WM_COPYDATA message as a command line from another thread.
const LINE: usize = 0x424C_5254;
const TICK: usize = 1;
/// How many ticks the bar shows the same processor load.
const CPU_EVERY: u32 = 3;
const QUEUE: usize = 2;
const STRIPE: i32 = 9;
const PULSE: usize = 5;
/// How long the bar stays highlighted after the chime or a clipboard change.
const PULSE_MS: u32 = 700;

/// Whatever follows the program name, quotes and all.
pub fn command_line() -> String {
    unsafe {
        let raw = GetCommandLineW();
        let raw = std::slice::from_raw_parts(raw, (0..).take_while(|i| *raw.add(*i) != 0).count());
        split_command(&String::from_utf16_lossy(raw)).1
    }
}

fn other_bar() -> HWND {
    unsafe { FindWindowW(wide(BAR_CLASS).as_ptr(), null()) }
}

/// Give the line to a bar that is already open, or bring that bar up if the line is empty.
/// False if there is none.
pub fn hand_over(line: &str) -> bool {
    let other = other_bar();
    if other.is_null() {
        return false;
    }
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        if line.is_empty() {
            PostMessageW(other, WAKE, 0, 0);
        } else {
            let w = wide(line);
            let d = COPYDATASTRUCT {
                dwData: LINE,
                cbData: (w.len() * 2) as u32,
                lpData: w.as_ptr() as *mut _,
            };
            SendMessageTimeoutW(
                other,
                WM_COPYDATA,
                0,
                &d as *const _ as isize,
                SMTO_ABORTIFHUNG,
                5000,
                null_mut(),
            );
        }
    }
    true
}

/// Where everything is kept.
pub fn store() -> Store {
    Store::new(app_data().join("SlickClock"))
}
fn app_data() -> PathBuf {
    std::env::var_os("APPDATA").map_or_else(exe_dir, PathBuf::from)
}

/// Copy what older versions left behind, the first time. Nothing else may use the files before this.
pub fn bring_over() -> std::io::Result<()> {
    migrate(true)
}
fn migrate(combined: bool) -> std::io::Result<()> {
    // Beside the program if `blurt.ini` is there, which made Blurt portable.
    let here = exe_dir();
    store().initialise(
        &if here.join("blurt.ini").exists() {
            here
        } else {
            app_data().join("Blurt")
        },
        combined,
    )
}

/// The options as they are in the file, or the usual ones if there is no file yet.
pub fn options() -> std::io::Result<Config> {
    Ok(store().settings()?.options)
}

/// Change one option in the file, and have the open bar, if there is one, use it at once.
pub fn set_option(key: &str, value: &str) -> std::io::Result<()> {
    store().change_settings(|s| s.options.set(key, value))?;
    refresh(0);
    Ok(())
}
/// Have the open bar read its options (0) or words (1) again.
fn refresh(what: WPARAM) {
    let bar = other_bar();
    if !bar.is_null() {
        unsafe {
            PostMessageW(bar, RELOAD, what, 0);
        }
    }
}

/// Change, add or remove one word in the file, as `words::change` does, and have the open bar use it at
/// once. An error of the kind `NotFound` means that `old` is not there any more.
pub fn change_word(old: Option<&Word>, new: Option<Word>) -> std::io::Result<()> {
    // Such changes come a few letters at a time, so keep the words as they were before the first.
    static KEPT: AtomicBool = AtomicBool::new(false);
    store().change_words(!KEPT.load(Ordering::Relaxed), |list| {
        words::change(list, old, new).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "The word was changed elsewhere.",
            )
        })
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
        dark: false,
        high_contrast: false,
        window: 0,
        card: 0,
        line: 0,
        text: 0,
        dim: 0,
        control: 0,
        control_text: 0,
        edge: 0,
        under: 0,
        hover: 0,
        accent: 0,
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
    /// A word that is there already, to change it.
    EditWord(Word),
    Calendar,
}

/// Let someone pick a program or document for a word. `owner` cannot be used meanwhile.
pub fn pick_target(owner: HWND) -> Option<PathBuf> {
    pick_file(owner, "All files|*.*", None, None)
}

/// Pick an open window and give back the program's path. The menu works with the keyboard.
pub fn pick_running(owner: HWND) -> Result<Option<PathBuf>, String> {
    let list = open_programs();
    if list.is_empty() {
        return Err("There are no open programs to pick.".into());
    }
    let labels: Vec<String> = list
        .iter()
        .map(|(title, path)| {
            let name = path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "path unknown".into());
            format!("{} ({name})", title.replace('&', "&&"))
        })
        .collect();
    let items: Vec<(usize, &str)> = labels
        .iter()
        .enumerate()
        .map(|(i, s)| (i + 1, s.as_str()))
        .collect();
    let Some(i) = menu_at(owner, &items).checked_sub(1) else {
        return Ok(None);
    };
    match &list[i].1 {
        Some(path) => Ok(Some(path.clone())),
        None => Err("That program's path cannot be read. It may be running as administrator, or it may be a Store app.".into()),
    }
}

fn open_programs() -> Vec<(String, Option<PathBuf>)> {
    unsafe extern "system" fn each(h: HWND, list: LPARAM) -> BOOL {
        if IsWindowVisible(h) == 0 {
            return 1;
        }
        let mut title = [0u16; 256];
        let n = GetWindowTextW(h, title.as_mut_ptr(), title.len() as i32);
        if n == 0 {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            return 1;
        }
        let path = program_path(pid);
        (*(list as *mut Vec<(String, Option<PathBuf>)>)).push((unwide(&title), path));
        1
    }
    let mut list = Vec::new();
    unsafe {
        EnumWindows(Some(each), &mut list as *mut _ as isize);
    }
    list.sort_by_key(|a: &(String, Option<PathBuf>)| a.0.to_lowercase());
    list.dedup_by(|a, b| a.1.is_some() && a.1 == b.1);
    list
}

fn program_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(process);
        let path = PathBuf::from(unwide(&buf[..n as usize]));
        // Store apps show in a shared host, which would not start them again.
        let host = path
            .file_name()
            .is_some_and(|f| f.eq_ignore_ascii_case("ApplicationFrameHost.exe"));
        (ok != 0 && !host).then_some(path)
    }
}

fn menu_at(owner: HWND, items: &[(usize, &str)]) -> usize {
    unsafe {
        let m = CreatePopupMenu();
        for (id, s) in items {
            AppendMenuW(m, MF_STRING, *id, wide(s).as_ptr());
        }
        SetForegroundWindow(owner);
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        let pick = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_NONOTIFY,
            at.x,
            at.y,
            0,
            owner,
            null(),
        );
        DestroyMenu(m);
        pick as usize
    }
}

/// Have the open bar ask where to keep the notes, or put them in the usual place again. `owner` cannot be used while
/// it asks something.
pub fn move_notes(owner: HWND, usual: bool) {
    let bar = other_bar();
    if !bar.is_null() {
        unsafe {
            PostMessageW(bar, MOVE_NOTES, usual as usize, owner as isize);
        }
    }
}

/// Have the open bar show that the hourly chime sounded. False if there is none.
pub fn chime() -> bool {
    let bar = other_bar();
    if bar.is_null() {
        return false;
    }
    unsafe { PostMessageW(bar, CHIME, 0, 0) != 0 }
}

/// Forget what was typed. The open bar, if there is one, holds the history in memory and has to drop it too.
pub fn clear_history() -> std::io::Result<()> {
    HISTORY.now(&store(), "")?;
    let bar = other_bar();
    if !bar.is_null() {
        unsafe {
            PostMessageW(bar, CLEAR_HISTORY, 0, 0);
        }
    }
    Ok(())
}

/// Put SlickClock's sound events in Windows Sound settings, if they are not there yet.
pub fn register_sounds() {
    sound::register()
}
/// The hourly chime: the sound chosen in Windows, or the usual beep if none is.
pub fn hourly_chime() {
    sound::chime()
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
    start(Some(within), String::new())
}

pub fn standalone() -> std::process::ExitCode {
    use std::process::ExitCode;
    let line = command_line();
    if hand_over(&line) {
        return ExitCode::SUCCESS;
    }
    if let Err(e) = migrate(false) {
        complain(null_mut(), &format!("Could not load Blurt settings.\n{e}"));
        return ExitCode::FAILURE;
    }
    match start(None, line) {
        End::Quit => ExitCode::SUCCESS,
        End::Taken | End::Failed => ExitCode::FAILURE,
    }
}

fn start(within: Option<Within>, line: String) -> End {
    unsafe {
        // All versions of Blurt and SlickClock share a single bar and its hotkeys.
        let once = CreateMutexW(null(), 0, wide("BlurtSingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(once);
            return End::Taken;
        }
        let ole = OleInitialize(null_mut()) >= 0;
        ICON.set(
            within
                .as_ref()
                .map_or_else(|| LoadIconW(null_mut(), IDI_APPLICATION), |w| w.icon),
        );
        WITHIN.set(within);
        let end = session(line);
        for h in [FONT.replace(null_mut()), BRUSH.replace(null_mut())] {
            if !h.is_null() {
                DeleteObject(h);
            }
        }
        if ole {
            OleUninitialize()
        }
        CloseHandle(once);
        end
    }
}

fn session(line: String) -> End {
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: 8,
            dwICC: ICC_STANDARD_CLASSES | ICC_DATE_CLASSES,
        });
        let at = match load() {
            Ok(at) => at,
            Err(e) => {
                complain(null_mut(), &format!("The command bar could not read its files, so it stopped rather than overwrite them.\n\n{e}"));
                return End::Failed;
            }
        };
        sound::register();
        register(BAR_CLASS, Some(bar_proc), icon(), null_mut());
        let bar = create(
            alt_tab_ex(app(|a| a.cfg.allow_alt_tab)) | WS_EX_LAYERED | WS_EX_ACCEPTFILES,
            BAR_CLASS,
            name(),
            WS_POPUP | WS_CLIPCHILDREN,
            [0, 0, px(420), px(34)],
            null_mut(),
            0,
        );
        let edit = create(
            0,
            "EDIT",
            "",
            WS_CHILD | ES_AUTOHSCROLL as u32,
            [0; 4],
            bar,
            1,
        );
        send(edit, EM_SETLIMITTEXT, 8000, 0);
        BAR.set(bar);
        EDIT.set(edit);
        let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize);
        EDIT_PROC.set(std::mem::transmute::<isize, WNDPROC>(old));

        restore_place(at);
        apply_config();
        drop::accept(bar, false);
        AddClipboardFormatListener(bar);
        SetTimer(bar, TICK, 1000, None);
        // A message shows it by itself.
        if app(|a| !a.cfg.auto_hide) {
            ShowWindow(bar, SW_SHOWNOACTIVATE);
        }
        stack();
        run_hook("_startup", "");
        if !line.is_empty() {
            post(Mail::Line(line));
        }

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if alone() && standalone::dialog_message(&m) {
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        // The program may live on without us, so take the other windows along while OLE is still there.
        for h in our_windows() {
            DestroyWindow(h);
        }
    }
    End::Quit
}

/// The notes, a question and the like: every window of ours on this thread.
fn our_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, list: LPARAM) -> BOOL {
        let mut c = [0u16; 32];
        GetClassNameW(h, c.as_mut_ptr(), 32);
        if unwide(&c).starts_with("Blurt") {
            (*(list as *mut Vec<HWND>)).push(h)
        }
        1
    }
    let mut list = Vec::new();
    unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(each),
            &mut list as *mut _ as isize,
        );
    }
    list
}

/// Read the files, and say where the bar was.
fn load() -> std::io::Result<Option<Place>> {
    let store = store();
    let (settings, words, history) = (
        store.settings()?,
        store.words()?,
        History::load(&store.history()?),
    );
    app(|a| {
        a.cfg = settings.options;
        a.words = words.into();
        a.history = history
    });
    Ok(settings.place)
}

fn save_history() {
    let t = app(|a| a.history.dump());
    if HISTORY.now(&store(), &t).is_err() {
        unsaved()
    }
}
/// Do not wait long for a slow disk: what was typed should start at once.
fn save_history_later() {
    let (t, bar) = (app(|a| a.history.dump()), BAR.get() as usize);
    HISTORY.later(&store(), t, move || unsafe {
        PostMessageW(bar as HWND, UNSAVED, 0, 0);
    });
}
fn unsaved() {
    flash("History could not be saved")
}

// ---- looks and place ----

fn bgr(c: u32) -> COLORREF {
    (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF
}

fn set_font(name: &str, size: i32) {
    let old = FONT.replace(font(name, size));
    send(EDIT.get(), WM_SETFONT, FONT.get() as usize, 1);
    // Setting the font adds margins; without them, typed and idle text line up.
    send(
        EDIT.get(),
        EM_SETMARGINS,
        (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
        0,
    );
    if !old.is_null() {
        unsafe {
            DeleteObject(old);
        }
    }
}
fn apply_config() {
    let c = app(|a| a.cfg.clone());
    unsafe {
        set_font(&c.font, c.font_size);
        let b = BRUSH.replace(CreateSolidBrush(bgr(c.background)));
        if !b.is_null() {
            DeleteObject(b);
        }
        stack();
        opacity();
        alt_tab();

        let bar = BAR.get();
        let bind = |id: i32, wanted: &str, spare: &dyn Fn(u32) -> u32| -> Option<String> {
            UnregisterHotKey(bar, id);
            let (mods, key) = config::hotkey(wanted)?;
            if RegisterHotKey(bar, id, mods | MOD_NOREPEAT, key) != 0 {
                return Some(wanted.into());
            }
            if c.take_hotkey {
                return None;
            }
            [spare(mods), mods | config::SHIFT]
                .into_iter()
                .find(|m| RegisterHotKey(bar, id, m | MOD_NOREPEAT, key) != 0)
                .map(|m| {
                    let names = [
                        (config::WIN, "Win+"),
                        (config::CTRL, "Ctrl+"),
                        (config::ALT, "Alt+"),
                        (config::SHIFT, "Shift+"),
                    ];
                    names
                        .iter()
                        .filter(|n| m & n.0 != 0)
                        .map(|n| n.1)
                        .collect::<String>()
                        + wanted.rsplit('+').next().unwrap_or("").trim()
                })
        };
        let main = bind(1, &c.hotkey, &|_| config::ALT);
        let notes = bind(2, if c.notes { &c.notes_hotkey } else { "" }, &|_| {
            config::WIN | config::SHIFT
        });
        let hook_bar = hook_hotkey(c.take_hotkey, main.is_none(), &c.hotkey);
        let hook_notes = hook_hotkey(
            c.take_hotkey && c.notes,
            notes.is_none() && c.notes,
            &c.notes_hotkey,
        );
        HOOK_BAR.store(packed(hook_bar), Ordering::Relaxed);
        HOOK_NOTES.store(packed(hook_notes), Ordering::Relaxed);
        watch_keys(hook_bar.is_some() || hook_notes.is_some());
        if hook_bar.is_some() {
            flash(&format!("Watching for {}", c.hotkey))
        } else if main.is_none() {
            flash(&format!(
                "Hotkey {} is not available; change it in setup",
                c.hotkey
            ))
        } else if main.as_deref() != Some(&c.hotkey) {
            flash(&format!(
                "{} is taken, so use {}",
                c.hotkey,
                main.as_deref().unwrap_or("")
            ))
        }
    }
    layout();
}
/// Only the text shows. Not while there is a message, question, or highlight.
fn text_only() -> bool {
    !ACTIVE.get()
        && app(|a| {
            a.cfg.text_only && a.flash.is_none() && a.questions.is_empty() && a.glow.is_none()
        })
}
/// Clicks pass through. Not while there is a message or question, or the bar is in use.
fn ghost() -> bool {
    !ACTIVE.get() && app(|a| a.cfg.ghost && a.flash.is_none() && a.questions.is_empty())
}
fn opacity() {
    let (c, back) = app(|a| {
        (
            if ACTIVE.get() {
                a.cfg.opacity
            } else {
                a.cfg.idle_opacity
            },
            a.cfg.background,
        )
    });
    // Windows leaves out every pixel of this color, and clicks there go to what is behind.
    let how = if text_only() {
        LWA_ALPHA | LWA_COLORKEY
    } else {
        LWA_ALPHA
    };
    unsafe {
        SetLayeredWindowAttributes(BAR.get(), bgr(back), (c as u32 * 255 / 100) as u8, how);
    }
    through();
}
/// Let clicks through the idle bar, or take them again.
fn through() {
    let bar = BAR.get();
    if bar.is_null() {
        return;
    }
    let wanted = ghost();
    unsafe {
        let style = GetWindowLongW(bar, GWL_EXSTYLE);
        let next = if wanted {
            style | WS_EX_TRANSPARENT as i32
        } else {
            style & !(WS_EX_TRANSPARENT as i32)
        };
        if next == style {
            return;
        }
        SetWindowLongW(bar, GWL_EXSTYLE, next);
        // The new style is used after this.
        SetWindowPos(
            bar,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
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
fn rect() -> RECT {
    unsafe {
        let mut r = std::mem::zeroed();
        GetWindowRect(BAR.get(), &mut r);
        r
    }
}

fn layout() {
    let (r, line) = (rect(), line_height());
    let row = line + px(12);
    let h = if note().is_some() {
        row + line + px(4)
    } else {
        row
    };
    let w = r.right - r.left;
    let left = px(STRIPE + 9) + prompt_width();
    unsafe {
        MoveWindow(EDIT.get(), left, px(6), w - left - px(9), line, 1);
        if r.bottom - r.top != h {
            SetWindowPos(
                BAR.get(),
                null_mut(),
                0,
                0,
                w,
                h,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        InvalidateRect(BAR.get(), null(), 0);
    }
    // A message or question may have come or gone.
    opacity();
}
/// What the line below the bar says, if it is there: a message, or else what the word is for.
fn note() -> Option<String> {
    app(|a| match (&a.flash, a.questions.front()) {
        (Some(f), _) => Some(f.0.clone()),
        (None, Some((w, ..))) if w.notes.trim().is_empty() => {
            Some("Type the rest, then press Enter".into())
        }
        (None, Some((w, ..))) => Some(w.notes.clone()),
        (None, None) => None,
    })
}
/// The name of the word that needs input, in front of where it is typed.
fn prompt() -> Option<String> {
    app(|a| {
        a.questions
            .front()
            .map(|(w, ..)| w.aliases().next().unwrap_or("").to_owned())
    })
}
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
fn asking() -> bool {
    app(|a| !a.questions.is_empty())
}

fn flash(s: &str) {
    flash_for(s, Duration::from_secs(5))
}
fn flash_for(s: &str, how_long: Duration) {
    app(|a| a.flash = Some((s.to_owned(), Instant::now() + how_long)));
    unsafe {
        ShowWindow(BAR.get(), SW_SHOWNOACTIVATE);
    }
    layout();
}
fn unflash() {
    if app(|a| a.flash.take().is_some()) {
        layout()
    }
}

/// Mix two `0xRRGGBB` colors, half each.
fn mix(a: u32, b: u32) -> u32 {
    let c = |s: u32| (((a >> s) & 0xFF) + ((b >> s) & 0xFF)) / 2;
    c(16) << 16 | c(8) << 8 | c(0)
}
/// Highlight the stripe and background, without taking the keyboard.
fn pulse() {
    app(|a| a.glow = Some(Instant::now() + Duration::from_millis(PULSE_MS.into())));
    unsafe {
        SetTimer(BAR.get(), PULSE, PULSE_MS, None);
    }
    layout();
}
fn unpulse() {
    if app(|a| a.glow.take().is_some()) {
        unsafe {
            KillTimer(BAR.get(), PULSE);
        }
        layout();
    }
}
/// The hourly chime: always a highlight, and a short message when the bar is idle.
fn heard_chime() {
    pulse();
    if !ACTIVE.get() && app(|a| a.flash.is_none() && a.questions.is_empty()) {
        flash_for("Hourly chime", Duration::from_secs(2));
    }
}
/// Whether this program put the current clipboard there.
fn our_clipboard() -> bool {
    unsafe {
        let owner = GetClipboardOwner();
        if owner.is_null() {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(owner, &mut pid);
        pid == GetCurrentProcessId()
    }
}
/// Whether a clipboard change would flash: the bar is idle and showing.
fn watching() -> bool {
    !ACTIVE.get() && unsafe { IsWindowVisible(BAR.get()) } != 0
}
/// Flash when someone else changed the clipboard text, and the bar is idle and showing.
fn clipboard_changed() {
    // Looking can make the other program produce all of the text, so do not if there is nothing to flash.
    if !watching() {
        return CLIP.set(None);
    }
    let now = clipboard_mark();
    let before = CLIP.replace(now);
    if !idle::changed(before, now) || our_clipboard() || !watching() {
        return;
    }
    pulse();
}

/// The bar is about to show: look now, and then once a second until it is hidden.
fn start_ticking() {
    let mut last = (0, 0);
    exec::cpu(&mut last);
    app(|a| a.cpu_last = last);
    look_up_ip();
    unsafe {
        SetTimer(BAR.get(), TICK, 1000, None);
    }
}
fn look_up_ip() {
    if app(|a| a.cfg.idle.contains("{ip}")) {
        exec::refresh_ip()
    }
}

/// Make the font and the height for a screen with this scaling.
fn fit(dpi: u32) {
    if SCALE.replace(dpi) == dpi {
        return;
    }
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
    let (w, h) = (
        width.clamp(px(120), (a.right - a.left).max(px(120))),
        r.bottom - r.top,
    );
    unsafe {
        SetWindowPos(
            BAR.get(),
            null_mut(),
            x.min(a.right - w).max(a.left),
            y.min(a.bottom - h).max(a.top),
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}
fn restore_place(at: Option<Place>) {
    match at {
        Some(p) => place(p.x, p.y, Some(p.width)),
        None => {
            let corner = POINT { x: 0, y: 0 };
            let (a, width) = (work_area(corner), 420 * dpi_at(corner) as i32 / 96);
            place(
                (a.left + a.right - width) / 2,
                a.top + (a.bottom - a.top) / 4,
                Some(width),
            )
        }
    }
}
fn save_place() {
    let r = rect();
    let _ = store().change_settings(|s| {
        s.place = Some(Place {
            x: r.left,
            y: r.top,
            width: r.right - r.left,
        })
    });
}

// ---- coming and going ----

fn activate() {
    // The question has to be answered first.
    if FIXING.get() {
        return show_question();
    }
    unsafe {
        let (bar, front) = (BAR.get(), GetForegroundWindow());
        if front != bar {
            BEFORE.set(front)
        }
        if app(|a| a.cfg.chase_cursor) {
            let p = cursor();
            place(p.x, p.y, None)
        } else {
            let r = rect();
            place(r.left, r.top, None)
        }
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
    if !ACTIVE.replace(false) {
        return;
    }
    FOLDERS.with_borrow_mut(Folders::forget);
    app(|a| a.history.rewind());
    opacity();
    unsafe {
        ShowWindow(EDIT.get(), SW_HIDE);
        if app(|a| a.cfg.auto_hide && a.flash.is_none() && a.questions.is_empty()) {
            ShowWindow(BAR.get(), SW_HIDE);
        }
        InvalidateRect(BAR.get(), null(), 0);
    }
    // The jump to the pointer is not a new place. A drag while it was there was saved already.
    if app(|a| a.cfg.chase_cursor) {
        restore_place(store().settings().ok().and_then(|s| s.place));
    }
}
fn stack() {
    let z = if app(|a| a.cfg.stay_on_top) {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    unsafe {
        SetWindowPos(
            BAR.get(),
            z,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}
/// A tool window is skipped by Alt-Tab. A popup is listed only with `WS_EX_APPWINDOW`.
fn alt_tab_ex(on: bool) -> u32 {
    if on {
        WS_EX_APPWINDOW
    } else {
        WS_EX_TOOLWINDOW
    }
}
/// Put the bar in Alt-Tab or take it out. Windows looks at these styles when the window is shown.
fn alt_tab() {
    let bar = BAR.get();
    if bar.is_null() {
        return;
    }
    let on = app(|a| a.cfg.allow_alt_tab);
    unsafe {
        let ex = GetWindowLongPtrW(bar, GWL_EXSTYLE) as u32;
        let wanted = if on {
            (ex & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW
        } else {
            (ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW
        };
        if wanted == ex {
            return;
        }
        let shown = IsWindowVisible(bar) != 0;
        if shown {
            ShowWindow(bar, SW_HIDE);
        }
        SetWindowLongPtrW(bar, GWL_EXSTYLE, wanted as isize);
        SetWindowPos(
            bar,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        if shown {
            ShowWindow(bar, SW_SHOWNOACTIVATE);
            stack();
        }
    }
}
/// The taskbar is also always on top, and covers us when clicked. Come back above it, but fight nobody else.
fn above_taskbar() {
    let r = rect();
    unsafe {
        let over = WindowFromPoint(POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        });
        let mut c = [0u16; 32];
        GetClassNameW(GetAncestor(over, GA_ROOT), c.as_mut_ptr(), 32);
        if IsWindowVisible(BAR.get()) != 0
            && matches!(
                unwide(&c).as_str(),
                "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            )
        {
            stack()
        }
    }
}
/// Rest, and give the keyboard back to whoever had it.
fn dismiss() {
    rest();
    unsafe {
        if GetForegroundWindow() == BAR.get() && IsWindow(BEFORE.get()) != 0 {
            SetForegroundWindow(BEFORE.get());
        }
    }
}

// ---- doing things ----

/// Lend the engine what it needs, so it may read the clipboard freely. The words stay as they are now, even if they
/// change meanwhile.
fn engine<R>(f: impl FnOnce(&Engine) -> R) -> R {
    let (words, ext) = app(|a| (a.words.clone(), a.cfg.web_extensions.clone()));
    f(&Engine {
        words: &words,
        web_extensions: &ext,
        host: &exec::Real,
    })
}
fn run_word(w: &Word, args: &str, run_as: RunAs, from: Option<String>) {
    enqueue(engine(|e| e.word(w, args, run_as)), from)
}
fn run_hook(name: &str, args: &str) {
    if let Some(s) = engine(|e| e.named(name, args)) {
        enqueue(s, None)
    }
}

fn post(m: Mail) {
    app(|a| a.mail.push_back(m));
    unsafe {
        PostMessageW(BAR.get(), MAIL, 0, 0);
    }
}
fn open_mail() {
    while let Some(m) = app(|a| a.mail.pop_front()) {
        match m {
            Mail::Line(s) => {
                let steps = engine(|e| e.run(&s, RunAs::Normal));
                // An answer is shown in the bar, so bring it up.
                if steps.iter().any(|s| matches!(s.action, Action::Answer(_))) {
                    drop_questions();
                    activate()
                }
                enqueue(steps, None);
            }
            Mail::File(f) => new_word_for(&f),
            Mail::ForNotes(s) => {
                if notes::insert(&s) {
                    sound::notes_drop()
                }
            }
            Mail::Text(s) => {
                let s = s.trim();
                if is_url(s) && !s.contains(char::is_whitespace) {
                    leave(Open::NewWord(Word {
                        name: link_name(s),
                        target: s.into(),
                        ..Default::default()
                    }));
                } else if notes_are_on() {
                    match notes::append(s) {
                        Ok(()) => {
                            sound::notes_drop();
                            flash("Added to your notes")
                        }
                        Err(e) => flash(&format!("Could not add that to your notes: {e}")),
                    }
                }
            }
        }
    }
}
fn new_word_for(path: &str) {
    let name: String = PathBuf::from(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_whitespace() && !"[],".contains(*c))
        .collect();
    leave(Open::NewWord(Word {
        name,
        target: path.into(),
        ..Default::default()
    }));
}

fn submit(line: &str, remember: bool, run_as: RunAs) {
    let line = line.trim().to_owned();
    unflash();
    let steps = engine(|e| e.run(&line, run_as));
    if steps.is_empty() {
        return;
    }
    if remember {
        app(|a| a.history.push(&line));
        save_history_later();
    }
    let from = remember.then_some(line);
    let stays = matches!(
        steps[0].action,
        Action::Answer(_) | Action::Fail(_) | Action::Ask(..)
    );
    if !stays {
        set_text(EDIT.get(), "");
        rest();
    }
    enqueue(steps, from);
}
/// Ask for a word's input, after any question that is already there.
fn ask(w: Word, run_as: RunAs, from: Option<String>) {
    app(|a| a.questions.push_back((w, run_as, from)));
    if app(|a| a.questions.len()) == 1 {
        show_first_question()
    }
}
fn show_first_question() {
    app(|a| a.history.rewind());
    unflash();
    set_text(EDIT.get(), "");
    layout();
    // Not when we have the keyboard: the bar could jump to the pointer.
    if ACTIVE.get() {
        wake_edit()
    } else {
        activate()
    }
}
/// Run the word with what was typed, or without input leave it. Then ask the next question, if any.
fn answer(input: &str, run_as: RunAs) {
    let Some((w, always, from)) = app(|a| a.questions.pop_front()) else {
        return;
    };
    set_text(EDIT.get(), "");
    let more = asking();
    if more {
        show_first_question()
    } else {
        layout()
    }
    let run_as = if run_as == RunAs::Normal {
        always
    } else {
        run_as
    };
    // The new program may only come forward while we are in front.
    if input.is_empty() {
        if !more {
            dismiss()
        }
    } else {
        if !more {
            rest()
        }
        run_word(&w, input, run_as, from)
    }
}
/// The bar is needed for something else.
fn drop_questions() {
    if app(|a| std::mem::take(&mut a.questions)).front().is_some() {
        layout()
    }
}

fn enqueue(steps: Vec<Step>, from: Option<String>) {
    let steps = steps
        .into_iter()
        .map(|s| (s.wait, (s.action, from.clone())))
        .collect();
    app(|a| a.queue.add(steps, Instant::now()));
    pump();
}
fn pump() {
    while let Some((action, from)) = app(|a| a.queue.next(Instant::now())) {
        perform(action, from)
    }
    unsafe {
        match app(|a| a.queue.when()) {
            Some(t) => {
                SetTimer(
                    BAR.get(),
                    QUEUE,
                    t.saturating_duration_since(Instant::now()).as_millis() as u32 + 10,
                    None,
                );
            }
            None => {
                KillTimer(BAR.get(), QUEUE);
            }
        }
    }
}
fn perform(action: Action, from: Option<String>) {
    if matches!(action, Action::Open { .. }) {
        HISTORY.wait(PATIENCE)
    }
    let asking = matches!(action, Action::Ask(..));
    let mut later = false;
    let result = match action {
        Action::Answer(s) => {
            set_text(EDIT.get(), &s);
            let n = s.encode_utf16().count();
            send(EDIT.get(), EM_SETSEL, n, n as isize);
            Ok(())
        }
        Action::Builtin(b) => {
            builtin(b);
            Ok(())
        }
        Action::Add(name) => {
            leave(Open::NewWord(Word {
                name,
                ..Default::default()
            }));
            Ok(())
        }
        Action::AutoHide(on) => set_option("auto_hide", if on { "1" } else { "0" })
            .map_err(|e| format!("Could not save that choice: {e}")),
        // A server that is gone can take a minute to say so.
        Action::Open {
            ref target,
            ref dir,
            ..
        } if exec::far(target) || exec::far(dir) => return open_far(action, from),
        Action::Open {
            target,
            params,
            dir,
            show,
            admin,
            other_user,
            typed,
            word,
        } => match (
            exec::open(&target, &params, &dir, show, admin, other_user),
            typed,
        ) {
            (Err(_), Some(line)) => {
                // The whole line may be a path with spaces in it.
                if line.contains(' ') && std::path::Path::new(&line).exists() {
                    exec::open(&line, "", "", show, admin, other_user)
                } else {
                    let steps = engine(|e| e.fallback(&line));
                    if matches!(steps[0].action, Action::Fail(_)) {
                        drop_questions();
                        set_text(EDIT.get(), &line);
                        activate();
                    }
                    enqueue(steps, from.clone());
                    later = true;
                    Ok(())
                }
            }
            (Err(e), None) => match word.filter(|w| !runs_by_itself(w)) {
                Some(w) => {
                    failed(from.as_deref());
                    sound::command_failure();
                    broken(*w, e);
                    return;
                }
                None => Err(e),
            },
            (r, _) => r,
        },
        Action::Copy(s) => {
            let ok = set_clipboard(BAR.get(), &s);
            dismiss();
            if ok {
                Ok(())
            } else {
                Err("The clipboard is busy; try again".into())
            }
        }
        Action::CopyFile(p) => match read(&PathBuf::from(p.trim())) {
            Ok(Some(s)) if set_clipboard(BAR.get(), &s) => Ok(()),
            Ok(Some(_)) => Err("The clipboard is busy; try again".into()),
            _ => Err(format!("Could not read {p}")),
        },
        Action::System(s) => {
            // The computer may be off before the other thread is done.
            if HISTORY.finish(&store()).is_err() {
                unsaved()
            }
            exec::system(BAR.get(), s)
        }
        Action::SetPos(x, y, w) => {
            place(x, y, w);
            save_place();
            layout();
            Ok(())
        }
        Action::Calendar => {
            leave(Open::Calendar);
            Ok(())
        }
        Action::Ask(w, run_as) => {
            ask(*w, run_as, from.clone());
            Ok(())
        }
        Action::Fail(e) => Err(e),
    };
    if later || asking {
        return;
    }
    finished(result, from)
}
fn finished(result: Result<(), String>, from: Option<String>) {
    match result {
        Ok(()) => sound::command_success(),
        Err(e) => {
            failed(from.as_deref());
            sound::command_failure();
            flash(&e)
        }
    }
}
/// Open it on another thread. What is in the queue waits for it, but what is asked for after this does not.
fn open_far(action: Action, from: Option<String>) {
    let Some((action, from)) = app(|a| a.queue.network((action, from), Instant::now())) else {
        // The one before may be over, and only be waiting for the line that was typed.
        if !opened() {
            flash("Still waiting for the network; this comes next")
        }
        return;
    };
    let ((tell, came), bar) = (std::sync::mpsc::channel(), BAR.get() as usize);
    let (since, front) = unsafe { (GetTickCount(), GetForegroundWindow()) };
    let word = if let Action::Open { word, .. } = &action {
        word.clone()
    } else {
        None
    };
    app(|a| {
        a.opening = Some(Opening {
            came,
            word,
            from,
            since,
            front,
        })
    });
    let done = {
        let tell = tell.clone();
        move |outcome| {
            let _ = tell.send(outcome);
            unsafe {
                PostMessageW(bar as HWND, OPENED, 0, 0);
            }
        }
    };
    if !exec::open_far(action, done) {
        // The word is not to blame.
        app(|a| {
            if let Some(o) = &mut a.opening {
                o.word = None
            }
        });
        let _ = tell.send((
            Err("Too much is being opened already; try again later".into()),
            None,
        ));
        opened();
    }
}
/// Nobody has touched the keyboard or the mouse since then, apart from letting go of Enter.
fn untouched(since: u32) -> bool {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe { GetLastInputInfo(&mut last) != 0 && (last.dwTime.wrapping_sub(since) as i32) < 500 }
}
/// See what came of opening something on another thread. False if there is nothing to see yet.
fn opened() -> bool {
    unsafe {
        KillTimer(BAR.get(), OPENED as usize);
        // What follows can use the line, so it waits while someone is typing there.
        if ACTIVE.get() && !text(EDIT.get()).is_empty() {
            if app(|a| a.opening.is_some()) {
                SetTimer(BAR.get(), OPENED as usize, 500, None);
            }
            return false;
        }
    }
    let Some((o, (result, typed))) = app(|a| {
        let came = a.opening.as_ref()?.came.try_recv().ok()?;
        Some((a.opening.take()?, came))
    }) else {
        return false;
    };
    let front = unsafe { GetForegroundWindow() };
    // Whoever went on with something else keeps the keyboard, and only gets a message. There may have been no window in
    // front just after the bar was hidden.
    let free = !asking()
        && (front == o.front || o.front.is_null())
        && (front == BAR.get() || untouched(o.since));
    let mut instead = vec![];
    match (result, typed, o.word) {
        (Err(_), Some(line), _) => {
            let steps = engine(|e| e.fallback(&line));
            if free && matches!(steps[0].action, Action::Fail(_)) {
                set_text(EDIT.get(), &line);
                activate();
            }
            instead = steps
                .into_iter()
                .map(|s| (s.wait, (s.action, o.from.clone())))
                .collect();
        }
        (Err(e), _, Some(w)) if !runs_by_itself(&w) => {
            failed(o.from.as_deref());
            sound::command_failure();
            // Nobody is looking out for it any more, so it stays longer.
            if free {
                broken(*w, e)
            } else {
                flash_for(&e, Duration::from_secs(20))
            }
        }
        (r, ..) => finished(r, o.from),
    }
    app(|a| a.queue.done(instead, Instant::now()));
    pump();
    true
}
/// Mark the line in the history, so that it shows in red.
fn failed(line: Option<&str>) {
    let Some(line) = line else { return };
    app(|a| a.history.fail(line));
    save_history_later();
}
/// A screen-size change happens on its own, so a failure only flashes. `_startup` still asks: a flash at sign-in is easy to miss.
fn runs_by_itself(w: &Word) -> bool {
    w.answers_to("_displaychange")
}
/// Ask about it once what is waiting to be done is under way.
fn broken(word: Word, why: String) {
    if FIXING.get() {
        return flash(&why);
    }
    app(|a| a.broken = Some((word, why)));
    unsafe {
        PostMessageW(BAR.get(), BROKEN, 0, 0);
    }
}
/// Offer to change a word that could not open its target.
fn offer_fix() {
    if FIXING.get() {
        return;
    }
    let Some((word, why)) = app(|a| a.broken.take()) else {
        return;
    };
    let name = word.aliases().next().unwrap_or("").to_owned();
    FIXING.set(true);
    unsafe {
        SetForegroundWindow(BAR.get());
    }
    let yes = confirm(
        BAR.get(),
        &format!("{why}\n\nDo you want to change the word \"{name}\"?"),
    );
    FIXING.set(false);
    if yes {
        leave(Open::EditWord(word))
    } else {
        dismiss()
    }
}
fn builtin(b: Builtin) {
    match b {
        Builtin::Add => leave(Open::NewWord(Word::default())),
        Builtin::Setup => leave(Open::Settings),
        Builtin::Notes => {
            if notes_are_on() {
                notes::show()
            }
        }
        Builtin::Help => leave(Open::Help),
        Builtin::Import => import(BAR.get()),
        Builtin::Export => export(BAR.get()),
        Builtin::Hide => {
            dismiss();
            unsafe {
                ShowWindow(BAR.get(), SW_HIDE);
            }
        }
        Builtin::Quit => {
            // Asked to quit again while a question below is still open: show that one.
            if QUITTING.replace(true) {
                return show_question();
            }
            let go = (!alone() || standalone::may_close())
                && (notes::save()
                    || confirm(BAR.get(), "Your notes could not be saved. Quit anyway?"));
            QUITTING.set(false);
            // A bar that came to the pointer is not where it belongs, and moving it there by hand saved it already.
            if go {
                if !app(|a| a.cfg.chase_cursor) {
                    save_place()
                }
                unsafe {
                    DestroyWindow(BAR.get());
                }
            }
        }
        Builtin::Corner => {
            let r = rect();
            let a = work_area(POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            });
            let x = if r.left + r.right < a.left + a.right {
                a.left
            } else {
                a.right - (r.right - r.left)
            };
            let y = if r.top + r.bottom < a.top + a.bottom {
                a.top
            } else {
                a.bottom - (r.bottom - r.top)
            };
            place(x, y, None);
            save_place();
        }
        Builtin::SavePos => {
            let r = rect();
            leave(Open::NewWord(Word {
                name: "place".into(),
                target: "@setpos@".into(),
                params: format!("{},{},{}", r.left, r.top, r.right - r.left),
                notes: "Move the bar here".into(),
                ..Default::default()
            }));
        }
    }
}
/// Bring the message that is waiting for an answer to the front.
fn show_question() {
    unsafe {
        let top = GetLastActivePopup(BAR.get());
        if !top.is_null() && top != BAR.get() {
            SetForegroundWindow(top);
        }
    }
}
/// The options changed.
fn reload() {
    let cfg = match options() {
        Ok(c) => c,
        Err(e) => return flash(&format!("Could not read the options: {e}")),
    };
    let (notes, hide) = (cfg.notes, cfg.auto_hide);
    let hid = app(|a| std::mem::replace(&mut a.cfg, cfg)).auto_hide;
    look_up_ip();
    apply_config();
    // Only when this option changed, so that a bar put away with `hide` stays away.
    if hide != hid && !ACTIVE.get() && app(|a| a.flash.is_none() && a.questions.is_empty()) {
        unsafe {
            ShowWindow(BAR.get(), if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
    }
    if !notes && !notes::shut() {
        flash("Your notes could not be saved, so they stay open")
    }
}
fn notes_are_on() -> bool {
    let on = app(|a| a.cfg.notes);
    if !on {
        flash("Notes are off; turn them on in setup")
    }
    on
}
const PACKS: &str = "Word packs|*.qrs;*.srl|All files|*.*";
fn import(owner: HWND) {
    // An existing SlickRun library is the most likely thing to bring over.
    let theirs = std::env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join("SlickRun"))
        .filter(|p| p.exists());
    let Some(p) = pick_file(owner, PACKS, theirs.as_deref(), None) else {
        return;
    };
    let found = match read(&p) {
        Ok(t) => words::parse(&t.unwrap_or_default()),
        Err(e) => return complain(owner, &format!("Could not read that file.\n{e}")),
    };
    if found.is_empty() {
        return complain(owner, "There are no words in that file.");
    }
    let names = words::clashes(&words(), &found);
    let keep = if names.is_empty() {
        words::Keep::Mine
    } else {
        match ask_clash(owner, &names) {
            Some(k) => k,
            None => return,
        }
    };
    let mut parts = Vec::new();
    // Merge with the file: Settings may have changed it a moment ago.
    let done = store().change_words(true, |mine| {
        let r = words::merge(&mine, found, keep);
        parts = vec![
            (r.added, "added"),
            (r.replaced, "replaced"),
            (r.kept, "left as yours"),
            (r.same, "already here"),
        ];
        Ok(r.words)
    });
    match done {
        Err(e) => complain(owner, &format!("Your words could not be saved.\n{e}")),
        Ok(list) => {
            app(|a| a.words = list.into());
            if alone() {
                standalone::words_changed()
            }
            flash(&format!(
                "Import: {}",
                parts
                    .iter()
                    .filter(|p| p.0 > 0)
                    .map(|p| format!("{} {}", p.0, p.1))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
}
fn ask_clash(owner: HWND, names: &[String]) -> Option<words::Keep> {
    let n = names.len();
    let mut list = names
        .iter()
        .take(12)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    if n > 12 {
        list += &format!("\n...and {} more", n - 12)
    }
    let head = if n == 1 {
        "1 imported word clashes with yours".into()
    } else {
        format!("{n} imported words clash with yours")
    };
    question(owner, "Import words", &head, &format!("They share a name, or are another version of a word you have:\n\n{list}"), &[
        ("Keep mine\nAdd only the words that do not clash.", words::Keep::Mine),
        ("Use the imported ones\nThey take over those names. Your other names for a word stay.", words::Keep::Theirs),
        ("Keep both\nTyping a shared name will run both words.", words::Keep::Both),
    ])
}
/// Ask a question with answers that need explaining: each has a title, and below it what it does.
fn question<T: Copy>(
    owner: HWND,
    title: &str,
    head: &str,
    body: &str,
    answers: &[(&str, T)],
) -> Option<T> {
    let (title, head, body) = (wide(title), wide(head), wide(body));
    let labels: Vec<_> = answers.iter().map(|a| wide(a.0)).collect();
    let buttons: Vec<TASKDIALOG_BUTTON> = labels
        .iter()
        .enumerate()
        .map(|(i, l)| TASKDIALOG_BUTTON {
            nButtonID: 101 + i as i32,
            pszButtonText: l.as_ptr(),
        })
        .collect();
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
        if TaskDialogIndirect(&c, &mut pick, null_mut(), null_mut()) < 0 {
            complain(
                owner,
                "A question could not be shown, so nothing was changed.",
            )
        }
        answers.get(usize::try_from(pick - 101).ok()?).map(|a| a.1)
    }
}
/// Keep the notes in a file that someone picks, or in the usual one again.
fn move_notes_now(owner: HWND, usual: bool) {
    let s = store();
    let to = if usual {
        s.usual_notes_file()
    } else {
        match pick_place(
            owner,
            "Text files|*.txt",
            "notes.txt",
            "Where to keep your notes",
        ) {
            Some(p) => p,
            None => return,
        }
    };
    let failed = |e| complain(owner, &format!("Your notes stay where they are.\n{e}"));
    let (to, there) = match s.look_at(&to) {
        Ok(found) => found,
        Err(e) => return failed(e),
    };
    if s.notes_file().is_ok_and(|now| now == to) {
        return;
    }
    let take = match s.notes() {
        Err(e) => {
            if !confirm(owner, &format!("Your notes cannot be read now, so they cannot be taken along.\n{e}\n\nUse {} without them?", to.display())) { return }
            Take::Theirs
        }
        Ok(_) if usual => Take::Mine,
        Ok(mine)
            if there.trim().is_empty() || mine.trim().is_empty() || same_text(&mine, &there) =>
        {
            Take::Both
        }
        Ok(_) => {
            let answer = question(owner, "Notes", "There are notes in that file already", &to.display().to_string(), &[
                ("Keep both\nAdds your notes to the end of that file.", Take::Both),
                ("Use the notes in that file\nYour notes stay in the file they are in now, but they are no longer shown.", Take::Theirs),
            ]);
            match answer {
                Some(t) => t,
                None => return,
            }
        }
    };
    // Someone can go on typing while a question is open.
    if !notes::save() && take != Take::Theirs {
        return complain(
            owner,
            "Your last changes could not be saved, so your notes stay where they are.",
        );
    }
    if let Err(e) = s.move_notes(&to, take) {
        return failed(e);
    }
    notes::reread();
    reload();
    flash(&if usual {
        "Your notes are in the usual place again".to_owned()
    } else {
        format!("Your notes are now in {}", to.display())
    });
}
fn export(owner: HWND) {
    export_words(owner, &words())
}
/// Write these words to a pack that someone picks. `export` in the bar still writes every word.
pub fn export_words(owner: HWND, list: &[Word]) {
    let Some(p) = pick_file(owner, PACKS, None, Some("words.qrs")) else {
        return;
    };
    match write(&p, &words::serialize(list)) {
        Ok(()) => {
            if !BAR.get().is_null() {
                flash("Words exported")
            }
        }
        Err(e) => complain(owner, &format!("Could not write that file.\n{e}")),
    }
}

// ---- windows ----

fn menu(items: &[(usize, &str)], at: POINT) -> usize {
    unsafe {
        let m = CreatePopupMenu();
        for (id, s) in items {
            if s.is_empty() {
                AppendMenuW(m, MF_SEPARATOR, 0, null());
            } else {
                AppendMenuW(m, MF_STRING, *id, wide(s).as_ptr());
            }
        }
        let r = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_NONOTIFY,
            at.x,
            at.y,
            0,
            BAR.get(),
            null(),
        );
        DestroyMenu(m);
        r as usize
    }
}
/// First command id of a word in the bar's Words submenu.
const WORD: usize = 100;
fn menu_label(s: &str) -> Vec<u16> {
    wide(&s.replace('&', "&&"))
}
fn main_menu() {
    unsafe {
        SetForegroundWindow(BAR.get());
    }
    let notes = app(|a| a.cfg.notes);
    let locked = app(|a| a.cfg.locked);
    let words = words();
    let aliases: Vec<String> = complete::names(&words)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let labels: Vec<Vec<u16>> = aliases.iter().map(|n| menu_label(n)).collect();
    let pick = unsafe {
        let m = CreatePopupMenu();
        let add = |id, s: &str| {
            AppendMenuW(m, MF_STRING, id, wide(s).as_ptr());
        };
        add(1, "Type a command");
        add(2, "New word...");
        let sub = CreatePopupMenu();
        for (i, label) in labels.iter().enumerate() {
            AppendMenuW(sub, MF_STRING, WORD + i, label.as_ptr());
        }
        AppendMenuW(m, MF_POPUP, sub as usize, wide("Words").as_ptr());
        add(3, "Words...");
        add(10, "Settings...");
        if notes {
            add(4, "Notes");
        }
        add(5, "Calendar");
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        if !locked {
            add(11, "Move");
        }
        AppendMenuW(
            m,
            MF_STRING | if locked { MF_CHECKED } else { 0 },
            12,
            wide("Lock position").as_ptr(),
        );
        add(6, "Move to corner");
        add(7, "Hide");
        add(8, "Help");
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        add(
            9,
            if alone() {
                "Quit Blurt"
            } else {
                "Quit SlickClock"
            },
        );
        let at = cursor();
        let r = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_NONOTIFY,
            at.x,
            at.y,
            0,
            BAR.get(),
            null(),
        );
        DestroyMenu(m);
        r as usize
    };
    match pick {
        1 => activate(),
        2 => {
            let t = text(EDIT.get());
            let t = t.trim();
            if t.is_empty() {
                builtin(Builtin::Add);
            } else if is_url(t) && !t.contains(char::is_whitespace) {
                leave(Open::NewWord(Word {
                    name: link_name(t),
                    target: t.into(),
                    ..Default::default()
                }));
            } else {
                let (target, params) = split_command(t);
                if t.contains(['\\', '/']) {
                    let name = PathBuf::from(&target)
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_lowercase())
                        .unwrap_or_default()
                        .chars()
                        .filter(|c| !c.is_whitespace() && !"[],".contains(*c))
                        .collect();
                    leave(Open::NewWord(Word {
                        name,
                        target,
                        params,
                        ..Default::default()
                    }));
                } else {
                    leave(Open::NewWord(Word {
                        name: target,
                        ..Default::default()
                    }));
                }
            }
        }
        3 => leave(Open::Words),
        4 => builtin(Builtin::Notes),
        5 => leave(Open::Calendar),
        6 => builtin(Builtin::Corner),
        7 => builtin(Builtin::Hide),
        8 => builtin(Builtin::Help),
        9 => builtin(Builtin::Quit),
        10 => builtin(Builtin::Setup),
        11 => start_move(),
        12 => {
            let on = !app(|a| a.cfg.locked);
            if let Err(e) = set_option("locked", if on { "1" } else { "0" }) {
                flash(&format!("Could not save that choice: {e}"));
            }
        }
        n if n >= WORD && n - WORD < aliases.len() => {
            submit(&aliases[n - WORD], false, RunAs::Normal)
        }
        _ => {}
    }
}
/// Windows' own move mode: arrow keys move, Enter accepts, Esc cancels. The place is saved as after a drag.
fn start_move() {
    if app(|a| a.cfg.locked) {
        return;
    }
    unsafe {
        ShowWindow(BAR.get(), SW_SHOW);
        SetForegroundWindow(BAR.get());
        SendMessageW(BAR.get(), WM_SYSCOMMAND, SC_MOVE as usize, 0);
    }
}
fn below_bar() -> POINT {
    let r = rect();
    POINT {
        x: r.left + px(STRIPE),
        y: r.bottom,
    }
}
fn choose(list: &[String]) -> Option<usize> {
    if list.is_empty() {
        flash("No matches");
        return None;
    }
    let labels: Vec<String> = list
        .iter()
        .take(40)
        .map(|s| s.replace('&', "&&").replace('\t', " "))
        .collect();
    let items: Vec<(usize, &str)> = labels
        .iter()
        .enumerate()
        .map(|(i, s)| (i + 1, s.as_str()))
        .collect();
    menu(&items, below_bar()).checked_sub(1)
}

fn idle_text() -> String {
    let (idle, cpu) = app(|a| (a.cfg.idle.clone(), a.cpu));
    idle::render(&idle, &now(), |k| exec::fact(k, cpu))
}
/// Whether time alone has changed what the bar shows. Everything else that changes it calls for a new picture itself.
fn outdated() -> bool {
    if ACTIVE.get() {
        return false;
    }
    let new = idle_text();
    DRAWN.with_borrow(|d| d.as_ref() != Some(&new))
}
fn paint() {
    unsafe {
        let bar = BAR.get();
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(bar, &mut ps);
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(bar, &mut r);
        let (cfg, message, glowing) = app(|a| (a.cfg.clone(), a.flash.is_some(), a.glow.is_some()));
        let (note, prompt, room) = (note(), prompt(), prompt_width());
        let back = if glowing {
            CreateSolidBrush(bgr(mix(cfg.background, cfg.accent)))
        } else {
            BRUSH.get()
        };
        FillRect(dc, &r, back);
        if glowing {
            DeleteObject(back);
        }
        let bare = text_only();
        if !bare {
            let accent = CreateSolidBrush(bgr(cfg.accent));
            FillRect(
                dc,
                &RECT {
                    right: px(STRIPE),
                    ..r
                },
                accent,
            );
            DeleteObject(accent);
        }
        SetBkMode(dc, TRANSPARENT as _);
        let font = if bare { plain(FONT.get()) } else { FONT.get() };
        let old = SelectObject(dc, font);
        let line = line_height();
        let draw = |s: &str, left: i32, top: i32, right: i32, color: u32| {
            SetTextColor(dc, bgr(color));
            let mut t = RECT {
                left,
                top,
                right,
                bottom: top + line,
            };
            DrawTextW(
                dc,
                wide(s).as_ptr(),
                -1,
                &mut t,
                DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
        };
        let (left, right) = (px(STRIPE + 9), r.right - px(6));
        if let Some(s) = &prompt {
            draw(s, left, px(6), left + room - px(10), cfg.accent)
        }
        let mut drawn = None;
        if !ACTIVE.get() {
            // A question that waits shows what was typed so far.
            let s = if prompt.is_some() {
                text(EDIT.get())
            } else {
                idle_text()
            };
            draw(&s, left + room, px(6), right, cfg.text);
            let p = ps.rcPaint;
            if prompt.is_none()
                && (p.left, p.top, p.right, p.bottom) == (r.left, r.top, r.right, r.bottom)
            {
                drawn = Some(s)
            }
        }
        DRAWN.set(drawn);
        if let Some(s) = note {
            draw(
                &s,
                left,
                line + px(10),
                right,
                if message { cfg.accent } else { cfg.text },
            )
        }
        SelectObject(dc, old);
        if bare {
            DeleteObject(font);
        }
        EndPaint(bar, &ps);
    }
}

unsafe extern "system" fn bar_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if BAR.get().is_null() {
        return DefWindowProcW(h, m, w, l);
    }
    match m {
        WM_PAINT => paint(),
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => {
            let red = shows_failure(l as HWND);
            let (t, b) = app(|a| {
                (
                    if red {
                        a.cfg.failed_color()
                    } else {
                        a.cfg.text
                    },
                    a.cfg.background,
                )
            });
            SetTextColor(w as HDC, bgr(t));
            SetBkColor(w as HDC, bgr(b));
            return BRUSH.get() as isize;
        }
        WM_HOTKEY if w == 1 => {
            if ACTIVE.get() && GetForegroundWindow() == h {
                dismiss()
            } else {
                activate()
            }
        }
        WM_HOTKEY => notes::show(),
        OPENED => {
            opened();
        }
        WAKE => activate(),
        MAIL => open_mail(),
        // Why a command failed matters more.
        UNSAVED => {
            if app(|a| a.flash.is_none()) {
                unsaved()
            }
        }
        RELOAD if w == 1 => match store().words() {
            Ok(list) => {
                app(|a| a.words = list.into());
                if alone() {
                    standalone::words_changed()
                }
            }
            Err(e) => flash(&format!("Could not read the words: {e}")),
        },
        RELOAD => reload(),
        MOVE_NOTES => move_notes_now(l as HWND, w == 1),
        BROKEN => offer_fix(),
        CLEAR_HISTORY => {
            app(|a| a.history.clear());
            save_history();
        }
        CHIME => heard_chime(),
        FOLDER => {
            if FOLDERS
                .with_borrow_mut(Folders::came)
                .is_some_and(|line| line == text(EDIT.get()))
            {
                autocomplete()
            }
        }
        WM_CLIPBOARDUPDATE => clipboard_changed(),
        WM_COPYDATA => {
            let d = &*(l as *const COPYDATASTRUCT);
            if d.dwData != LINE || d.lpData.is_null() || d.cbData > 64 * 1024 {
                return 0;
            }
            let s = unwide(std::slice::from_raw_parts(
                d.lpData as *const u16,
                d.cbData as usize / 2,
            ));
            post(Mail::Line(s));
            return 1;
        }
        WM_SHOWWINDOW if w != 0 => start_ticking(),
        WM_ACTIVATE => {
            if w & 0xFFFF == 0 {
                rest()
            } else {
                wake_edit()
            }
        }
        WM_LBUTTONDOWN => activate(),
        WM_RBUTTONUP | WM_NCRBUTTONUP | WM_CONTEXTMENU => main_menu(),
        WM_KEYDOWN if w as u16 == VK_APPS || w as u16 == VK_F10 && down(VK_SHIFT) => main_menu(),
        WM_TIMER if w == QUEUE => pump(),
        WM_TIMER if w == PULSE => unpulse(),
        WM_TIMER if w == OPENED as usize => {
            opened();
        }
        WM_TIMER => {
            // A number that differs every second makes Windows build a new picture of the screen every second.
            app(|a| {
                if a.cpu.is_none() || a.cpu_age + 1 >= CPU_EVERY {
                    a.cpu = Some(exec::cpu(&mut a.cpu_last));
                    a.cpu_age = 0;
                } else {
                    a.cpu_age += 1
                }
            });
            look_up_ip();
            let (over, pulse_over) = app(|a| {
                (
                    a.flash.as_ref().is_some_and(|f| f.1 <= Instant::now()),
                    a.glow.is_some_and(|t| t <= Instant::now()),
                )
            });
            if over {
                unflash();
                if !ACTIVE.get() && app(|a| a.cfg.auto_hide && a.questions.is_empty()) {
                    ShowWindow(h, SW_HIDE);
                }
            }
            if pulse_over {
                unpulse();
            }
            // Catch up on changes we did not look at, so that the next one is compared with the right text.
            if CLIP.get().is_none() && watching() {
                CLIP.set(clipboard_mark())
            }
            if app(|a| a.cfg.stay_on_top) {
                above_taskbar()
            }
            // A message has to run out first, or it would still be there the next time.
            if IsWindowVisible(h) == 0 && app(|a| a.flash.is_none()) {
                KillTimer(h, TICK);
                app(|a| a.cpu = None);
                return 0;
            }
            if outdated() {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_NCHITTEST if !app(|a| a.cfg.locked) => {
            let (x, r) = ((l & 0xFFFF) as i16 as i32, rect());
            return (if x < r.left + px(STRIPE) {
                HTCAPTION
            } else if x >= r.right - px(6) {
                HTRIGHT
            } else {
                HTCLIENT
            }) as isize;
        }
        WM_GETMINMAXINFO => (*(l as *mut MINMAXINFO)).ptMinTrackSize.x = px(120),
        WM_SIZE => layout(),
        // Dragged to another screen, or the scaling of this one was changed. `place` has already done it.
        WM_DPICHANGED => {
            if (w & 0xFFFF) as u32 != SCALE.get() {
                let to = &*(l as *const RECT);
                fit((w & 0xFFFF) as u32);
                let r = rect();
                SetWindowPos(
                    h,
                    null_mut(),
                    to.left,
                    to.top,
                    to.right - to.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        WM_EXITSIZEMOVE => save_place(),
        WM_DISPLAYCHANGE => {
            let r = rect();
            place(r.left, r.top, None);
            run_hook(
                "_displaychange",
                &format!("{}x{}", l & 0xFFFF, l >> 16 & 0xFFFF),
            );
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
        WM_DESTROY => {
            let _ = HISTORY.finish(&store());
            RemoveClipboardFormatListener(h);
            watch_keys(false);
            RevokeDragDrop(h);
            PostQuitMessage(0)
        }
        WM_SETTINGCHANGE => {
            // Compare up to the first difference, so that a shorter name is never read past its end.
            if l != 0
                && wide("Environment")
                    .iter()
                    .enumerate()
                    .all(|(i, c)| *(l as *const u16).add(i) == *c)
            {
                exec::refresh_environment()
            }
        }
        WM_ENDSESSION if w != 0 => {
            notes::save();
            let _ = HISTORY.finish(&store());
            save_place()
        }
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

fn hook_hotkey(take: bool, needed: bool, wanted: &str) -> Option<(u32, u32)> {
    if !take || !needed {
        return None;
    }
    let (mods, key) = config::hotkey(wanted)?;
    // Win+L locks the computer and cannot be taken.
    (mods != config::WIN || key != 0x4C).then_some((mods, key))
}

/// Hotkeys the hook is watching, as `packed` gives them. The hook has a thread of its own, so each is one value that
/// is never seen half changed.
static HOOK_BAR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static HOOK_NOTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Modifiers and virtual key in one number. 0 if there is nothing to watch: RegisterHotKey has it, or it is off.
fn packed(hotkey: Option<(u32, u32)>) -> u64 {
    hotkey.map_or(0, |(mods, key)| (mods as u64) << 32 | key as u64)
}

/// Start or stop the hook. Every key typed in any program waits for the hook's thread, so that thread does nothing else.
/// It never waits for the bar, so the bar may wait for it here.
fn watch_keys(on: bool) {
    let was = WATCH.take();
    if on == was.is_some() {
        return WATCH.set(was);
    }
    if let Some((id, thread)) = was {
        // This fails only if the thread is gone already.
        if unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) } != 0 {
            let _ = thread.join();
        }
        return;
    }
    let (bar, (ready, started)) = (BAR.get() as usize, std::sync::mpsc::channel());
    let thread = std::thread::Builder::new().spawn(move || unsafe {
        // Every thread has its own `BAR` and `HELD`.
        BAR.set(bar as HWND);
        let mut m: MSG = std::mem::zeroed();
        // This makes the message queue, without which WM_QUIT could not arrive.
        PeekMessageW(&mut m, null_mut(), 0, 0, PM_NOREMOVE);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys_hook), GetModuleHandleW(null()), 0);
        if hook.is_null() {
            return;
        }
        let _ = ready.send(GetCurrentThreadId());
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {}
        UnhookWindowsHookEx(hook);
    });
    // Without a thread or a hook there is no id, and the next change of the options tries again.
    if let (Ok(thread), Ok(id)) = (thread, started.recv()) {
        WATCH.set(Some((id, thread)))
    }
}

/// The modifiers that are down now. `down` would not do: it only knows of keys that came to this program.
fn mods_now() -> u32 {
    let held = |k: u16| unsafe { GetAsyncKeyState(k as i32) < 0 };
    let mut m = 0;
    if held(VK_MENU) {
        m |= config::ALT
    }
    if held(VK_CONTROL) {
        m |= config::CTRL
    }
    if held(VK_SHIFT) {
        m |= config::SHIFT
    }
    if held(VK_LWIN) || held(VK_RWIN) {
        m |= config::WIN
    }
    m
}

fn hits(want: u64, key: u32) -> bool {
    want != 0 && want as u32 == key && mods_now() == (want >> 32) as u32
}

/// Press and release a key that means nothing. Windows then does not see Win or Alt as pressed on their own, which
/// would open the Start menu or a program's menu, and lets this program come to the front. The modifiers themselves
/// are left alone: a swallowed release would leave them stuck down.
fn tap_nothing() {
    unsafe {
        let mut keys: [INPUT; 2] = std::mem::zeroed();
        for (k, flags) in keys.iter_mut().zip([0, KEYEVENTF_KEYUP]) {
            k.r#type = INPUT_KEYBOARD;
            k.Anonymous.ki = KEYBDINPUT {
                wVk: 0xE8,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            };
        }
        SendInput(2, keys.as_ptr(), size_of::<INPUT>() as i32);
    }
}

unsafe extern "system" fn keys_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = (*(l as *const KBDLLHOOKSTRUCT)).vkCode;
        if matches!(w as u32, WM_KEYUP | WM_SYSKEYUP) && HELD.get() == key {
            HELD.set(0);
            return 1;
        }
        if matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            let id = if hits(HOOK_BAR.load(Ordering::Relaxed), key) {
                1
            } else if hits(HOOK_NOTES.load(Ordering::Relaxed), key) {
                2
            } else {
                0
            };
            // If the bar broke down, this thread is still here, and the key is for others again.
            if id != 0 && IsWindow(BAR.get()) != 0 {
                if HELD.replace(key) != key {
                    tap_nothing();
                    PostMessageW(BAR.get(), WM_HOTKEY, id, 0);
                }
                return 1;
            }
        }
    }
    // Windows ignores the first argument.
    CallNextHookEx(null_mut(), code, w, l)
}

/// The selection, in characters.
fn caret(t: &str) -> (usize, usize) {
    let (mut a, mut b) = (0u32, 0u32);
    send(
        EDIT.get(),
        EM_GETSEL,
        &mut a as *mut u32 as usize,
        &mut b as *mut u32 as isize,
    );
    let chars = |units: u32| {
        let mut n = 0;
        t.chars()
            .take_while(|c| {
                n += c.len_utf16();
                n <= units as usize
            })
            .count()
    };
    (chars(a), chars(b))
}
fn put(t: &str, from: usize, to: usize) {
    let units = |n: usize| t.chars().take(n).map(char::len_utf16).sum::<usize>();
    if text(EDIT.get()) != t {
        set_text(EDIT.get(), t)
    }
    send(EDIT.get(), EM_SETSEL, units(from), units(to) as isize);
}
fn put_end(t: &str) {
    let n = t.chars().count();
    put(t, n, n)
}

fn paste() {
    let s = clipboard_or_files()
        .split(['\r', '\n', '\t'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    app(|a| a.history.rewind());
    send(EDIT.get(), EM_REPLACESEL, 1, wide(&s).as_ptr() as isize);
}

fn autocomplete() {
    if asking() {
        return;
    }
    let typed = text(EDIT.get());
    let n = typed.chars().count();
    if caret(&typed) != (n, n) {
        return;
    }
    let bar = BAR.get() as usize;
    let tell = move || unsafe {
        PostMessageW(bar as HWND, FOLDER, 0, 0);
    };
    let files = |line: &str| FOLDERS.with_borrow_mut(|f| f.complete(line, exec::list_folder, tell));
    if let Some(full) =
        app(|a| complete::suggest(&typed, a.cfg.suggest, &a.history, &a.words, files))
    {
        put(&full, n, full.chars().count())
    }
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
        if is('/') {
            put_end(&t.replace('\\', "/"));
            return true;
        }
        if is('\\') {
            put_end(&t.replace('/', "\\"));
            return true;
        }
    }
    let run_as = if ctrl && alt && shift {
        RunAs::OtherUser
    } else if ctrl && shift {
        RunAs::Admin
    } else {
        RunAs::Normal
    };
    if asking() {
        match k {
            VK_RETURN => {
                let t = t.trim();
                if !t.is_empty() {
                    answer(t, run_as)
                }
                return true;
            }
            VK_ESCAPE if t.is_empty() => {
                answer("", RunAs::Normal);
                return true;
            }
            // These are about commands, and this is not one.
            VK_UP | VK_DOWN | VK_F3 => return true,
            VK_DELETE if ctrl => return true,
            VK_F | VK_M | VK_S if alt && !ctrl => return true,
            _ => {}
        }
    }
    match k {
        VK_RETURN if ctrl && alt && shift => submit(&t, true, RunAs::OtherUser),
        VK_RETURN if alt => {
            // Alt+Enter hands the line to the `_a` word.
            match engine(|x| x.named("_a", t.trim())) {
                Some(s) => {
                    set_text(e, "");
                    rest();
                    enqueue(s, None)
                }
                None => flash("Make a word called _a to use Alt+Enter"),
            }
        }
        VK_RETURN if ctrl && shift => submit(&t, true, RunAs::Admin),
        VK_RETURN if ctrl => {
            let t = t.trim();
            if !t.is_empty() {
                submit(
                    &if t.contains(['.', ' ']) {
                        t.to_owned()
                    } else {
                        format!("https://www.{t}.com")
                    },
                    true,
                    RunAs::Normal,
                )
            }
        }
        VK_RETURN => submit(&t, !shift, RunAs::Normal),
        VK_BACK if ctrl && !alt => {
            let (a, b) = caret(&t);
            let (next, at) = complete::delete_prev_stop(&t, a, b);
            app(|a| a.history.rewind());
            put(&next, at, at);
        }
        VK_ESCAPE => {
            if t.is_empty() {
                dismiss()
            } else {
                set_text(e, "");
                unflash();
                app(|a| a.history.rewind())
            }
        }
        VK_UP | VK_F3 => {
            // Leave out a suggestion that is showing; only the typed part counts.
            let typed: String = t.chars().take(caret(&t).0).collect();
            if let Some(s) = app(|a| a.history.older(&typed).map(str::to_owned)) {
                put_end(&s)
            }
        }
        VK_DOWN => {
            if let Some(s) = app(|a| a.history.newer().map(str::to_owned)) {
                put_end(&s)
            }
        }
        VK_TAB | VK_RIGHT | VK_LEFT if k == VK_TAB || ctrl => {
            let (a, b) = caret(&t);
            let n = t.chars().count();
            if k != VK_TAB && shift {
                if k == VK_LEFT {
                    put(&t, complete::prev_stop(&t, a), b)
                } else {
                    put(&t, a, complete::next_stop(&t, b))
                }
            } else if (k == VK_TAB && shift) || k == VK_LEFT {
                let p = complete::prev_stop(&t, a);
                put(&t, p, p);
            } else {
                // While a suggestion is showing, step through it and leave the rest suggested.
                let p = complete::next_stop(&t, a);
                if a != b {
                    put(&t, p, n)
                } else {
                    put(&t, p, p)
                }
            }
        }
        VK_DELETE if ctrl && shift => {
            app(|a| a.history.clear());
            save_history();
            set_text(e, "");
            flash("History cleared")
        }
        VK_DELETE if ctrl => {
            app(|a| a.history.remove(&t));
            save_history();
            set_text(e, "")
        }
        VK_F1 => {
            rest();
            leave(Open::Help)
        }
        VK_APPS => main_menu(),
        VK_F10 if shift => main_menu(),
        VK_A if ctrl && !alt => put(&t, 0, t.chars().count()),
        VK_C if ctrl && !alt && t.starts_with('=') && {
            let c = caret(&t);
            c.0 == c.1
        } =>
        {
            set_clipboard(BAR.get(), &t[1..]);
        }
        VK_T if ctrl && !alt => put_end(&complete::transpose(&t)),
        VK_K if ctrl && !alt => put_end(&engine(|x| x.expand_vars(&t))),
        VK_I | VK_F if ctrl && !alt => {
            if let Some(p) = pick_file(BAR.get(), "All files|*.*", None, None) {
                let p = p.to_string_lossy().into_owned();
                let p = wide(&if p.contains(' ') {
                    format!("\"{p}\"")
                } else {
                    p
                });
                send(e, EM_REPLACESEL, 1, p.as_ptr() as isize);
            }
        }
        VK_F | VK_M if alt && !ctrl => {
            let list: Vec<String> = if k == VK_M && t.is_empty() {
                complete::names(&words())
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            } else {
                app(|a| {
                    complete::matches(&t, shift || k == VK_M, &a.history, &a.words)
                        .into_iter()
                        .map(str::to_owned)
                        .collect()
                })
            };
            if let Some(i) = choose(&list) {
                put_end(&list[i])
            }
        }
        VK_S if alt && !ctrl => {
            let list = exec::start_menu(&t);
            if let Some(i) = choose(&list.iter().map(|x| x.0.clone()).collect::<Vec<_>>()) {
                submit(&format!("\"{}\"", list[i].1), false, RunAs::Normal)
            }
        }
        _ => return false,
    }
    true
}

/// The edit control holds a line from the history that failed.
fn shows_failure(edit: HWND) -> bool {
    app(|a| a.history.failed_here().map(str::to_owned)).is_some_and(|line| text(edit) == line)
}

unsafe extern "system" fn edit_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Only what can change the line. Looking at it sends messages here too, which must not look again.
    if !matches!(m, WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_PASTE) {
        return edit_message(h, m, w, l);
    }
    // A key can lead back to the same line, as Backspace does, and then no suggestion is wanted.
    FOLDERS.with_borrow_mut(Folders::stop_waiting);
    let was = shows_failure(h);
    let r = edit_message(h, m, w, l);
    // The control only repaints what it changed, and the color is for the whole line.
    if was != shows_failure(h) {
        InvalidateRect(h, null(), 1);
    }
    r
}

unsafe fn edit_message(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // Ctrl+V, Shift+Insert and the like. The control alone would stop at the first line break.
        WM_PASTE => {
            paste();
            return 0;
        }
        WM_CHAR if w == 22 => {
            paste();
            return 0;
        }
        WM_KEYDOWN if w as u16 == VK_INSERT && down(VK_SHIFT) => {
            paste();
            return 0;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if key(w as u16) {
                return 0;
            }
        }
        // Characters belonging to keys handled above; the control would beep at them.
        WM_CHAR if w < 32 && !matches!(w, 3 | 8 | 22 | 24 | 26) || w == 127 => return 0,
        WM_CHAR
            if w == 3 && text(h).starts_with('=') && {
                let c = caret(&text(h));
                c.0 == c.1
            } =>
        {
            return 0
        }
        WM_SYSCHAR if w != 32 => return 0,
        WM_CHAR => {
            let r = CallWindowProcW(EDIT_PROC.get(), h, m, w, l);
            app(|a| a.history.rewind());
            if w >= 32 {
                autocomplete()
            }
            return r;
        }
        WM_CONTEXTMENU => {
            main_menu();
            return 0;
        }
        _ => {}
    }
    CallWindowProcW(EDIT_PROC.get(), h, m, w, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_startup_word_is_asked_about() {
        let word = |name: &str| Word {
            name: name.into(),
            target: "x".into(),
            ..Default::default()
        };
        assert!(!runs_by_itself(&word("_startup")));
        assert!(runs_by_itself(&word("_displaychange")));
        assert!(!runs_by_itself(&word("np")));
    }

    #[test]
    fn a_command_keeps_the_words_it_started_with() {
        let list = |target: &str| {
            Rc::new(vec![Word {
                name: "a".into(),
                target: target.into(),
                ..Default::default()
            }])
        };
        let opens = |e: &Engine, target: &str| matches!(&e.run("a", RunAs::Normal)[0].action, Action::Open { target: t, .. } if t == target);
        app(|a| a.words = list("old"));
        engine(|e| {
            // Not a copy.
            assert_eq!(e.words.as_ptr(), words().as_ptr());
            app(|a| a.words = list("new"));
            assert!(opens(e, "old") && engine(|e| opens(e, "new")));
        });
        // Nobody else holds on to them.
        assert!(app(|a| Rc::get_mut(&mut a.words).is_some()));
        app(|a| a.words = Rc::default());
    }

    #[test]
    fn a_taken_hotkey_arrives_once_while_the_bar_is_busy() {
        // F24, which no keyboard here has and no program waits for.
        let tap = |flags: &[u32]| unsafe {
            let mut keys: Vec<INPUT> = vec![std::mem::zeroed(); flags.len()];
            for (k, f) in keys.iter_mut().zip(flags) {
                k.r#type = INPUT_KEYBOARD;
                k.Anonymous.ki = KEYBDINPUT {
                    wVk: VK_F24,
                    wScan: 0,
                    dwFlags: *f,
                    time: 0,
                    dwExtraInfo: 0,
                };
            }
            SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32) as usize
                == keys.len()
        };
        // This thread reads no messages until it counts them, like a bar with a lot to do.
        let count = || unsafe {
            let mut m: MSG = std::mem::zeroed();
            (0..)
                .take_while(|_| {
                    PeekMessageW(&mut m, BAR.get(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0
                })
                .count()
        };
        BAR.set(create(0, "STATIC", "", WS_POPUP, [0; 4], null_mut(), 0));
        HOOK_BAR.store(packed(Some((0, VK_F24 as u32))), Ordering::Relaxed);
        for _ in 0..20 {
            watch_keys(true);
            watch_keys(true);
            assert!(WATCH.with_borrow(Option::is_some));
            // Without a desktop to type on there is nothing more to see.
            if tap(&[0, 0, 0, KEYEVENTF_KEYUP]) {
                assert_eq!(count(), 1)
            }
            if tap(&[0, KEYEVENTF_KEYUP]) {
                assert_eq!(count(), 1)
            }
            watch_keys(false);
            watch_keys(false);
            assert!(WATCH.with_borrow(Option::is_none));
            tap(&[0, KEYEVENTF_KEYUP]);
            assert_eq!(count(), 0);
        }
        // Without the bar the key goes to other programs, and the hook still stops.
        watch_keys(true);
        unsafe {
            DestroyWindow(BAR.get());
        }
        tap(&[0, KEYEVENTF_KEYUP]);
        watch_keys(false);
        HOOK_BAR.store(0, Ordering::Relaxed);
        BAR.set(null_mut());
    }

    #[test]
    fn hotkeys_fit_in_one_number() {
        assert_eq!(packed(None), 0);
        assert_eq!(
            packed(Some((config::WIN | config::SHIFT, 0x51))),
            ((config::WIN | config::SHIFT) as u64) << 32 | 0x51
        );
    }
}
