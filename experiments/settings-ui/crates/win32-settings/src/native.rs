#![cfg(windows)]
#![allow(unsafe_op_in_unsafe_fn)]

use exp_model::{
    LaunchOptions, TOKEN_HELP, ThemeChoice, evaluate, now_local, preset_format, preset_labels,
    sample_font_families,
};
use std::cell::RefCell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_WINDOW, CreateSolidBrush, GetSysColorBrush, HBRUSH, HDC, InvalidateRect, SetBkColor,
    SetTextColor, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
};
use windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
use windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, GetKeyState, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS_NAME: &str = "ElevenClockSettingsExperimentWin32";
const ID_PRESET: i32 = 1201;
const ID_FORMAT: i32 = 1202;
const ID_ERROR: i32 = 1203;
const ID_PREVIEW: i32 = 1204;
const ID_TOKENS: i32 = 1205;
const ID_FONT: i32 = 1206;
const ID_THEME: i32 = 1207;
const ID_CLOSE: i32 = 1208;

thread_local! {
    static STATE: RefCell<UiState> = RefCell::new(UiState::new());
}

struct UiState {
    options: LaunchOptions,
    hwnd: HWND,
    format: String,
    dark: bool,
    remaining_cycles: u32,
    ready_marked: bool,
}

impl UiState {
    fn new() -> Self {
        Self {
            options: LaunchOptions::default(),
            hwnd: ptr::null_mut(),
            format: exp_model::PageState::default().format,
            dark: false,
            remaining_cycles: 0,
            ready_marked: false,
        }
    }
}

pub fn run(options: LaunchOptions) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);
    }

    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.remaining_cycles = options.cycles;
        state.options = options;
        state.dark = matches!(state.options.theme, ThemeChoice::Dark);
    });

    loop {
        create_window();
        message_loop();
        let again = STATE.with(|state| {
            let mut state = state.borrow_mut();
            if state.remaining_cycles > 0 {
                state.remaining_cycles -= 1;
                state.ready_marked = false;
                true
            } else if state.options.keep_alive {
                // Window is gone; stay alive so the sampler can read post-close memory.
                false
            } else {
                false
            }
        });
        if again {
            continue;
        }
        let keep_alive = STATE.with(|state| state.borrow().options.keep_alive);
        if keep_alive {
            // Block until the process is killed by the measurement script.
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        }
        break;
    }
}

fn create_window() {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let class = wide(CLASS_NAME);
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let title = wide("ElevenClock-rs Settings experiment (Win32)");
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW | WS_EX_CONTROLPARENT,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            680,
            620,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        STATE.with(|state| state.borrow_mut().hwnd = hwnd);
        apply_theme(hwnd);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        refresh();
    }
}

fn message_loop() {
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            if STATE.with(|state| {
                let hwnd = state.borrow().hwnd;
                IsDialogMessageW(hwnd, &msg) != 0
            }) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            create_controls(hwnd);
            refresh();
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as i32;
            let code = ((wparam >> 16) & 0xffff) as u32;
            match id {
                ID_PRESET if code == CBN_SELCHANGE => {
                    let index = SendMessageW(control(hwnd, ID_PRESET), CB_GETCURSEL, 0, 0) as usize;
                    if let Some(format) = preset_format(index) {
                        STATE.with(|state| state.borrow_mut().format = format.to_owned());
                        set_text(
                            control(hwnd, ID_FORMAT),
                            &STATE.with(|s| s.borrow().format.clone()),
                        );
                        refresh();
                    }
                }
                ID_FORMAT if code == EN_CHANGE => {
                    STATE.with(|state| {
                        state.borrow_mut().format = get_text(control(hwnd, ID_FORMAT));
                    });
                    refresh();
                }
                ID_THEME if code == CBN_SELCHANGE => {
                    let index = SendMessageW(control(hwnd, ID_THEME), CB_GETCURSEL, 0, 0);
                    STATE.with(|state| {
                        let mut state = state.borrow_mut();
                        state.options.theme = match index {
                            1 => ThemeChoice::Light,
                            2 => ThemeChoice::Dark,
                            3 => ThemeChoice::HighContrast,
                            _ => ThemeChoice::System,
                        };
                        state.dark = matches!(state.options.theme, ThemeChoice::Dark);
                    });
                    apply_theme(hwnd);
                    InvalidateRect(hwnd, ptr::null(), 1);
                }
                ID_CLOSE if code == BN_CLICKED => {
                    DestroyWindow(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_KEYDOWN if wparam == 0x09 => {
            // VK_TAB: keep multiline edits from swallowing Tab.
            let shift = GetKeyState(0x10) < 0;
            let next = GetNextDlgTabItem(hwnd, GetFocus(), shift as i32);
            if !next.is_null() {
                SetFocus(next);
            }
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dark = STATE.with(|state| state.borrow().dark);
            if dark {
                let hdc = wparam as HDC;
                SetTextColor(hdc, 0x00FFFFFF);
                SetBkColor(hdc, 0x00202020);
                return CreateSolidBrush(0x00202020) as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            let result = DefWindowProcW(hwnd, msg, wparam, lparam);
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                if !state.ready_marked {
                    state.options.mark_ready();
                    state.ready_marked = true;
                }
            });
            result
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_controls(hwnd: HWND) {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        label(hwnd, instance, "&Preset:", 16, 16, 80, 20);
        combo(hwnd, instance, ID_PRESET, 100, 12, 540, 200, false);
        for label in preset_labels() {
            add_combo(control(hwnd, ID_PRESET), &label);
        }
        label(
            hwnd,
            instance,
            "&Format (press Enter for a second line):",
            16,
            44,
            400,
            20,
        );
        edit(hwnd, instance, ID_FORMAT, 16, 68, 624, 56, true, false);
        label_id(hwnd, instance, ID_ERROR, "", 16, 128, 624, 36);
        label(hwnd, instance, "Pre&view:", 16, 168, 80, 20);
        edit(hwnd, instance, ID_PREVIEW, 16, 190, 624, 90, true, true);
        label(hwnd, instance, "&Tokens:", 16, 286, 80, 20);
        edit(hwnd, instance, ID_TOKENS, 16, 308, 624, 110, true, true);
        set_text(control(hwnd, ID_TOKENS), &TOKEN_HELP.replace('\n', "\r\n"));
        label(
            hwnd,
            instance,
            "Font &family (editable dropdown):",
            16,
            426,
            240,
            20,
        );
        combo(hwnd, instance, ID_FONT, 260, 422, 380, 200, true);
        for family in sample_font_families() {
            add_combo(control(hwnd, ID_FONT), &family);
        }
        set_text(control(hwnd, ID_FONT), "Segoe UI");
        label(hwnd, instance, "&Theme:", 16, 458, 80, 20);
        combo(hwnd, instance, ID_THEME, 100, 454, 200, 160, false);
        for name in ["System", "Light", "Dark", "High contrast"] {
            add_combo(control(hwnd, ID_THEME), name);
        }
        let theme_index = STATE.with(|state| match state.borrow().options.theme {
            ThemeChoice::System => 0,
            ThemeChoice::Light => 1,
            ThemeChoice::Dark => 2,
            ThemeChoice::HighContrast => 3,
        });
        SendMessageW(control(hwnd, ID_THEME), CB_SETCURSEL, theme_index, 0);
        button(hwnd, instance, ID_CLOSE, "&Close", 540, 452, 100, 28);
        let format = STATE.with(|state| state.borrow().format.clone());
        set_text(control(hwnd, ID_FORMAT), &format);
        SendMessageW(
            control(hwnd, ID_PRESET),
            CB_SETCURSEL,
            exp_model::preset_index(&format),
            0,
        );
    }
}

fn refresh() {
    STATE.with(|state| {
        let state = state.borrow();
        let eval = evaluate(&state.format, now_local());
        unsafe {
            set_text(
                control(state.hwnd, ID_PREVIEW),
                &eval.preview.replace('\n', "\r\n"),
            );
            set_text(
                control(state.hwnd, ID_ERROR),
                eval.error.as_deref().unwrap_or(""),
            );
            SendMessageW(control(state.hwnd, ID_PRESET), CB_SETCURSEL, eval.preset, 0);
        }
    });
}

fn apply_theme(hwnd: HWND) {
    let dark = STATE.with(|state| state.borrow().dark);
    unsafe {
        let value: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &value as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        let brush = if dark {
            CreateSolidBrush(0x00202020)
        } else {
            GetSysColorBrush(COLOR_WINDOW)
        };
        SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, brush as isize);
    }
}

unsafe fn control(parent: HWND, id: i32) -> HWND {
    GetDlgItem(parent, id)
}

unsafe fn label(parent: HWND, instance: HINSTANCE, text: &str, x: i32, y: i32, w: i32, h: i32) {
    label_id(parent, instance, -1, text, x, y, w, h);
}

unsafe fn label_id(
    parent: HWND,
    instance: HINSTANCE,
    id: i32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) {
    let class = wide("STATIC");
    let text = wide(text);
    CreateWindowExW(
        0,
        class.as_ptr(),
        text.as_ptr(),
        WS_CHILD | WS_VISIBLE,
        x,
        y,
        w,
        h,
        parent,
        id as usize as _,
        instance,
        ptr::null(),
    );
}

unsafe fn edit(
    parent: HWND,
    instance: HINSTANCE,
    id: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    multiline: bool,
    readonly: bool,
) {
    let class = wide("EDIT");
    let mut style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOVSCROLL as u32;
    if multiline {
        style |= (ES_MULTILINE | ES_WANTRETURN) as u32 | WS_VSCROLL;
    } else {
        style |= ES_AUTOHSCROLL as u32;
    }
    if readonly {
        style |= ES_READONLY as u32;
    }
    CreateWindowExW(
        WS_EX_CLIENTEDGE,
        class.as_ptr(),
        ptr::null(),
        style,
        x,
        y,
        w,
        h,
        parent,
        id as usize as _,
        instance,
        ptr::null(),
    );
}

unsafe fn combo(
    parent: HWND,
    instance: HINSTANCE,
    id: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    editable: bool,
) {
    let class = wide("COMBOBOX");
    let style = WS_CHILD
        | WS_VISIBLE
        | WS_TABSTOP
        | WS_VSCROLL
        | if editable {
            CBS_DROPDOWN as u32
        } else {
            CBS_DROPDOWNLIST as u32
        };
    CreateWindowExW(
        0,
        class.as_ptr(),
        ptr::null(),
        style,
        x,
        y,
        w,
        h,
        parent,
        id as usize as _,
        instance,
        ptr::null(),
    );
}

unsafe fn button(
    parent: HWND,
    instance: HINSTANCE,
    id: i32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) {
    let class = wide("BUTTON");
    let text = wide(text);
    CreateWindowExW(
        0,
        class.as_ptr(),
        text.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        x,
        y,
        w,
        h,
        parent,
        id as usize as _,
        instance,
        ptr::null(),
    );
}

unsafe fn add_combo(hwnd: HWND, text: &str) {
    let text = wide(text);
    SendMessageW(hwnd, CB_ADDSTRING, 0, text.as_ptr() as LPARAM);
}

unsafe fn set_text(hwnd: HWND, text: &str) {
    let text = wide(text);
    SetWindowTextW(hwnd, text.as_ptr());
}

unsafe fn get_text(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    let mut buf = vec![0u16; (len + 1) as usize];
    GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..len as usize]).replace("\r\n", "\n")
}

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value).encode_wide().chain(Some(0)).collect()
}
