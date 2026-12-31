//! The tooltip of one clock window (Windows, UI thread only).
//!
//! It is the plain Windows tooltip control, which watches the pointer itself,
//! shows after the user's hover delay and goes away on leaving and on a click.
//! Its text is written at the moment it is asked for. There is a timer only while
//! it is on screen, so that the text stays right.
use crate::bindings::*;
use crate::{
    calendar::{monitor_work_area, place_popup},
    clock_time, logging,
    render::{PixelSize, scale_dip},
    taskbar::probe::physical_rect,
    theme::SystemAppearance,
    time_zone::native::Rules,
};
use clock_core::{CompiledFormat, Times, next_delay};
use std::{
    cell::{Cell, RefCell},
    sync::Once,
};
use windows_core::{PCWSTR, PWSTR, w};

/// The only tool each control has.
const TOOL: UINT_PTR = 1;
/// Between the clock and its tooltip, at 96 DPI.
const GAP_DIP: i32 = 8;
/// Where a long line wraps, at 96 DPI.
const MAX_WIDTH_DIP: i32 = 480;
/// How long it shows under a resting pointer. While it is up, the control looks about
/// nine times a second whether the pointer has left, and without a time of its own it
/// stays up for as long as the pointer rests there.
const CLOSE_AFTER_MS: LPARAM = 10_000;

thread_local! {
    /// What every clock's tooltip says; `None` while tooltips are off.
    static FORMAT: RefCell<Option<CompiledFormat>> = const { RefCell::new(None) };
    /// The second zone of that format's parts.
    static ZONE: Cell<Option<Rules>> = const { Cell::new(None) };
    /// The calendar pop-up is open, which a tooltip would lie over.
    static SUPPRESSED: Cell<bool> = const { Cell::new(false) };
    /// The text the control was last given; it reads it after the callback.
    static TEXT: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
}

pub fn set_format(format: Option<&CompiledFormat>) {
    FORMAT.with(|current| *current.borrow_mut() = format.cloned());
}

pub fn set_zone(zone: Option<Rules>) {
    ZONE.set(zone);
}

fn now() -> Times {
    let local = clock_time::local_now();
    Times {
        local,
        second: ZONE.get().and_then(|zone| zone.at(local)),
    }
}

/// Show no tooltip while `suppressed`.
pub fn set_suppressed(suppressed: bool) {
    SUPPRESSED.set(suppressed);
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Light,
    Dark,
    /// Follows the contrast theme by itself.
    System,
}

pub struct Tooltip {
    hwnd: HWND,
    owner: HWND,
    look: Option<Look>,
}
impl Tooltip {
    /// A tooltip for the whole of `owner`. It is not an owned window: that
    /// would put it between the clocks, which are stacked on one another.
    /// `None`, and a clock without a tooltip, if Windows refuses.
    pub fn create(owner: HWND, x: i32, y: i32) -> Option<Self> {
        static CONTROLS: Once = Once::new();
        CONTROLS.call_once(|| {
            let classes = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_WIN95_CLASSES as u32,
            };
            // SAFETY: a correctly sized request that outlives the call.
            let _ = unsafe { InitCommonControlsEx(&classes) };
        });
        // SAFETY: a hidden popup of this thread, born on the clock's monitor so
        // that it takes that monitor's DPI.
        let hwnd = unsafe {
            CreateWindowExW(
                (WS_EX_TOPMOST | WS_EX_TOOLWINDOW) as u32,
                TOOLTIPS_CLASSW,
                PCWSTR::null(),
                WS_POPUP | (TTS_ALWAYSTIP | TTS_NOPREFIX) as u32,
                x,
                y,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        }
        .valid()?;
        let tooltip = Self {
            hwnd,
            owner,
            look: None,
        };
        let mut tool = tooltip.tool(0, 0);
        tool.uFlags = TTF_SUBCLASS as u32;
        // LPSTR_TEXTCALLBACK: ask the owner for the text each time.
        tool.lpszText = PWSTR(usize::MAX as *mut u16);
        // SAFETY: our own control; `tool` outlives the synchronous call.
        let added = unsafe {
            SendMessageW(
                hwnd,
                TTM_ADDTOOLW as u32,
                0,
                std::ptr::from_ref(&tool) as LPARAM,
            )
        };
        if added == 0 {
            logging::log("the clock's tooltip could not be set up");
            return None;
        }
        // SAFETY: our own control and plain values.
        unsafe {
            SendMessageW(
                hwnd,
                TTM_SETDELAYTIME as u32,
                TTDT_AUTOPOP as WPARAM,
                CLOSE_AFTER_MS,
            );
        }
        Some(tooltip)
    }

    fn tool(&self, width: i32, height: i32) -> TTTOOLINFOW {
        TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            hwnd: self.owner,
            uId: TOOL,
            rect: RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            ..Default::default()
        }
    }

    /// The part of the owner, from its top left corner, that shows the tooltip.
    pub fn set_area(&self, width: i32, height: i32) {
        let tool = self.tool(width, height);
        // SAFETY: our own control and window; `tool` outlives the call.
        unsafe {
            SendMessageW(
                self.hwnd,
                TTM_NEWTOOLRECTW as u32,
                0,
                std::ptr::from_ref(&tool) as LPARAM,
            );
            let wrap = scale_dip(MAX_WIDTH_DIP, GetDpiForWindow(self.owner));
            // A width also makes the control honour line breaks.
            SendMessageW(self.hwnd, TTM_SETMAXTIPWIDTH as u32, 0, wrap as LPARAM);
        }
    }

    pub fn dismiss(&self) {
        // SAFETY: our own control.
        unsafe {
            SendMessageW(self.hwnd, TTM_POP as u32, 0, 0);
        }
    }

    /// Light or dark as the taskbar is.
    pub fn dress(&mut self, appearance: SystemAppearance) {
        let look = match appearance {
            SystemAppearance::Light => Look::Light,
            SystemAppearance::Dark | SystemAppearance::Accent { .. } => Look::Dark,
            SystemAppearance::HighContrast { .. } => Look::System,
        };
        if self.look == Some(look) {
            return;
        }
        self.look = Some(look);
        let theme = match look {
            Look::Light => w!("Explorer"),
            Look::Dark => w!("DarkMode_Explorer"),
            Look::System => PCWSTR::null(),
        };
        // SAFETY: our own control; the theme names are static.
        let _ = unsafe { SetWindowTheme(self.hwnd, theme, PCWSTR::null()) };
    }
}
impl Drop for Tooltip {
    fn drop(&mut self) {
        // SAFETY: a window created and owned by this thread.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// The text now, as the control takes it; empty shows no tooltip.
fn text() -> String {
    if SUPPRESSED.get() {
        return String::new();
    }
    FORMAT.with(|format| {
        format
            .borrow()
            .as_ref()
            .and_then(|format| format.render(now()).ok())
            .map_or_else(String::new, |text| text.lines.join("\r\n"))
    })
}

/// Above the clock, or beside it on the side that has room, like the calendar.
fn place(tooltip: HWND, owner: HWND) -> bool {
    let rect = |window| {
        let mut rect = RECT::default();
        // SAFETY: live output buffer; a stale handle fails.
        unsafe { GetWindowRect(window, &mut rect) }
            .as_bool()
            .then(|| physical_rect(rect))
            .flatten()
    };
    let (Some(anchor), Some(size)) = (rect(owner), rect(tooltip)) else {
        return false;
    };
    let Ok(area) = monitor_work_area(anchor) else {
        return false;
    };
    // SAFETY: a query of our own window.
    let gap = scale_dip(GAP_DIP, unsafe { GetDpiForWindow(owner) });
    let at = place_popup(anchor, area, PixelSize::of(size), gap);
    // SAFETY: moves our own control without activating it.
    unsafe {
        SetWindowPos(
            tooltip,
            Some(HWND_TOPMOST),
            at.left(),
            at.top(),
            0,
            0,
            (SWP_NOSIZE | SWP_NOACTIVATE) as u32,
        )
    }
    .as_bool()
}

/// Wake at the next change of the text. The timer is known by its tooltip.
fn arm(tooltip: HWND, owner: HWND) {
    let Some(delay) = FORMAT.with(|format| {
        format
            .borrow()
            .as_ref()
            .map(|format| next_delay(now(), format.cadence()))
    }) else {
        return;
    };
    let millis = delay.as_millis().clamp(1, 0x7FFF_FFFF) as u32;
    // SAFETY: a timer of our own window; if it cannot be set, the text merely
    // waits until the tooltip is next shown.
    unsafe {
        SetTimer(Some(owner), tooltip as UINT_PTR, millis, None);
    }
}

fn disarm(tooltip: HWND, owner: HWND) {
    // SAFETY: a timer of our own window, which may not be running.
    unsafe {
        let _ = KillTimer(Some(owner), tooltip as UINT_PTR);
    }
}

/// `WM_NOTIFY` of a clock window. `None` if it is not from its tooltip.
///
/// # Safety
/// `lp` must be the message's parameter, during the message.
pub(crate) unsafe fn notify(owner: HWND, lp: LPARAM) -> Option<LRESULT> {
    // SAFETY: every `WM_NOTIFY` points to a header, and the tooltip codes to
    // their structures, for the duration of the message.
    unsafe {
        let header = &*(lp as *const NMHDR);
        let tooltip = header.hwndFrom;
        match header.code {
            TTN_GETDISPINFOW => {
                let info = &mut *(lp as *mut NMTTDISPINFOW);
                TEXT.with(|buffer| {
                    let mut buffer = buffer.borrow_mut();
                    buffer.clear();
                    buffer.extend(text().encode_utf16().chain(Some(0)));
                    info.lpszText = PWSTR(buffer.as_mut_ptr());
                });
                Some(0)
            }
            TTN_SHOW => {
                arm(tooltip, owner);
                Some(LRESULT::from(place(tooltip, owner)))
            }
            TTN_POP => {
                disarm(tooltip, owner);
                Some(0)
            }
            _ => None,
        }
    }
}

/// `WM_TIMER` of a clock window, whose only timers are its tooltip's: write the
/// text again while the tooltip is on screen.
pub(crate) fn timer(owner: HWND, id: WPARAM) {
    let tooltip = id as HWND;
    // SAFETY: a visibility query; a destroyed tooltip reads as hidden.
    if !unsafe { IsWindowVisible(tooltip) }.as_bool() {
        disarm(tooltip, owner);
        return;
    }
    // SAFETY: our own control.
    unsafe {
        SendMessageW(tooltip, TTM_UPDATE as u32, 0, 0);
    }
    // Updating puts it back by the pointer.
    place(tooltip, owner);
    arm(tooltip, owner);
}
