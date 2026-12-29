//! The standard Windows dialogs and shell calls of Settings (UI thread only,
//! outside any window callback).
use crate::{apartment::Apartment, bindings::*};
use clock_core::FontColor;
use std::{os::windows::ffi::OsStrExt, path::Path};
use windows_core::{PCWSTR, PWSTR, w};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// The Windows color dialog, starting at `start`; `None` on cancel or error.
pub(crate) fn choose_color(owner: HWND, start: Option<FontColor>) -> Option<FontColor> {
    let current = start.map_or(0, |c| {
        COLORREF::from(c.r) | COLORREF::from(c.g) << 8 | COLORREF::from(c.b) << 16
    });
    // ChooseColorW requires lpCustColors to point at 16 valid values; a NULL
    // there crashes the dialog on Windows. The array need not outlive the call.
    let mut custom = [0 as COLORREF; 16];
    let mut dialog = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: current,
        lpCustColors: custom.as_mut_ptr(),
        Flags: (CC_FULLOPEN | CC_RGBINIT) as u32,
        ..Default::default()
    };
    // SAFETY: the structure and its 16 custom colors outlive the modal call.
    unsafe { ChooseColorW(&mut dialog) }.as_bool().then(|| {
        let value = dialog.rgbResult;
        FontColor::new(value as u8, (value >> 8) as u8, (value >> 16) as u8)
    })
}

/// The standard file picker, for the click-action path. `None` on cancel.
pub(crate) fn browse_program(owner: HWND) -> Option<String> {
    let mut buffer = vec![0u16; 1024];
    // Double-NUL-terminated filter list, plus its own terminating NUL.
    let filter = wide("Programs and documents\0*.exe;*.lnk;*.bat;*.cmd;*.msc;*\0\0");
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        Flags: (OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR) as u32,
        ..Default::default()
    };
    let _com = Apartment::enter();
    // SAFETY: GetOpenFileNameW fills in lpstrFile; the buffers outlive the call
    // and no borrowed state crosses it.
    let ok = unsafe { GetOpenFileNameW(&mut dialog) };
    ok.as_bool()
        .then(|| {
            let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            String::from_utf16_lossy(&buffer[..len])
        })
        .filter(|text| !text.trim().is_empty())
}

/// A Yes or No question; true for Yes.
pub(crate) fn confirm(owner: HWND, title: &str, question: &str) -> bool {
    let (text, title) = (wide(question), wide(title));
    // SAFETY: a modal box owned by our window; the strings outlive the call.
    unsafe {
        MessageBoxW(
            Some(owner),
            PCWSTR(text.as_ptr()),
            PCWSTR(title.as_ptr()),
            (MB_YESNO | MB_ICONQUESTION) as u32,
        ) == IDYES
    }
}

/// Whether to turn template links on. `None` when the box could not be shown, so
/// that nothing is remembered. No is the default button: registering needs a
/// deliberate Yes.
pub(crate) fn ask_template_links(owner: HWND, question: &str) -> Option<bool> {
    let text = wide(question);
    // SAFETY: as in `confirm`.
    let answer = unsafe {
        MessageBoxW(
            Some(owner),
            PCWSTR(text.as_ptr()),
            w!("ElevenClock-rs"),
            (MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) as u32,
        )
    };
    match answer {
        IDYES => Some(true),
        IDNO => Some(false),
        _ => None,
    }
}

fn shell_open(owner: Option<HWND>, target: &[u16]) -> bool {
    let _com = Apartment::enter();
    // SAFETY: a live NUL-terminated address or checked folder; nothing in it is
    // run by this app.
    let result = unsafe {
        ShellExecuteW(
            owner,
            w!("open"),
            PCWSTR(target.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute returns a value greater than 32 on success, not an owned
    // instance handle or a GetLastError result.
    result as isize > 32
}

/// Open a web address in the default browser. The caller vouches for it: a fixed
/// address, a validated release page or a validated template link.
pub(crate) fn open_url(owner: Option<HWND>, url: &str) -> bool {
    shell_open(owner, &wide(url))
}

fn folder_name(folder: &Path) -> Vec<u16> {
    folder.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// Show the app's log folder.
pub(crate) fn open_log_folder(owner: Option<HWND>) -> bool {
    crate::logging::directory()
        .filter(|folder| folder.is_dir())
        .is_some_and(|folder| shell_open(owner, &folder_name(&folder)))
}

/// Create the themes folder if need be, and show it. The user asked for both.
pub(crate) fn open_themes_folder(owner: Option<HWND>) -> bool {
    use crate::calendar::themes;
    let opened = themes::folder().is_ok_and(|folder| {
        std::fs::create_dir_all(&folder).is_ok()
            && themes::check_folder(&folder).is_ok()
            && shell_open(owner, &folder_name(&folder))
    });
    if !opened {
        crate::logging::log("the themes folder could not be opened");
    }
    opened
}
