//! The Settings window on Windows (UI thread only): the window and its drawing,
//! the edit controls, the preview's own windows and the open list.
//!
//! Everything exists only while the window is open. It has no timer or thread.
//! Window procedures queue [`Event`]s, or repaint from the state they own when
//! Windows runs a loop of its own, as while the window is being sized;
//! [`SettingsWindow::service`] acts on the queue outside the callbacks.
use super::{
    Font, Id, Page,
    paint::{Align, Cmd, edit_rect, list_metrics, paint, paint_popup},
    provider::{
        ENTRY, Element, LIST, Request, Role, SettingsAccessible, Snapshot, WM_SETTINGS_AUTOMATION,
        picture_object,
    },
    scene::{
        FIELDS, Field, Kind, MINIMUM_SIZE, Measure, PREFERRED_CONTAINED_SIZE, PREFERRED_GUIDE_SIZE,
        PREFERRED_SIZE, PageData, Scene, Scroll, Widget, layout,
    },
    session::{Effect, Host, Open, PreviewTaskbar, Session, dimmed, title},
    theme::{Appearance, Chrome, SystemColors},
    view::{Act, Key, Modifiers, View, place_list},
};
use crate::{
    accessibility::{is_root_object, return_object},
    bindings::*,
    calendar::CalendarPictureSurface,
    matching,
    preferences_store::PreferencesStore,
    render::{
        BASE_DPI, PaintOutcome, PaintRequest, PixelSize, RenderError, Renderer, WorstCase,
        native::{ClockSurface, RECREATE_TARGET, color, native},
        scale_dip,
    },
    settings_model::{
        LINKS_QUESTION, PROBLEM_URL, PreviewClock, RECOVERY_QUESTION, SettingsController,
        USER_GUIDE_URL, delete_question,
    },
    support::{Clipboard, ClipboardError, WindowsClipboard},
    theme::{self, Rgb, SystemAppearance, TaskbarColors, clock_palette},
    ui::{
        ClientRect, dialogs,
        native::{
            LONGEST_WAIT, Target, to_d2d_rect, to_d2d_stroke_rect, to_rounded_rect,
            unpack_client_point,
        },
    },
    update_check, whats_new,
};
use clock_core::{
    ClockText, CompiledFormat, FontColor, PhysicalRect, TextAlignment, TextStyle,
    design::SharedDesign,
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    time::Instant,
};
use windows_core::{PCWSTR, w};

const CLASS_NAME: PCWSTR = w!("ElevenClock-rs.Settings");
const PREVIEW_CLASS: PCWSTR = w!("ElevenClock-rs.SettingsPreview");
const LIST_CLASS: PCWSTR = w!("ElevenClock-rs.SettingsList");
/// Posted to our own window so that a loop blocked in `GetMessageW` returns
/// after a *sent* message queued an event.
const WM_SETTINGS_WAKE: u32 = WM_APP as u32 + 1;
/// The control id of the first of [`FIELDS`]; the others follow.
const FIRST_FIELD: isize = 100;
/// Far past any line the window draws.
const MEASURE_BOX: f32 = 16_384.0;

#[derive(Clone, Copy, Debug)]
enum Event {
    PointerMove(i32, i32),
    PointerLeave,
    PointerDown(i32, i32),
    PointerUp(i32, i32),
    CancelPress,
    ListHover(i32),
    ListClick(i32),
    /// An edit control's text changed.
    Edited,
    /// An edit control has the keyboard.
    EditFocused(Id),
    CloseList,
    /// The window moved, or a color or font setting changed.
    Refresh,
    Paint,
    /// The window itself has the keyboard, which an edit control may be due.
    Focused,
    Automation(Request),
    Close,
}

thread_local! {
    /// Queued from window procedures; borrowed only to push and drain.
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    /// What is on screen. Owned here so that the window can repaint itself
    /// while Windows runs a sizing loop; never borrowed across a call that can
    /// dispatch a message to the main window's painting.
    static SURFACE: RefCell<Option<Surface>> = const { RefCell::new(None) };
    static MAIN: Cell<usize> = const { Cell::new(0) };
    /// Text color, background color and brush of the edit controls.
    static EDIT_COLORS: Cell<(u32, u32, usize)> = const { Cell::new((0, 0, 0)) };
    static TRACKING_MOUSE: Cell<bool> = const { Cell::new(false) };
    /// What was last read from the taskbar, until something may have changed it.
    static TASKBAR: Cell<Option<PreviewTaskbar>> = const { Cell::new(None) };
    static ACCESSIBLE: RefCell<Option<Rc<SettingsAccessible>>> = const { RefCell::new(None) };
    static SNAPSHOT: RefCell<Snapshot> = RefCell::new(Snapshot::default());
}
#[cfg(test)]
thread_local! {
    /// For each wait for a frame, whether the window was up.
    pub(crate) static WAITS: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
    /// How many times the window was laid out and drawn.
    pub(crate) static FRAMES: Cell<u32> = const { Cell::new(0) };
}

/// Where the wheel has come to, and what is on screen of it.
#[cfg(test)]
pub(crate) fn scrolled() -> (Scroll, Scroll) {
    with_surface(|surface| (surface.view.scroll, surface.scene.controls.scroll())).expect("open")
}

pub(crate) fn main_window() -> HWND {
    MAIN.get() as HWND
}

fn push(event: Event) {
    EVENTS.with_borrow_mut(|queue| queue.push_back(event));
    // SAFETY: posting to our own window; a failure only delays handling.
    let _ = unsafe { PostMessageW(Some(main_window()), WM_SETTINGS_WAKE, 0, 0) };
}

fn next_event() -> Option<Event> {
    EVENTS.with_borrow_mut(VecDeque::pop_front)
}

fn with_surface<R>(f: impl FnOnce(&mut Surface) -> R) -> Option<R> {
    SURFACE.with(|slot| slot.try_borrow_mut().ok()?.as_mut().map(f))
}

fn colorref(rgb: Rgb) -> u32 {
    u32::from(rgb.r) | u32::from(rgb.g) << 8 | u32::from(rgb.b) << 16
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn dpi_of(hwnd: HWND) -> u32 {
    // SAFETY: a plain query.
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => BASE_DPI,
        dpi => dpi,
    }
}

fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut rect = RECT::default();
    // SAFETY: `rect` is writable.
    let _ = unsafe { GetClientRect(hwnd, &mut rect) };
    (rect.right - rect.left, rect.bottom - rect.top)
}

fn client_origin(hwnd: HWND) -> (i32, i32) {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: `point` is writable.
    let _ = unsafe { ClientToScreen(hwnd, &mut point) };
    (point.x, point.y)
}

fn work_area(monitor: HMONITOR) -> ClientRect {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is correctly sized and writable.
    let _ = unsafe { GetMonitorInfoW(monitor, &mut info) };
    let w = info.rcWork;
    ClientRect {
        left: w.left,
        top: w.top,
        right: w.right,
        bottom: w.bottom,
    }
}

fn monitor_of(hwnd: HWND) -> HMONITOR {
    // SAFETY: a plain query.
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST as u32) }
}

/// The colors of the window: the Windows mode for apps, the accent color, and
/// the system colors in high contrast.
pub fn system_appearance() -> Appearance {
    if matches!(
        theme::system_appearance(),
        SystemAppearance::HighContrast { .. }
    ) {
        let system = |index: i32| {
            // SAFETY: documented color indices.
            let value = unsafe { GetSysColor(index) };
            Rgb::new(value as u8, (value >> 8) as u8, (value >> 16) as u8)
        };
        return Appearance::HighContrast(SystemColors {
            window: system(COLOR_WINDOW),
            window_text: system(COLOR_WINDOWTEXT),
            button: system(COLOR_BTNFACE),
            button_text: system(COLOR_BTNTEXT),
            highlight: system(COLOR_HIGHLIGHT),
            highlight_text: system(COLOR_HIGHLIGHTTEXT),
            gray_text: system(COLOR_GRAYTEXT),
        });
    }
    let mut light = 1u32;
    let mut size = 4u32;
    // SAFETY: the buffer and size describe `light`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD as u32,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut size),
        )
    };
    let dark = status == 0 && light == 0;
    // Eight colors from the lightest to the darkest, four bytes each. Windows
    // uses a lighter one on dark surfaces and a darker one on light ones.
    let mut palette = [0u8; 32];
    let mut size = palette.len() as u32;
    // SAFETY: the buffer and size describe `palette`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent"),
            w!("AccentPalette"),
            RRF_RT_REG_BINARY as u32,
            None,
            Some(palette.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let at = if dark { 1 } else { 4 } * 4;
    let accent = (status == 0 && size as usize >= at + 3)
        .then(|| Rgb::new(palette[at], palette[at + 1], palette[at + 2]));
    Appearance::Normal { dark, accent }
}

/// The taskbar on the monitor of the open window, or the main one, as its clock
/// would see it: for [`Host::preview_taskbar`]. The screen is read once and
/// again only after the window moved or an appearance setting changed.
pub fn preview_taskbar() -> PreviewTaskbar {
    if let Some(known) = TASKBAR.get() {
        return known;
    }
    let read = read_taskbar();
    // Without a window there is nothing that would forget it again.
    if !main_window().is_null() {
        TASKBAR.set(Some(read));
    }
    read
}

fn read_taskbar() -> PreviewTaskbar {
    let system = theme::system_appearance();
    let window = main_window();
    // SAFETY: plain window queries.
    let (monitor, taskbar) = unsafe {
        let monitor = if window.is_null() {
            MonitorFromWindow(std::ptr::null_mut(), MONITOR_DEFAULTTOPRIMARY as u32)
        } else {
            monitor_of(window)
        };
        let primary = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null());
        let mut found = (!primary.is_null() && monitor_of(primary) == monitor).then_some(primary);
        let mut after = std::ptr::null_mut();
        while found.is_none() {
            after = FindWindowExW(None, Some(after), w!("Shell_SecondaryTrayWnd"), None);
            if after.is_null() {
                break;
            }
            found = (monitor_of(after) == monitor).then_some(after);
        }
        (monitor, found)
    };
    let mut height = 48;
    let colors = taskbar.and_then(|taskbar| {
        let mut rect = RECT::default();
        // SAFETY: `rect` is writable.
        unsafe { GetWindowRect(taskbar, &mut rect) }.ok().ok()?;
        let dpi = dpi_of(taskbar);
        height = ((rect.bottom - rect.top) * 96 / dpi as i32).clamp(24, 72);
        let bar = PhysicalRect::new(
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        )
        .ok()?;
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is correctly sized and writable.
        unsafe { GetMonitorInfoW(monitor, &mut info) }.ok().ok()?;
        let m = info.rcMonitor;
        let screen = PhysicalRect::new(m.left, m.top, m.right - m.left, m.bottom - m.top).ok()?;
        let sample = matching::free_regions(bar, screen, &[], None, None, dpi)
            .into_iter()
            .find_map(|region| {
                crate::runtime::native::read_region(taskbar, region, matching::FREE_SHARE)
            })?;
        Some(TaskbarColors {
            background: sample.background,
            edge: sample.edge,
            text: theme::text_color(system, sample.background, None),
        })
    });
    PreviewTaskbar {
        system,
        colors,
        slot: (80, height),
    }
}

/// DirectWrite measurement for the layout.
struct Text {
    renderer: Renderer,
    formats: RefCell<HashMap<(Font, u32, bool, bool), IDWriteTextFormat>>,
    dpi: Cell<u32>,
}
impl Text {
    fn format(&self, font: Font, center: bool, wrap: bool) -> Option<IDWriteTextFormat> {
        let dpi = self.dpi.get();
        let key = (font, dpi, center, wrap);
        if let Some(found) = self.formats.borrow().get(&key) {
            return Some(found.clone());
        }
        let style = TextStyle {
            bold: font.bold(),
            italic: false,
            alignment: if center {
                TextAlignment::Center
            } else {
                TextAlignment::Left
            },
        };
        let px = scale_dip(font.size_dip(), dpi) as f32;
        let format = self
            .renderer
            .text_format_family(font.family(), px, style)
            .ok()?;
        if wrap {
            // SAFETY: a valid format of this thread.
            unsafe { format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP) }
                .ok()
                .ok()?;
        } else {
            self.renderer.trim_with_ellipsis(&format).ok()?;
        }
        self.formats.borrow_mut().insert(key, format.clone());
        Some(format)
    }
    fn size(&self, text: &str, font: Font, width: Option<i32>) -> (i32, i32) {
        let measured = self
            .format(font, false, width.is_some())
            .and_then(|format| {
                let width = width.map_or(MEASURE_BOX, |w| w as f32);
                self.renderer
                    .metrics(&format, text, width, MEASURE_BOX)
                    .ok()
            });
        measured.map_or((0, 0), |(_, metrics)| {
            (
                metrics.widthIncludingTrailingWhitespace.ceil() as i32,
                metrics.height.ceil() as i32,
            )
        })
    }
}
impl Measure for Text {
    fn width(&self, text: &str, font: Font) -> i32 {
        self.size(text, font, None).0
    }
    fn line(&self, font: Font) -> i32 {
        self.size("Ag", font, None).1
    }
    fn block(&self, text: &str, font: Font, width: i32) -> i32 {
        self.size(text, font, Some(width.max(1))).1
    }
}

/// Replay `cmds` on `target`.
fn draw(
    text: &Text,
    target: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    cmds: &[Cmd],
) -> Result<(), RenderError> {
    let set = |rgb: Rgb| {
        let value = color(rgb);
        // SAFETY: `value` outlives the call.
        unsafe { brush.SetColor(&value) };
    };
    // Layouts first, so that a failure never leaves a BeginDraw open.
    let mut layouts = Vec::new();
    for cmd in cmds {
        if let Cmd::Text {
            rect,
            text: value,
            font,
            align,
            wrap,
            ..
        } = cmd
        {
            let format = text
                .format(*font, *align == Align::Center, *wrap)
                .ok_or(RenderError::InvalidScale)?;
            layouts.push(text.renderer.text_layout(
                &format,
                value,
                rect.width().max(0) as f32,
                rect.height().max(0) as f32,
            )?);
        }
    }
    let mut layouts = layouts.iter();
    // SAFETY: every call is between BeginDraw and EndDraw on the UI thread, and
    // each clip that is pushed is popped by the matching command.
    unsafe {
        target.BeginDraw();
        for cmd in cmds {
            match cmd {
                Cmd::Rect {
                    rect,
                    radius,
                    fill,
                    stroke,
                } => {
                    let radius = *radius as f32;
                    if let Some(fill) = fill {
                        set(*fill);
                        if radius > 0.0 {
                            target.FillRoundedRectangle(&to_rounded_rect(*rect, radius), brush);
                        } else {
                            target.FillRectangle(&to_d2d_rect(*rect), brush);
                        }
                    }
                    if let Some((edge, width)) = stroke {
                        set(*edge);
                        let width = *width as f32;
                        let inside = to_d2d_stroke_rect(*rect, width);
                        if radius > 0.0 {
                            let rounded = D2D1_ROUNDED_RECT {
                                rect: inside,
                                radiusX: (radius - width / 2.0).max(0.0),
                                radiusY: (radius - width / 2.0).max(0.0),
                            };
                            target.DrawRoundedRectangle(&rounded, brush, width, None);
                        } else {
                            target.DrawRectangle(&inside, brush, width, None);
                        }
                    }
                }
                Cmd::Line {
                    from,
                    to,
                    width,
                    color,
                } => {
                    set(*color);
                    let point = |(x, y): (i32, i32)| windows_numerics::Vector2 {
                        x: x as f32,
                        y: y as f32,
                    };
                    target.DrawLine(point(*from), point(*to), brush, *width as f32, None);
                }
                Cmd::Text { rect, color, .. } => {
                    set(*color);
                    if let Some(layout) = layouts.next() {
                        target.DrawTextLayout(
                            windows_numerics::Vector2 {
                                x: rect.left as f32,
                                y: rect.top as f32,
                            },
                            layout,
                            brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                }
                // The edit controls draw their own text.
                Cmd::EditText { .. } => {}
                Cmd::Clip(rect) => target
                    .PushAxisAlignedClip(&to_d2d_rect(*rect), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE),
                Cmd::Unclip => target.PopAxisAlignedClip(),
            }
        }
        target.EndDraw(None, None)
    }
    .ok()
    .map_err(native("EndDraw"))
}

/// Paint `cmds` into `hwnd`, unless they are what it already shows.
fn present(
    text: &Text,
    hwnd: HWND,
    target: &mut Target,
    painted: &mut Vec<Cmd>,
    cmds: Vec<Cmd>,
) -> Result<(), RenderError> {
    let (width, height) = client_size(hwnd);
    if width <= 0 || height <= 0 {
        return Ok(());
    }
    for attempt in 0..2 {
        let (surface, brush, fresh) =
            target.ensure(&text.renderer, hwnd, PixelSize { width, height })?;
        if !fresh && *painted == cmds {
            return Ok(());
        }
        match draw(text, &surface, &brush, &cmds) {
            Ok(()) => break,
            Err(RenderError::Native { code, .. }) if code == RECREATE_TARGET.0 && attempt == 0 => {
                target.invalidate();
            }
            Err(error) => {
                painted.clear();
                return Err(error);
            }
        }
    }
    *painted = cmds;
    Ok(())
}

/// Wait for a compositor pass before drawing in a window that was just shown.
/// A frame presented while it is hidden or straight after showing can be lost, and
/// `EndDraw` still succeeds: the window then stays invisible until it is redrawn.
fn after_showing() {
    #[cfg(test)]
    WAITS.with_borrow_mut(|waits| {
        // SAFETY: plain query of our own window.
        waits.push(unsafe { IsWindowVisible(main_window()) }.as_bool());
    });
    // SAFETY: takes no arguments. On failure there is nothing to wait for.
    let _ = unsafe { DwmFlush() };
}

/// A child control and where it was last put.
struct Child {
    hwnd: HWND,
    /// Its rectangle and the part of it that shows.
    placed: Option<(ClientRect, ClientRect)>,
}
impl Child {
    fn new(hwnd: HWND) -> Self {
        Self { hwnd, placed: None }
    }
    /// Put it at `rect`, showing only what lies inside `clip`; `None` hides it.
    /// Returns whether anything changed, which may leave its old picture behind.
    fn place(&mut self, place: Option<(ClientRect, ClientRect)>) -> bool {
        if self.placed == place {
            return false;
        }
        self.placed = place;
        // SAFETY: moves and clips our own child; the region passes to the window.
        unsafe {
            let Some((rect, clip)) = place else {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                return true;
            };
            // Clipped by a region rather than hidden, so that a field scrolled
            // away keeps the keyboard. Clipped before it moves, so that it never
            // paints outside.
            let left = (clip.left - rect.left).clamp(0, rect.width());
            let top = (clip.top - rect.top).clamp(0, rect.height());
            let right = (clip.right - rect.left).clamp(0, rect.width());
            let bottom = (clip.bottom - rect.top).clamp(0, rect.height());
            let region = CreateRectRgn(left, top, right, bottom);
            let _ = SetWindowRgn(self.hwnd, Some(region), false);
            let _ = SetWindowPos(
                self.hwnd,
                None,
                rect.left,
                rect.top,
                rect.width(),
                rect.height(),
                (SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOCOPYBITS) as u32,
            );
            let _ = InvalidateRect(Some(self.hwnd), None, true);
            let _ = ShowWindow(self.hwnd, SW_SHOWNA);
        }
        true
    }
}

/// The open drop-down list's window.
struct ListWindow {
    hwnd: HWND,
    owner: Id,
    target: Target,
    painted: Vec<Cmd>,
    /// Its rectangle on screen.
    bounds: ClientRect,
}

/// What draws one clock of the preview, with the code that draws the real one.
struct ClockPreview {
    child: Child,
    surface: ClockSurface,
}

/// The preview's own windows: a clock, a second one and the calendar.
struct Preview {
    renderer: Renderer,
    clocks: [ClockPreview; 2],
    calendar: Child,
    calendar_surface: CalendarPictureSurface,
    clock: Option<PreviewClock>,
    /// The worst case of the format it was built for.
    worst_case: Option<(CompiledFormat, WorstCase)>,
    /// The clock that did not fit and the size it was given: it stays hidden until
    /// either changes, rather than being tried again at every redraw.
    too_large: Option<(PreviewClock, ClientRect, u32)>,
}
impl Preview {
    fn mark_dirty(&mut self) {
        for clock in &mut self.clocks {
            clock.surface.mark_dirty();
        }
        self.calendar_surface.mark_dirty();
    }
}

/// One edit control; made when its page is first shown.
struct Edit {
    field: &'static Field,
    child: Child,
    /// Whether it was last told to refuse typing.
    readonly: Option<bool>,
}

struct Surface {
    hwnd: HWND,
    text: Text,
    target: Target,
    painted: Vec<Cmd>,
    view: View,
    data: PageData,
    scene: Scene,
    appearance: Appearance,
    chrome: Chrome,
    taskbar: PreviewTaskbar,
    edits: Vec<Edit>,
    /// The fonts of the edit controls, and the DPI they are for.
    edit_fonts: Option<(u32, HFONT, HFONT)>,
    preview: Preview,
    list: Option<ListWindow>,
    failure: Option<RenderError>,
    /// Since when the wheel has turned further than what is on screen.
    behind: Option<Instant>,
}

impl Surface {
    /// Lay out, draw and place everything for the current values and size.
    fn render(&mut self) {
        if let Err(error) = self.try_render() {
            self.failure = Some(error);
        }
    }

    /// Have Windows ask for a frame once no input is waiting, and once for any number
    /// of turns of the wheel: slow drawing does not fall behind the input.
    fn ask_for_frame(&mut self) {
        if self.behind.is_none() {
            self.behind = Some(Instant::now());
            // SAFETY: invalidates our own window on its UI thread.
            let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
        }
    }

    /// Draw what the wheel has left undrawn: other input counts for what it shows.
    fn catch_up(&mut self) {
        if self.behind.is_some() {
            self.render();
        }
    }

    fn try_render(&mut self) -> Result<(), RenderError> {
        #[cfg(test)]
        FRAMES.set(FRAMES.get() + 1);
        if self.behind.take().is_some() {
            // This is the frame that was asked for, so Windows need not. It may have
            // had a reason of its own to ask: draw all of it.
            self.painted.clear();
            // SAFETY: validates our own window on its UI thread.
            let _ = unsafe { ValidateRect(Some(self.hwnd), None) };
        }
        // SAFETY: a plain query; a minimized window is not drawn.
        if unsafe { IsIconic(self.hwnd) }.as_bool() {
            return Ok(());
        }
        let size = client_size(self.hwnd);
        let dpi = dpi_of(self.hwnd);
        self.text.dpi.set(dpi);
        self.scene = layout(&self.data, size, dpi, self.view.scroll, &self.text);
        self.view.settle(&self.scene.controls);
        if self.view.scroll != self.scene.controls.scroll() {
            self.scene = layout(&self.data, size, dpi, self.view.scroll, &self.text);
        }
        self.place_controls(dpi);
        self.place_previews();
        let cmds = paint(
            &self.scene,
            &self.view,
            self.chrome,
            &self.data.preview,
            &self.text,
        );
        present(
            &self.text,
            self.hwnd,
            &mut self.target,
            &mut self.painted,
            cmds,
        )?;
        self.paint_preview(false)?;
        self.paint_list()?;
        self.publish();
        Ok(())
    }

    fn set_appearance(&mut self, appearance: Appearance) {
        if appearance == self.appearance && EDIT_COLORS.get().2 != 0 {
            return;
        }
        self.appearance = appearance;
        self.chrome = Chrome::new(appearance);
        let (text, back) = (colorref(self.chrome.text), colorref(self.chrome.control));
        // SAFETY: a new brush; the old one is ours and no paint is in progress.
        unsafe {
            let brush = CreateSolidBrush(back);
            let old = EDIT_COLORS.replace((text, back, brush as usize)).2;
            if old != 0 {
                let _ = DeleteObject(old as HGDIOBJ);
            }
            let dark = windows_core::BOOL::from(self.chrome.dark);
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                std::ptr::from_ref(&dark).cast(),
                std::mem::size_of_val(&dark) as u32,
            );
        }
        for edit in &self.edits {
            self.dress_colors(edit);
        }
    }

    /// The scroll bars of the long texts follow the window's colors.
    fn dress_colors(&self, edit: &Edit) {
        let theme = if self.chrome.dark {
            w!("DarkMode_Explorer")
        } else {
            w!("Explorer")
        };
        // SAFETY: our own control; the theme names are static.
        unsafe {
            if edit.field.multiline {
                let _ = SetWindowTheme(edit.child.hwnd, theme, PCWSTR::null());
            }
            let _ = InvalidateRect(Some(edit.child.hwnd), None, true);
        }
    }

    fn fonts_for(&mut self, dpi: u32) {
        if self.edit_fonts.is_some_and(|(have, ..)| have == dpi) {
            return;
        }
        let create = |font: Font| {
            let face = wide(font.family());
            // SAFETY: `face` is NUL-terminated and outlives the call. The
            // constants are DEFAULT_CHARSET and CLEARTYPE_QUALITY.
            unsafe {
                CreateFontW(
                    -scale_dip(font.size_dip(), dpi),
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    PCWSTR(face.as_ptr()),
                )
            }
        };
        let (mono, body) = (create(Font::Mono), create(Font::Body));
        let old = self.edit_fonts.replace((dpi, mono, body));
        for edit in &self.edits {
            self.dress_font(edit);
        }
        if let Some((_, old_mono, old_body)) = old {
            // SAFETY: no control uses these any longer.
            unsafe {
                let _ = DeleteObject(old_mono as HGDIOBJ);
                let _ = DeleteObject(old_body as HGDIOBJ);
            }
        }
    }

    fn dress_font(&self, edit: &Edit) {
        let Some((_, mono, body)) = self.edit_fonts else {
            return;
        };
        let font = if edit.field.mono { mono } else { body };
        // SAFETY: messages to our own control; the font outlives its use.
        unsafe {
            SendMessageW(edit.child.hwnd, WM_SETFONT as u32, font as usize, 1);
            SendMessageW(
                edit.child.hwnd,
                EM_SETMARGINS as u32,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                0,
            );
        }
    }

    /// Take a newly made edit control.
    fn adopt(&mut self, field: &'static Field, hwnd: HWND) {
        let edit = Edit {
            field,
            child: Child::new(hwnd),
            readonly: None,
        };
        if field.limit > 0 {
            // SAFETY: our own control.
            unsafe { SendMessageW(hwnd, EM_LIMITTEXT as u32, field.limit, 0) };
        }
        self.dress_font(&edit);
        self.dress_colors(&edit);
        self.edits.push(edit);
    }

    fn place_controls(&mut self, dpi: u32) {
        self.fonts_for(dpi);
        let lines = [self.text.line(Font::Body), self.text.line(Font::Mono)];
        let mut moved = false;
        for edit in &mut self.edits {
            let field = edit.field;
            let widget = self.scene.controls.widget(field.id);
            let place = widget.map(|widget| {
                let line = lines[usize::from(field.mono)];
                let rect = edit_rect(widget.rect, field.multiline, line, dpi);
                let clip = self.scene.controls.visible(widget).unwrap_or_default();
                (rect, clip)
            });
            let readonly = field.readonly || !widget.is_some_and(|w| w.enabled);
            let height = |place: Option<(ClientRect, ClientRect)>| place.map(|(r, _)| r.height());
            // Hiding a field and showing it again leaves its scroll position.
            let resized = field.multiline
                && height(edit.child.placed)
                    .zip(height(place))
                    .is_some_and(|(old, new)| old != new);
            moved |= edit.child.place(place);
            if resized {
                // The control scrolled for the size it had: back to the top,
                // and from there no further than the caret needs.
                // SAFETY: our own control.
                unsafe {
                    SendMessageW(edit.child.hwnd, EM_LINESCROLL as u32, 0, -0x7fff);
                    SendMessageW(edit.child.hwnd, EM_SCROLLCARET as u32, 0, 0);
                }
            }
            if edit.readonly.replace(readonly) != Some(readonly) {
                // SAFETY: our own control.
                unsafe {
                    SendMessageW(
                        edit.child.hwnd,
                        EM_SETREADONLY as u32,
                        usize::from(readonly),
                        0,
                    );
                }
            }
        }
        if moved {
            // What was uncovered.
            self.painted.clear();
            self.preview.mark_dirty();
        }
    }

    /// Move the preview's windows before the window is drawn around them.
    fn place_previews(&mut self) {
        let visible = |id| {
            self.scene
                .controls
                .widget(id)
                .and_then(|widget| self.scene.controls.visible(widget))
        };
        let strip = visible(Id::Preview);
        let mut moved = false;
        // Without a size while the clock is off.
        let clock = Some(self.scene.clock).filter(|rect| rect.width() > 0);
        let rects = [clock, self.scene.second_clock];
        let dpi = self.text.dpi.get();
        let hopeless = self
            .preview
            .too_large
            .as_ref()
            .is_some_and(|(clock, rect, at)| {
                self.preview.clock.as_ref() == Some(clock)
                    && *rect == self.scene.clock
                    && *at == dpi
            });
        if !hopeless {
            self.preview.too_large = None;
        }
        let drawn = self.preview.clock.is_some() && !hopeless;
        let mut appeared = false;
        for (clock, rect) in self.preview.clocks.iter_mut().zip(rects) {
            let place = rect.zip(strip).filter(|_| drawn);
            appeared |= clock.child.placed.is_none() && place.is_some();
            moved |= clock.child.place(place);
        }
        let calendar = self
            .scene
            .calendar
            .map(|(rect, _)| rect)
            .zip(visible(Id::CalendarPreview));
        appeared |= self.preview.calendar.placed.is_none() && calendar.is_some();
        moved |= self.preview.calendar.place(calendar);
        // In a window that is still hidden no frame can come: [`SettingsWindow::show`]
        // waits once it is up, and then draws everything again.
        // SAFETY: plain query of our own window.
        if appeared && unsafe { IsWindowVisible(self.hwnd) }.as_bool() {
            after_showing();
        }
        if moved {
            self.painted.clear();
            self.preview.mark_dirty();
        }
    }

    /// The clocks and the calendar of the preview.
    fn paint_preview(&mut self, again: bool) -> Result<(), RenderError> {
        if again {
            self.preview.mark_dirty();
        }
        if let (Some((_, scaled)), Some(picture)) =
            (self.scene.calendar, self.data.preview.calendar.as_deref())
            && self.preview.calendar.placed.is_some()
        {
            self.preview.calendar_surface.paint(
                &self.text.renderer,
                picture.options,
                &picture.style,
                &picture.format,
                picture.today,
                scaled,
            )?;
        }
        let Some(clock) = &self.preview.clock else {
            return Ok(());
        };
        if self
            .preview
            .worst_case
            .as_ref()
            .is_none_or(|(format, _)| *format != clock.format)
        {
            self.preview.worst_case =
                Some((clock.format.clone(), WorstCase::for_format(&clock.format)));
        }
        let Some((_, worst_case)) = &self.preview.worst_case else {
            return Ok(());
        };
        self.preview
            .renderer
            .set_font_family(clock.family.as_deref());
        let background = clock.background_color.map(theme::font_rgb);
        let (palette, _) = clock_palette(self.taskbar.system, self.taskbar.colors, background);
        // A clock that is no longer the draft's is dimmed.
        let font_color = if self.data.preview.stale {
            let from = self.data.preview.text;
            let faint = if matches!(self.appearance, Appearance::HighContrast(_)) {
                self.chrome.disabled
            } else {
                dimmed(from, palette.background)
            };
            Some(FontColor::new(faint.r, faint.g, faint.b))
        } else {
            clock.font_color
        };
        let text = ClockText {
            lines: clock.lines.clone(),
        };
        let request = PaintRequest {
            text: &text,
            worst_case,
            dpi: self.text.dpi.get(),
            font_pt: clock.font_pt,
            style: clock.style,
            font_color,
            palette,
            // The drawn taskbar has no edge line to continue.
            edge: None,
            text_area: None,
            divider: None,
            vertical: false,
        };
        let mut hidden = false;
        for slot in &mut self.preview.clocks {
            if slot.child.placed.is_none() {
                continue;
            }
            let outcome = slot.surface.paint(&self.preview.renderer, &request)?;
            // Too large for this taskbar: the message at the editor says so.
            if matches!(outcome, PaintOutcome::Overflow(_)) {
                hidden |= slot.child.place(None);
            }
        }
        if hidden {
            self.preview.too_large = Some((clock.clone(), self.scene.clock, self.text.dpi.get()));
            self.painted.clear();
            // SAFETY: our own window, to draw what the clock covered.
            let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
        }
        Ok(())
    }

    fn paint_list(&mut self) -> Result<(), RenderError> {
        let (Some(popup), Some(list)) = (&self.view.popup, &mut self.list) else {
            return Ok(());
        };
        let size = (list.bounds.width(), list.bounds.height());
        let cmds = paint_popup(popup, size, self.chrome, self.text.dpi.get());
        present(
            &self.text,
            list.hwnd,
            &mut list.target,
            &mut list.painted,
            cmds,
        )
    }

    /// Open the window of the list the view holds, or close the one that is up.
    fn sync_list(&mut self) {
        let owner = self.view.popup.as_ref().map(|popup| popup.owner);
        if self.list.as_ref().map(|list| list.owner) == owner {
            return;
        }
        if let Some(list) = self.list.take() {
            let hwnd = list.hwnd;
            drop(list);
            // SAFETY: our own window.
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        let Some(popup) = &self.view.popup else {
            return;
        };
        let owner = popup.owner;
        let Some(rect) = self.scene.controls.widget(owner).map(|w| w.rect) else {
            self.view.close_popup();
            return;
        };
        let dpi = self.text.dpi.get();
        let (row, border) = list_metrics(dpi);
        let widest = popup
            .items
            .iter()
            .map(|item| self.text.width(item, Font::Body))
            .max()
            .unwrap_or(0)
            + scale_dip(30, dpi);
        let origin = client_origin(self.hwnd);
        let on_screen = ClientRect {
            left: rect.left + origin.0,
            top: rect.top + origin.1,
            right: rect.right + origin.0,
            bottom: rect.bottom + origin.1,
        };
        let entries = popup.items.len();
        let (bounds, rows) = place_list(
            on_screen,
            work_area(monitor_of(self.hwnd)),
            (widest, row, border),
            entries,
        );
        let (items, selected) = (popup.items.clone(), popup.selected);
        self.view.open(owner, items, selected, rows);
        // SAFETY: an owned pop-up of our own class that never takes the keyboard.
        let hwnd = unsafe {
            CreateWindowExW(
                (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST) as u32,
                LIST_CLASS,
                w!(""),
                WS_POPUP,
                bounds.left,
                bounds.top,
                bounds.width(),
                bounds.height(),
                Some(self.hwnd),
                None,
                GetModuleHandleW(None).ok().ok(),
                None,
            )
        };
        if hwnd.is_null() {
            self.view.close_popup();
            return;
        }
        self.list = Some(ListWindow {
            hwnd,
            owner,
            target: Target::default(),
            painted: Vec::new(),
            bounds,
        });
        // SAFETY: our own window.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNA) };
        after_showing();
        if let Err(error) = self.paint_list() {
            self.failure = Some(error);
        }
    }

    fn snapshot(&self) -> Snapshot {
        let origin = client_origin(self.hwnd);
        let open = self.view.popup.as_ref().map(|popup| popup.owner);
        let mut elements: Vec<Element> = self
            .scene
            .controls
            .widgets
            .iter()
            .filter_map(|widget| self.element(widget, open))
            .collect();
        let mut focus = Some(code(self.view.focus));
        if let (Some(popup), Some(list)) = (&self.view.popup, &self.list) {
            let (row, border) = list_metrics(self.text.dpi.get());
            let local = ClientRect {
                left: list.bounds.left - origin.0,
                top: list.bounds.top - origin.1,
                right: list.bounds.right - origin.0,
                bottom: list.bounds.bottom - origin.1,
            };
            let entry = |name: &str, code, role, rect, on, offscreen| Element {
                code,
                role,
                name: name.to_owned(),
                value: String::new(),
                rect,
                offscreen,
                enabled: true,
                focusable: role == Role::ListItem,
                on,
                access: None,
            };
            elements.push(entry("Choices", LIST, Role::List, local, false, false));
            for (index, item) in popup.items.iter().enumerate() {
                let line = index.checked_sub(popup.first).filter(|l| *l < popup.rows);
                let rect = ClientRect::new(
                    local.left + border,
                    local.top + border + line.unwrap_or(0) as i32 * row,
                    local.width() - border * 2,
                    row,
                );
                elements.push(entry(
                    item,
                    ENTRY + index as u32,
                    Role::ListItem,
                    rect,
                    popup.selected == Some(index),
                    line.is_none(),
                ));
            }
            focus = Some(ENTRY + popup.active as u32);
        }
        // The edit controls report their own focus.
        if focus.is_some_and(|c| !elements.iter().any(|e| e.code == c)) {
            focus = None;
        }
        // SAFETY: a plain query.
        if unsafe { GetForegroundWindow() } != self.hwnd {
            focus = None;
        }
        Snapshot {
            origin,
            elements,
            focus,
        }
    }

    fn element(&self, widget: &Widget, open: Option<Id>) -> Option<Element> {
        let mut name = widget.name().to_owned();
        let mut value = String::new();
        let mut on = widget.on;
        let role = match widget.kind {
            Kind::NavItem(_) => Role::Tab,
            Kind::Entry { .. } => Role::ListItem,
            Kind::Link | Kind::Button | Kind::Primary | Kind::Chip | Kind::Step { .. } => {
                Role::Button
            }
            Kind::Swatch(c) => {
                name = format!("{name}, now #{:02x}{:02x}{:02x}", c.r, c.g, c.b);
                Role::Button
            }
            Kind::Check | Kind::Switch => Role::CheckBox,
            Kind::Segment => Role::Radio,
            Kind::DropDown => {
                value = widget.text.clone();
                on = open == Some(widget.id);
                Role::ComboBox
            }
            // Said once, when it appears.
            Kind::Text { .. } if matches!(widget.id, Id::Banner | Id::GuideStep) => Role::Live,
            Kind::Text { .. } => Role::Text,
            Kind::Heading => Role::Heading,
            Kind::Message { .. } | Kind::Status => Role::Live,
            Kind::Preview | Kind::BarPicture { .. } => Role::Image,
            // The step is said in words next to it.
            Kind::Progress { .. } | Kind::Card | Kind::Edit { .. } => return None,
        };
        Some(Element {
            code: code(widget.id),
            role,
            name,
            value,
            rect: widget.rect,
            offscreen: self.scene.controls.visible(widget).is_none(),
            enabled: widget.enabled,
            focusable: widget.focusable(),
            on,
            access: widget.access.map(|(key, _)| key),
        })
    }

    /// Give UI Automation the new state.
    fn publish(&self) {
        let snapshot = self.snapshot();
        SNAPSHOT.set(snapshot.clone());
        if let Some(accessible) = ACCESSIBLE.with_borrow(Clone::clone) {
            accessible.set(snapshot);
        }
    }

    fn widget_of(&self, wanted: u32) -> Option<Id> {
        self.scene
            .controls
            .widgets
            .iter()
            .find(|w| code(w.id) == wanted)
            .map(|w| w.id)
    }

    /// The edit control of `id`, if it is one.
    fn edit_of(&self, id: Id) -> Option<HWND> {
        self.edits
            .iter()
            .find(|edit| edit.field.id == id)
            .map(|edit| edit.child.hwnd)
    }

    /// Put the page's texts into its edit controls: all of them, or only those
    /// nobody types in.
    fn fill_edits(&self, all: bool) {
        for edit in &self.edits {
            let Some(value) = self.data.field_text(edit.field.id) else {
                continue;
            };
            if !all && !edit.field.readonly {
                continue;
            }
            let value = value.replace("\r\n", "\n").replace('\n', "\r\n");
            if window_text(edit.child.hwnd) != value {
                let text = wide(&value);
                // SAFETY: `text` is NUL-terminated and outlives the call.
                let _ = unsafe { SetWindowTextW(edit.child.hwnd, PCWSTR(text.as_ptr())) };
            }
        }
    }
}

/// A number for each widget, stable across layouts.
fn code(id: Id) -> u32 {
    let (kind, value) = match id {
        Id::Nav(page) => (
            1,
            match page {
                Page::Container(at) => 100 + u32::from(at),
                Page::Guide => 99,
                page => Page::ALL.iter().position(|of| *of == page).unwrap_or(0) as u32,
            },
        ),
        Id::Exit => (2, 0),
        Id::GuideProgress => (97, 0),
        Id::GuideStep => (98, 0),
        Id::GuideTitle => (99, 0),
        Id::GuideBack => (100, 0),
        Id::GuideWrite => (101, 0),
        Id::Question(question) => (102, question as u32),
        Id::GuideSeconds => (103, 0),
        Id::GuideCalendar => (104, 0),
        Id::GuideStartup => (105, 0),
        Id::GuideLink(n) => (106, u32::from(n)),
        Id::OpenGuide => (107, 0),
        Id::Preview => (3, 0),
        Id::Format => (4, 0),
        Id::FormatMessage => (5, 0),
        Id::StartFrom => (6, 0),
        Id::Insert(part) => (7, u32::from(part)),
        Id::More => (8, 0),
        Id::Font => (9, 0),
        Id::Size => (10, 0),
        Id::SizeUp => (11, 0),
        Id::SizeDown => (12, 0),
        Id::FontMessage => (13, 0),
        Id::Bold => (14, 0),
        Id::Italic => (15, 0),
        Id::Align(alignment) => (16, alignment as u32),
        Id::TextColor => (17, 0),
        Id::TextColorSwitch => (18, 0),
        Id::Background => (19, 0),
        Id::BackgroundSwitch => (20, 0),
        Id::ColorMessage => (21, 0),
        Id::Status => (22, 0),
        Id::Reset => (23, 0),
        Id::Ok => (24, 0),
        Id::Cancel => (25, 0),
        Id::Apply => (26, 0),
        Id::Heading(n) => (27, u32::from(n)),
        Id::Card(n) => (28, u32::from(n)),
        Id::Label(n) => (29, u32::from(n)),
        Id::CalendarPreview => (30, 0),
        Id::Banner => (31, 0),
        Id::BannerWhatsNew => (32, 0),
        Id::BannerDismiss => (33, 0),
        Id::SaveName => (34, 0),
        Id::Save => (35, 0),
        Id::SavedList => (36, 0),
        Id::Delete => (37, 0),
        Id::Share => (38, 0),
        Id::Website => (39, 0),
        Id::Link => (40, 0),
        Id::Review => (41, 0),
        Id::Displays => (42, 0),
        Id::OnLeft => (43, 0),
        Id::SecondClock => (44, 0),
        Id::CoverClock => (45, 0),
        Id::CoverNotifications => (46, 0),
        Id::Location => (47, 0),
        Id::Pin => (48, 0),
        Id::ExtraWidth => (49, 0),
        Id::ExtraWidthMessage => (50, 0),
        Id::Offset => (51, 0),
        Id::OffsetMessage => (52, 0),
        Id::VerticalOffset => (53, 0),
        Id::VerticalOffsetMessage => (54, 0),
        Id::Click => (55, 0),
        Id::Path => (56, 0),
        Id::PathMessage => (57, 0),
        Id::Browse => (58, 0),
        Id::View => (59, 0),
        Id::Spacing => (60, 0),
        Id::Theme => (61, 0),
        Id::ThemesFolder => (62, 0),
        Id::ThemeMessage => (63, 0),
        Id::WeekNumbers => (64, 0),
        Id::TodayButton => (65, 0),
        Id::SelectedDay => (66, 0),
        Id::Startup => (67, 0),
        Id::StartupInfo => (68, 0),
        Id::Repair => (69, 0),
        Id::StartupMessage => (70, 0),
        Id::TemplateLinks => (71, 0),
        Id::WhatsNew => (72, 0),
        Id::AutoUpdate => (73, 0),
        Id::StatusInfo => (74, 0),
        Id::Refresh => (75, 0),
        Id::Restart => (76, 0),
        Id::Report => (77, 0),
        Id::Copy => (78, 0),
        Id::Problem => (79, 0),
        Id::LogFolder => (80, 0),
        Id::CheckNow => (81, 0),
        Id::Releases => (82, 0),
        Id::SupportMessage => (83, 0),
        Id::IncludeCalendar => (84, 0),
        Id::LinkChanges => (85, 0),
        Id::WindowsNames => (86, 0),
        Id::Tooltip => (87, 0),
        Id::TooltipFormat => (88, 0),
        Id::TooltipMessage => (89, 0),
        Id::SecondZone => (90, 0),
        Id::ZoneMessage => (91, 0),
        Id::Container(n) => (92, u32::from(n)),
        Id::ContainerText(n) => (93, u32::from(n)),
        Id::ContainerMessage(n) => (94, u32::from(n)),
        Id::Entry(n) => (95, u32::from(n)),
        Id::UserGuide => (96, 0),
    };
    kind << 16 | value
}

fn translate_key(virtual_key: usize) -> Option<Key> {
    Some(match virtual_key as i32 {
        VK_TAB => Key::Tab,
        VK_RETURN => Key::Enter,
        VK_SPACE => Key::Space,
        VK_ESCAPE => Key::Escape,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_F4 => Key::F4,
        // Letters and digits have their ASCII values.
        0x30..=0x39 | 0x41..=0x5A => Key::Char(char::from(virtual_key as u8)),
        _ => return None,
    })
}

struct Classes(HINSTANCE);
impl Classes {
    fn register() -> Result<Self, RenderError> {
        // SAFETY: standard class registration on the UI thread.
        unsafe {
            let module = GetModuleHandleW(None)
                .ok()
                .map_err(native("GetModuleHandleW"))?;
            let cursor = LoadCursorW(None, IDC_ARROW)
                .ok()
                .map_err(native("LoadCursorW"))?;
            // The app's icon; without it the window has the system's.
            let icon = LoadIconW(Some(module), PCWSTR(102_usize as *const u16));
            let classes = Self(module);
            let procedures: [(PCWSTR, WNDPROC); 3] = [
                (CLASS_NAME, Some(window_proc)),
                (PREVIEW_CLASS, Some(preview_proc)),
                (LIST_CLASS, Some(list_proc)),
            ];
            for (name, procedure) in procedures {
                let class = WNDCLASSW {
                    lpfnWndProc: procedure,
                    hInstance: module,
                    lpszClassName: name,
                    hCursor: cursor,
                    hIcon: icon,
                    ..Default::default()
                };
                if RegisterClassW(&class) == 0 {
                    return Err(native("RegisterClassW")(windows_core::Error::from_thread()));
                }
            }
            Ok(classes)
        }
    }
}
impl Drop for Classes {
    fn drop(&mut self) {
        for name in [CLASS_NAME, PREVIEW_CLASS, LIST_CLASS] {
            // SAFETY: dropped after the windows of these classes.
            let _ = unsafe { UnregisterClassW(name, Some(self.0)) };
        }
    }
}

/// The main window. Dropping it destroys it, its children and all that draws.
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        if let Some(accessible) = ACCESSIBLE.with_borrow_mut(Option::take) {
            accessible.disconnect();
        }
        SNAPSHOT.set(Snapshot::default());
        // Targets go while their windows are alive.
        if let Some(mut surface) = SURFACE.with_borrow_mut(Option::take) {
            surface.view.close_popup();
            surface.sync_list();
            if let Some((_, mono, body)) = surface.edit_fonts.take() {
                // SAFETY: the controls go with the window right after.
                unsafe {
                    let _ = DeleteObject(mono as HGDIOBJ);
                    let _ = DeleteObject(body as HGDIOBJ);
                }
            }
        }
        // SAFETY: our own window on its thread.
        let _ = unsafe { DestroyWindow(self.0) };
        let brush = EDIT_COLORS.replace((0, 0, 0)).2;
        if brush != 0 {
            // SAFETY: no control is left to paint with it.
            let _ = unsafe { DeleteObject(brush as HGDIOBJ) };
        }
        MAIN.set(0);
        TASKBAR.set(None);
        EVENTS.with_borrow_mut(VecDeque::clear);
    }
}

/// The open Settings window. It holds the draft; everything else it asks the
/// [`Host`] that is lent to each call.
pub struct SettingsWindow<S: PreferencesStore> {
    // Drop order: the window, then its classes.
    window: Window,
    _classes: Classes,
    session: Session<S>,
    open: bool,
    /// The page of the window to open once this one is closed.
    next: Option<Page>,
    /// An access key was used while Alt is still down.
    alt_used: bool,
    started: Instant,
}

impl<S: PreferencesStore> SettingsWindow<S> {
    /// Create, place, draw and show the window on the monitor of the pointer.
    /// The thread has one at a time. The controller comes back if that fails,
    /// also when it failed by panicking.
    pub fn open(
        controller: SettingsController<S>,
        host: &mut dyn Host,
    ) -> Result<Self, (RenderError, Box<SettingsController<S>>)> {
        Self::open_at(controller, host, Page::Clock)
    }

    /// The same at another page. The guide is a window of its own, which never turns into
    /// Settings: see [`Self::next`].
    pub fn open_at(
        controller: SettingsController<S>,
        host: &mut dyn Host,
        page: Page,
    ) -> Result<Self, (RenderError, Box<SettingsController<S>>)> {
        let mut session = Session::idle(controller);
        let built = catch_unwind(AssertUnwindSafe(|| build(&mut session, host, page)))
            .unwrap_or_else(|_| Err(panicked()));
        let (window, classes) = match built {
            Ok(built) => built,
            Err(error) => return Err((error, Box::new(session.controller))),
        };
        let hwnd = window.0;
        let mut this = Self {
            window,
            _classes: classes,
            session,
            open: true,
            next: None,
            alt_used: false,
            started: Instant::now(),
        };
        let shown = catch_unwind(AssertUnwindSafe(|| this.show(host, hwnd)))
            .unwrap_or_else(|_| Err(panicked()));
        match shown {
            Ok(()) => Ok(this),
            Err(error) => Err((error, Box::new(this.into_controller()))),
        }
    }

    fn show(&mut self, host: &mut dyn Host, hwnd: HWND) -> Result<(), RenderError> {
        self.refresh(host, false, true);
        if let Some(error) = with_surface(|s| s.failure.take()).flatten() {
            return Err(error);
        }
        // SAFETY: shows and activates our own window.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
        let draw = || {
            with_surface(|surface| {
                surface.painted.clear();
                surface.preview.mark_dirty();
                surface.render();
            });
        };
        // At once, or the window is white until the wait is over: what was drawn while it
        // was hidden is gone. This picture can be lost too, so draw again after the wait.
        draw();
        after_showing();
        draw();
        announce_banner(hwnd);
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Once it has closed: the page to open in a new window.
    pub fn next(&self) -> Option<Page> {
        self.next
    }

    /// Whether it shows the guide and not Settings.
    pub fn is_guide(&self) -> bool {
        self.session.page() == Page::Guide
    }

    /// Close in favor of a window with `page`, after asking about edits that would be lost.
    pub fn open_instead(&mut self, host: &mut dyn Host, page: Page) {
        self.pull_edits(host);
        // Whoever leaves the guide has it asked again another time.
        let ask = !self.is_guide() && self.session.controller.is_dirty();
        self.apply(host, vec![Effect::OpenInstead { page, ask }]);
    }

    /// Whether [`Self::runtime_changed`] is wanted although nothing changed.
    pub fn waiting(&self) -> bool {
        self.session.waiting()
    }

    /// The preferences session, for what the app does with it while the window
    /// is open.
    pub fn controller(&mut self) -> &mut SettingsController<S> {
        &mut self.session.controller
    }

    /// Close the window and take the preferences session back.
    pub fn into_controller(self) -> SettingsController<S> {
        let Self { session, .. } = self;
        session.controller
    }

    /// Restore the window and bring it forward.
    pub fn focus(&self) {
        let hwnd = self.window.0;
        // SAFETY: our own window.
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }

    /// Ask in the name of the program that people started.
    fn confirm(&self, owner: HWND, question: &str) -> bool {
        let title = self.session.named("ElevenClock-rs");
        dialogs::confirm(owner, &title, &self.session.named(question))
    }

    /// Show `page`, with the keyboard on it in the page list or on `at`.
    pub fn show_page(&mut self, host: &mut dyn Host, page: Page, at: Option<Id>) {
        self.pull_edits(host);
        self.session.enter(host, page);
        // From the top, also when the page was already showing something else.
        with_surface(|surface| surface.view.scroll = Scroll::default());
        self.apply(
            host,
            vec![Effect::Focus {
                page,
                id: at.unwrap_or(Id::Nav(page)),
                selection: None,
            }],
        );
    }

    /// A template from outside (`--template`, a second instance): put it where
    /// it is reviewed, and bring the window forward.
    pub fn receive_template(&mut self, host: &mut dyn Host, design: &SharedDesign) {
        self.pull_edits(host);
        with_surface(|surface| {
            surface.view.close_popup();
            surface.sync_list();
        });
        let effects = self.session.receive_template(host, design);
        self.focus();
        self.apply(host, effects);
    }

    /// The runtime handled something that the window may show.
    pub fn runtime_changed(&mut self, host: &mut dyn Host) {
        let reload = self.session.runtime_changed(host);
        self.refresh(host, false, reload);
    }

    /// An update check ended, with what to say about it.
    pub fn update_check_ended(&mut self, host: &mut dyn Host, message: Option<String>) {
        self.session.update_check_ended(message);
        self.runtime_changed(host);
    }

    /// The page of changes was opened from the menu or the notification.
    pub fn release_notes_opened(&mut self, host: &mut dyn Host, opened: bool) {
        self.session.release_notes_opened(opened);
        self.refresh(host, false, false);
    }

    /// Keys and the wheel, before the message is translated and dispatched:
    /// true if it was used.
    pub fn handle_message(&mut self, host: &mut dyn Host, message: &MSG) -> bool {
        let hwnd = self.window.0;
        // SAFETY: plain queries.
        let ours = unsafe {
            message.hwnd == hwnd
                || IsChild(hwnd, message.hwnd).as_bool()
                || with_surface(|s| s.list.as_ref().is_some_and(|l| l.hwnd == message.hwnd))
                    == Some(true)
        };
        if !self.open || !ours {
            return false;
        }
        match message.message as i32 {
            WM_MOUSEWHEEL => {
                let delta = i32::from((message.wParam >> 16) as u16 as i16);
                with_surface(|surface| {
                    // A long text scrolls itself.
                    let long = surface
                        .edits
                        .iter()
                        .any(|edit| edit.field.readonly && edit.child.hwnd == message.hwnd);
                    if long && surface.view.popup.is_none() {
                        return false;
                    }
                    if surface.view.wheel(&surface.scene.controls, delta) {
                        surface.ask_for_frame();
                    }
                    if surface.view.popup.is_none() {
                        surface.sync_list();
                    }
                    true
                })
                .unwrap_or(false)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                with_surface(Surface::catch_up);
                let used = self.key(host, message);
                if used && message.message == WM_SYSKEYDOWN as u32 {
                    self.alt_used = true;
                }
                used
            }
            // Windows would take Alt, released after a key it never saw, as a
            // call for the window menu.
            // After another key, Alt can be released with either message.
            WM_SYSKEYUP | WM_KEYUP if message.wParam == VK_MENU as usize => {
                std::mem::take(&mut self.alt_used)
            }
            _ => false,
        }
    }

    fn key(&mut self, host: &mut dyn Host, message: &MSG) -> bool {
        let system = message.message == WM_SYSKEYDOWN as u32;
        if system && message.wParam == VK_MENU as usize {
            // Alt shows the access keys.
            with_surface(|surface| {
                surface.view.keyboard = true;
                surface.render();
            });
            return false;
        }
        let Some(key) = translate_key(message.wParam) else {
            return false;
        };
        // SAFETY: plain key state queries for the message being handled.
        let (shift, ctrl) = unsafe { (GetKeyState(VK_SHIFT) < 0, GetKeyState(VK_CONTROL) < 0) };
        // Alt with Ctrl is AltGr, which types; it arrives as an ordinary key.
        let alt = system;
        // Alt+F4 and Alt+Space are the window's.
        if alt && matches!(key, Key::F4 | Key::Space) {
            return false;
        }
        let now = self.started.elapsed().as_millis() as u64;
        // A letter alone is for an open list, or a closed one with the keyboard.
        let listening = with_surface(|surface| {
            surface.view.popup.is_some()
                || surface
                    .scene
                    .controls
                    .widget(surface.view.focus)
                    .is_some_and(|w| w.kind == Kind::DropDown)
        }) == Some(true);
        if matches!(key, Key::Char(_)) && !alt && !listening {
            return false;
        }
        // What was typed last counts before the key does.
        self.pull_edits(host);
        let Some((acts, used)) = with_surface(|surface| {
            let modifiers = Modifiers { shift, ctrl, alt };
            let result = surface
                .view
                .key(&surface.scene.controls, key, modifiers, now);
            surface.sync_list();
            result
        }) else {
            return false;
        };
        if used {
            self.run(host, acts);
            self.refresh(host, true, false);
        }
        used
    }

    /// Take the edit controls' text into the draft.
    fn pull_edits(&mut self, host: &mut dyn Host) {
        // Only the fields of the page on screen: the others are out of date.
        let edits: Option<Vec<(Id, HWND)>> = with_surface(|surface| {
            surface
                .edits
                .iter()
                .filter(|edit| !edit.field.readonly)
                .filter(|edit| surface.data.field_text(edit.field.id).is_some())
                .map(|edit| (edit.field.id, edit.child.hwnd))
                .collect()
        });
        for (id, hwnd) in edits.unwrap_or_default() {
            self.session.set_field(host, id, &window_text(hwnd));
        }
    }

    /// Replace what is selected in the format field, or add at its end.
    fn type_into_format(&self, part: &str, at_end: bool) {
        let Some(edit) = with_surface(|s| s.edit_of(Id::Format)).flatten() else {
            return;
        };
        let text = wide(part);
        let end = window_text(edit).encode_utf16().count();
        // SAFETY: our own control; `text` is NUL-terminated and outlives the
        // call, and the replacement can be undone.
        unsafe {
            if at_end {
                SendMessageW(edit, EM_SETSEL as u32, end, end as isize);
            }
            SendMessageW(edit, EM_REPLACESEL as u32, 1, text.as_ptr() as isize);
        }
    }

    fn run(&mut self, host: &mut dyn Host, acts: Vec<Act>) {
        for act in acts {
            if !self.open {
                return;
            }
            let Some(view) = with_surface(|s| s.view.clone()) else {
                return;
            };
            let effects = self.session.perform(host, &view, act);
            self.apply(host, effects);
        }
    }

    fn apply(&mut self, host: &mut dyn Host, effects: Vec<Effect>) {
        let hwnd = self.window.0;
        for effect in effects {
            match effect {
                Effect::Reload => self.refresh(host, false, true),
                Effect::Insert(part) => {
                    self.type_into_format(&part, false);
                    self.pull_edits(host);
                }
                Effect::Append(part) => {
                    self.type_into_format(&part, true);
                    self.pull_edits(host);
                }
                Effect::OpenList {
                    owner,
                    items,
                    selected,
                } => {
                    with_surface(|surface| {
                        surface.view.reveal(&surface.scene.controls, owner);
                        surface.render();
                        surface.view.open(owner, items, selected, 12);
                        surface.sync_list();
                    });
                }
                Effect::PickColor(id, start) => {
                    if let Some(color) = dialogs::choose_color(hwnd, start) {
                        self.session.set_color(host, id, color);
                    }
                }
                Effect::ConfirmRecovery { close } => {
                    let yes = self.confirm(hwnd, RECOVERY_QUESTION);
                    let Some(view) = with_surface(|s| s.view.clone()) else {
                        continue;
                    };
                    let effects = self.session.apply(host, &view, close, Some(yes));
                    self.apply(host, effects);
                }
                Effect::ConfirmDelete(name) => {
                    if self.confirm(hwnd, &delete_question(&name)) {
                        self.session.delete(host, &name);
                        self.refresh(host, false, true);
                    }
                }
                Effect::AskTemplateLinks => {
                    let answer = dialogs::ask_template_links(hwnd, LINKS_QUESTION);
                    self.session.answer_links(host, answer);
                    self.refresh(host, false, true);
                }
                Effect::Browse => {
                    if let Some(path) = dialogs::browse_program(hwnd) {
                        self.session.set_field(host, Id::Path, &path);
                        self.refresh(host, false, true);
                    }
                }
                Effect::Focus {
                    page,
                    id,
                    selection,
                } => {
                    with_surface(|surface| {
                        if surface.view.page != page {
                            surface.view.page = page;
                            surface.view.scroll = Scroll::default();
                        }
                    });
                    // The layout has to know about the page and the message first.
                    self.refresh(host, false, true);
                    let edit = with_surface(|surface| {
                        surface.view.keyboard = true;
                        surface.view.set_focus(&surface.scene.controls, id);
                        if let (Some(edit), Some(range)) = (surface.edit_of(id), selection) {
                            // SAFETY: our own control.
                            unsafe {
                                SendMessageW(
                                    edit,
                                    EM_SETSEL as u32,
                                    range.start,
                                    range.end as isize,
                                );
                            }
                        }
                        surface.render();
                        surface.edit_of(id).unwrap_or(surface.hwnd)
                    });
                    if let Some(target) = edit {
                        take_focus(hwnd, target);
                    }
                }
                Effect::OpenInstead { page, ask } => {
                    if !ask || self.confirm(hwnd, crate::settings_model::GUIDE_QUESTION) {
                        self.session.leave_guide(host);
                        self.open = false;
                        self.next = Some(page);
                    }
                }
                Effect::Close => {
                    self.session.leave_guide(host);
                    self.open = false;
                }
            }
        }
    }

    /// Show the session's current values. `focus` also moves the keyboard to
    /// where the view has it; `reload` puts the texts into all edit controls.
    fn refresh(&mut self, host: &mut dyn Host, focus: bool, reload: bool) {
        if !self.open {
            return;
        }
        let hwnd = self.window.0;
        let data = self.session.data(host, dpi_of(hwnd));
        let taskbar = host.preview_taskbar();
        let clock = self.session.preview_clock().cloned();
        // Controls of a page that is shown for the first time. Made with nothing
        // borrowed: creating a window sends messages.
        let missing: Vec<&'static Field> = with_surface(|surface| {
            FIELDS
                .iter()
                .filter(|field| data.field_text(field.id).is_some())
                .filter(|field| surface.edit_of(field.id).is_none())
                .collect()
        })
        .unwrap_or_default();
        let mut made = Vec::new();
        for field in missing {
            match create_edit(hwnd, field) {
                Ok(edit) => made.push((field, edit)),
                Err(error) => {
                    with_surface(|surface| surface.failure = Some(error));
                }
            }
        }
        let target = with_surface(|surface| {
            let fill = reload || !made.is_empty();
            for (field, edit) in made {
                surface.adopt(field, edit);
            }
            surface.data = data;
            surface.preview.clock = clock;
            if surface.taskbar != taskbar {
                surface.taskbar = taskbar;
                surface.preview.mark_dirty();
            }
            surface.fill_edits(fill);
            surface.sync_list();
            surface.render();
            surface.edit_of(surface.view.focus).unwrap_or(surface.hwnd)
        });
        let Some(target) = target else {
            return;
        };
        // A field that went with its page cannot keep the keyboard.
        // SAFETY: plain queries.
        let lost = unsafe {
            let at = GetFocus();
            !at.is_null() && at != hwnd && !IsWindowVisible(at).as_bool()
        };
        if focus || lost {
            take_focus(hwnd, target);
        }
    }

    /// Act on what the window procedures queued. Returns whether the window is
    /// still open.
    pub fn service(&mut self, host: &mut dyn Host) -> Result<bool, RenderError> {
        // Whether the values may have changed, or only the picture.
        let mut changed = false;
        let mut pointed = false;
        let mut focus = false;
        while self.open
            && let Some(event) = next_event()
        {
            with_surface(Surface::catch_up);
            match event {
                // The view says whether these change anything.
                Event::PointerMove(..) | Event::ListHover(_) => {}
                Event::PointerLeave | Event::CancelPress | Event::Paint => pointed = true,
                _ => changed = true,
            }
            match event {
                Event::Edited => self.pull_edits(host),
                Event::Close => {
                    let effects = self.session.close();
                    self.apply(host, effects);
                }
                Event::Refresh => {
                    TASKBAR.set(None);
                    let taskbar = host.preview_taskbar();
                    let appearance = system_appearance();
                    with_surface(|surface| {
                        surface.taskbar = taskbar;
                        surface.set_appearance(appearance);
                        surface.text.formats.borrow_mut().clear();
                        surface.painted.clear();
                        surface.preview.mark_dirty();
                        surface.preview.renderer.refresh_system_font();
                    });
                    self.session.evaluate(host);
                }
                Event::Paint => {
                    with_surface(|surface| {
                        surface.painted.clear();
                        surface.preview.mark_dirty();
                        if let Some(list) = &mut surface.list {
                            list.painted.clear();
                        }
                    });
                }
                Event::Focused => focus = true,
                Event::CloseList => {
                    with_surface(|surface| {
                        surface.view.close_popup();
                        surface.sync_list();
                    });
                }
                Event::EditFocused(id) => {
                    with_surface(|surface| {
                        surface.view.focus = id;
                        surface.view.reveal(&surface.scene.controls, id);
                        surface.view.close_popup();
                        surface.sync_list();
                    });
                }
                Event::CancelPress => {
                    with_surface(|surface| surface.view.pressed = None);
                }
                Event::PointerMove(x, y) => {
                    pointed |= with_surface(|surface| {
                        surface.view.pointer_move(&surface.scene.controls, x, y)
                    }) == Some(true);
                }
                Event::PointerLeave => {
                    with_surface(|surface| surface.view.pointer_leave());
                }
                Event::PointerDown(x, y) => {
                    focus = true;
                    with_surface(|surface| {
                        surface.view.pointer_down(&surface.scene.controls, x, y);
                        surface.sync_list();
                    });
                }
                Event::PointerUp(x, y) => {
                    self.pull_edits(host);
                    let acts = with_surface(|surface| {
                        surface.view.pointer_up(&surface.scene.controls, x, y)
                    });
                    self.run(host, acts.unwrap_or_default());
                }
                Event::ListHover(line) => {
                    pointed |= with_surface(|surface| {
                        usize::try_from(line).is_ok_and(|line| surface.view.popup_hover(line))
                    }) == Some(true);
                }
                Event::ListClick(line) => {
                    let acts = with_surface(|surface| {
                        let acts = usize::try_from(line)
                            .map_or_else(|_| Vec::new(), |line| surface.view.popup_click(line));
                        surface.sync_list();
                        acts
                    });
                    self.run(host, acts.unwrap_or_default());
                }
                Event::Automation(request) => {
                    focus = true;
                    self.pull_edits(host);
                    let acts = with_surface(|surface| {
                        let acts = automate(surface, request);
                        surface.sync_list();
                        acts
                    });
                    self.run(host, acts.unwrap_or_default());
                }
            }
        }
        if changed {
            self.refresh(host, focus, false);
        } else if pointed {
            with_surface(Surface::render);
        }
        // While the wheel keeps turning, Windows does not ask.
        with_surface(|surface| {
            let overdue = |since: Instant| since.elapsed() >= LONGEST_WAIT;
            if surface.behind.is_some_and(overdue) {
                surface.render();
            }
        });
        let failure = with_surface(|s| s.failure.take()).flatten();
        if let Some(error) =
            failure.or_else(|| crate::ui_guard::take_settings_panic().then(panicked))
        {
            self.open = false;
            return Err(error);
        }
        Ok(self.open)
    }

    /// Run a message loop until the window closes. For the development example.
    pub fn run_until_closed(&mut self, host: &mut dyn Host) -> Result<(), RenderError> {
        let mut message = MSG::default();
        while self.open {
            // SAFETY: a standard UI-thread message loop.
            let status = unsafe { GetMessageW(&mut message, None, 0, 0).0 };
            if status <= 0 {
                self.open = false;
                break;
            }
            if !self.handle_message(host, &message) {
                // SAFETY: dispatches the message received above.
                unsafe {
                    let _ = TranslateMessage(&message);
                    let _ = DispatchMessageW(&message);
                }
            }
            self.service(host)?;
        }
        Ok(())
    }
}

fn panicked() -> RenderError {
    RenderError::Native {
        operation: "Settings panicked",
        code: 0x8000_4005u32 as i32,
    }
}

/// The hidden window and everything that draws it, for `session`.
fn build<S: PreferencesStore>(
    session: &mut Session<S>,
    host: &mut dyn Host,
    page: Page,
) -> Result<(Window, Classes), RenderError> {
    if !main_window().is_null() {
        return Err(native("Settings is open")(windows_core::Error::empty()));
    }
    // A failure of an earlier window is not this one's.
    crate::ui_guard::take_settings_panic();
    let classes = Classes::register()?;
    let mut cursor = POINT::default();
    // SAFETY: plain queries.
    let monitor = unsafe {
        let _ = GetCursorPos(&mut cursor);
        let at = RECT {
            left: cursor.x,
            top: cursor.y,
            right: cursor.x + 1,
            bottom: cursor.y + 1,
        };
        MonitorFromRect(&at, MONITOR_DEFAULTTONEAREST as u32)
    };
    let area = work_area(monitor);
    let title = wide(&title(host, page));
    // SAFETY: a hidden window on the target monitor, so that its DPI is known.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            CLASS_NAME,
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW as u32 | WS_CLIPCHILDREN as u32,
            area.left,
            area.top,
            100,
            100,
            None,
            None,
            Some(classes.0),
            None,
        )
        .ok()
        .map_err(native("CreateWindowExW"))?
    };
    MAIN.set(hwnd as usize);
    let window = Window(hwnd);
    let dpi = dpi_of(hwnd);
    let (width, height) = frame_size(
        if page == Page::Guide {
            PREFERRED_GUIDE_SIZE
        } else if host.container().is_some() {
            PREFERRED_CONTAINED_SIZE
        } else {
            PREFERRED_SIZE
        },
        dpi,
    );
    let (width, height) = (width.min(area.width()), height.min(area.height()));
    // SAFETY: sizes and centers our own hidden window.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            area.left + (area.width() - width) / 2,
            area.top + (area.height() - height) / 2,
            width,
            height,
            (SWP_NOACTIVATE | SWP_NOZORDER) as u32,
        )
    }
    .ok()
    .map_err(native("SetWindowPos"))?;

    let picture = || create_child(hwnd, classes.0, PREVIEW_CLASS, w!(""), 0, 0);
    let (first, second, calendar) = (picture()?, picture()?, picture()?);

    session.read(host);
    if page != Page::Clock {
        session.enter(host, page);
    }
    let view = View::at(session.page());
    let data = session.data(host, dpi);
    let appearance = system_appearance();
    let renderer = Renderer::new()?;
    let preview_renderer = Renderer::new()?;
    let clock = |window| ClockPreview {
        child: Child::new(window),
        surface: preview_renderer.create_surface(window),
    };
    let clocks = [clock(first), clock(second)];
    let text = Text {
        renderer,
        formats: RefCell::new(HashMap::new()),
        dpi: Cell::new(dpi),
    };
    let scene = layout(&data, client_size(hwnd), dpi, Scroll::default(), &text);
    let mut surface = Surface {
        hwnd,
        text,
        target: Target::default(),
        painted: Vec::new(),
        view,
        data,
        scene,
        appearance,
        chrome: Chrome::new(appearance),
        taskbar: host.preview_taskbar(),
        edits: Vec::new(),
        edit_fonts: None,
        preview: Preview {
            renderer: preview_renderer,
            clocks,
            calendar: Child::new(calendar),
            calendar_surface: CalendarPictureSurface::new(calendar),
            clock: session.preview_clock().cloned(),
            worst_case: None,
            too_large: None,
        },
        list: None,
        failure: None,
        behind: None,
    };
    surface.set_appearance(appearance);
    SURFACE.set(Some(surface));
    Ok((window, classes))
}

/// Move the keyboard between our own windows, only while this window has it.
fn take_focus(window: HWND, target: HWND) {
    // SAFETY: plain queries and a focus change within the thread's windows.
    unsafe {
        if GetForegroundWindow() == window && GetFocus() != target {
            let _ = SetFocus(Some(target));
            with_surface(|surface| surface.publish());
        }
    }
}

/// A banner is said once for each opening, like a status message.
fn announce_banner(window: HWND) {
    let announce =
        with_surface(|surface| surface.data.banner.is_some() || surface.view.page == Page::Guide)
            == Some(true);
    // SAFETY: a plain query.
    if !announce || !unsafe { UiaClientsAreListening() } {
        return;
    }
    let accessible = ACCESSIBLE.with_borrow_mut(|slot| {
        slot.get_or_insert_with(|| Rc::new(SettingsAccessible::new(window, Snapshot::default())))
            .clone()
    });
    accessible.set(SNAPSHOT.with_borrow(Clone::clone));
}

/// The monitor the open window is on.
pub(crate) fn window_monitor() -> Option<PhysicalRect> {
    let window = main_window();
    if window.is_null() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is correctly sized and writable.
    unsafe { GetMonitorInfoW(monitor_of(window), &mut info) }
        .ok()
        .ok()?;
    let m = info.rcMonitor;
    PhysicalRect::new(m.left, m.top, m.right - m.left, m.bottom - m.top).ok()
}

/// The colors and clock size of the taskbar are read by `preview_taskbar`; this
/// is the rest of what [`Host::copy`] and [`Host::open`] need Windows for.
pub fn copy_to_clipboard(text: &str) -> Result<(), ClipboardError> {
    WindowsClipboard::new(main_window()).set_text(text)
}

/// Open `what` with Windows; false if it would not. `Open::Releases` opens the
/// latest release; an app that knows the page an update check found opens that.
pub fn open_in_windows(what: &Open) -> bool {
    let window = main_window();
    let owner = (!window.is_null()).then_some(window);
    match what {
        Open::Releases => dialogs::open_url(owner, update_check::RELEASES_URL),
        Open::ReleaseNotes => dialogs::open_url(owner, &whats_new::RELEASE.page()),
        Open::UserGuide => dialogs::open_url(owner, USER_GUIDE_URL),
        Open::ProblemForm => dialogs::open_url(owner, PROBLEM_URL),
        Open::Website(url) => dialogs::open_url(owner, url),
        Open::LogFolder => dialogs::open_log_folder(owner),
        Open::ThemesFolder => dialogs::open_themes_folder(owner),
    }
}

fn create_child(
    parent: HWND,
    module: HINSTANCE,
    class: PCWSTR,
    text: PCWSTR,
    style: i32,
    id: isize,
) -> Result<HWND, RenderError> {
    // SAFETY: a child of our own window.
    unsafe {
        CreateWindowExW(
            0,
            class,
            text,
            (WS_CHILD | WS_CLIPSIBLINGS | style) as u32,
            0,
            0,
            0,
            0,
            Some(parent),
            Some(id as HMENU),
            Some(module),
            None,
        )
    }
    .ok()
    .map_err(native("CreateWindowExW"))
}

/// An edit control, after the label that names it for a screen reader. The
/// label does not show.
fn create_edit(parent: HWND, field: &'static Field) -> Result<HWND, RenderError> {
    // SAFETY: this executable's own module.
    let module = unsafe { GetModuleHandleW(None) }
        .ok()
        .map_err(native("GetModuleHandleW"))?;
    let label = wide(field.label);
    create_child(
        parent,
        module,
        w!("STATIC"),
        PCWSTR(label.as_ptr()),
        WS_VISIBLE,
        0,
    )?;
    let mut style = 0;
    if field.multiline {
        style |= ES_MULTILINE | ES_AUTOVSCROLL;
        if field.readonly {
            style |= ES_READONLY | WS_VSCROLL;
        } else {
            style |= ES_WANTRETURN;
        }
    } else {
        style |= ES_AUTOHSCROLL;
    }
    if field.digits {
        style |= ES_NUMBER;
    }
    let index = FIELDS.iter().position(|f| f.id == field.id).unwrap_or(0);
    create_child(
        parent,
        module,
        w!("EDIT"),
        w!(""),
        style,
        FIRST_FIELD + index as isize,
    )
}

/// A screen reader's request, as the acts a click would make.
fn automate(surface: &mut Surface, request: Request) -> Vec<Act> {
    match request {
        Request::Press(wanted) if wanted >= ENTRY => {
            surface.view.popup_select((wanted - ENTRY) as usize)
        }
        Request::Press(wanted) => {
            surface.view.close_popup();
            match surface.widget_of(wanted) {
                Some(id) => surface.view.activate(&surface.scene.controls, id),
                None => Vec::new(),
            }
        }
        Request::Collapse => {
            surface.view.close_popup();
            Vec::new()
        }
        Request::Focus(wanted) => {
            if let Some(id) = surface.widget_of(wanted) {
                surface.view.keyboard = true;
                surface.view.set_focus(&surface.scene.controls, id);
            }
            Vec::new()
        }
    }
}

fn window_text(hwnd: HWND) -> String {
    // SAFETY: the buffer holds the length asked for and the terminator.
    unsafe {
        let length = GetWindowTextLengthW(hwnd).max(0);
        let mut buffer = vec![0u16; length as usize + 1];
        let copied = GetWindowTextW(hwnd, windows_core::PWSTR(buffer.as_mut_ptr()), length + 1);
        String::from_utf16_lossy(&buffer[..copied.max(0) as usize])
    }
}

/// The window's outer size for a client size in 96-DPI units.
fn frame_size((width, height): (i32, i32), dpi: u32) -> (i32, i32) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: scale_dip(width, dpi),
        bottom: scale_dip(height, dpi),
    };
    // SAFETY: `rect` is writable.
    let _ =
        unsafe { AdjustWindowRectExForDpi(&mut rect, WS_OVERLAPPEDWINDOW as u32, false, 0, dpi) };
    (rect.right - rect.left, rect.bottom - rect.top)
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: invoked by Windows for our own window on the UI thread.
    crate::ui_guard::run_settings(0, || unsafe { window_body(hwnd, message, wp, lp) })
}

/// # Safety
/// Only for our own Settings window on the UI thread.
unsafe fn window_body(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: contract above; no borrow is held across a call that re-enters here.
    unsafe {
        if theme::is_appearance_message(message, lp) {
            push(Event::Refresh);
            return DefWindowProcW(hwnd, message, wp, lp);
        }
        match message as i32 {
            WM_GETOBJECT if is_root_object(lp) => {
                let accessible = ACCESSIBLE.with_borrow_mut(|slot| {
                    slot.get_or_insert_with(|| {
                        let snapshot = SNAPSHOT.with_borrow(Clone::clone);
                        Rc::new(SettingsAccessible::new(hwnd, snapshot))
                    })
                    .clone()
                });
                return_object(accessible.root(), hwnd, wp, lp)
            }
            _ if message == WM_SETTINGS_AUTOMATION => {
                if let Some(request) = Request::decode(wp, lp) {
                    push(Event::Automation(request));
                }
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                let painted = with_surface(|surface| {
                    surface.painted.clear();
                    surface.render();
                });
                if painted.is_none() {
                    push(Event::Paint);
                }
                0
            }
            WM_SIZE => {
                with_surface(|surface| {
                    // A list does not follow its field.
                    surface.view.close_popup();
                    surface.sync_list();
                    surface.render();
                });
                0
            }
            WM_MOVE | WM_NCLBUTTONDOWN => {
                push(Event::CloseList);
                DefWindowProcW(hwnd, message, wp, lp)
            }
            // Another monitor's taskbar may look different.
            WM_EXITSIZEMOVE | WM_DISPLAYCHANGE => {
                push(Event::Refresh);
                DefWindowProcW(hwnd, message, wp, lp)
            }
            WM_DPICHANGED => {
                // SAFETY: the message's LPARAM points at the suggested rectangle.
                let to = *(lp as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    to.left,
                    to.top,
                    to.right - to.left,
                    to.bottom - to.top,
                    (SWP_NOACTIVATE | SWP_NOZORDER) as u32,
                );
                push(Event::Refresh);
                0
            }
            WM_GETMINMAXINFO => {
                let (width, height) = frame_size(MINIMUM_SIZE, dpi_of(hwnd));
                let area = work_area(monitor_of(hwnd));
                // SAFETY: the message's LPARAM points at a writable MINMAXINFO.
                let info = &mut *(lp as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT {
                    x: width.min(area.width()),
                    y: height.min(area.height()),
                };
                0
            }
            WM_MOUSEMOVE => {
                if !TRACKING_MOUSE.get() {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE as u32,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TRACKING_MOUSE.set(TrackMouseEvent(&mut track).as_bool());
                }
                let (x, y) = unpack_client_point(lp);
                push(Event::PointerMove(x, y));
                0
            }
            WM_MOUSELEAVE => {
                TRACKING_MOUSE.set(false);
                push(Event::PointerLeave);
                0
            }
            WM_LBUTTONDOWN => {
                let (x, y) = unpack_client_point(lp);
                push(Event::PointerDown(x, y));
                let _ = SetCapture(hwnd);
                0
            }
            WM_LBUTTONUP => {
                let (x, y) = unpack_client_point(lp);
                // Queued first: releasing the capture cancels a press.
                push(Event::PointerUp(x, y));
                let _ = ReleaseCapture();
                0
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                push(Event::CancelPress);
                DefWindowProcW(hwnd, message, wp, lp)
            }
            WM_COMMAND => {
                let code = (wp >> 16) as i32;
                let id = usize::try_from((wp & 0xFFFF) as isize - FIRST_FIELD)
                    .ok()
                    .and_then(|index| FIELDS.get(index))
                    .map(|field| field.id);
                if let Some(id) = id {
                    if code == EN_CHANGE {
                        push(Event::Edited);
                    } else if code == EN_SETFOCUS {
                        push(Event::EditFocused(id));
                    }
                }
                0
            }
            // A read-only field asks as a static control.
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
                let (text, back, brush) = EDIT_COLORS.get();
                let dc = wp as HDC;
                SetTextColor(dc, text);
                SetBkColor(dc, back);
                brush as LRESULT
            }
            WM_SETFOCUS => {
                push(Event::Focused);
                0
            }
            WM_ACTIVATE => {
                if (wp & 0xFFFF) as i32 == WA_INACTIVE {
                    push(Event::CloseList);
                }
                DefWindowProcW(hwnd, message, wp, lp)
            }
            WM_CLOSE => {
                push(Event::Close);
                0
            }
            _ => DefWindowProcW(hwnd, message, wp, lp),
        }
    }
}

unsafe extern "system" fn preview_proc(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    crate::ui_guard::run_settings(0, || {
        // SAFETY: invoked by Windows for our own window on the UI thread.
        unsafe {
            match message as i32 {
                WM_ERASEBKGND => 1,
                // The window lists what these show.
                WM_GETOBJECT if is_root_object(lp) => picture_object(hwnd, wp, lp),
                WM_PAINT => {
                    let _ = ValidateRect(Some(hwnd), None);
                    let painted = with_surface(|surface| {
                        if let Err(error) = surface.paint_preview(true) {
                            surface.failure = Some(error);
                        }
                    });
                    if painted.is_none() {
                        push(Event::Paint);
                    }
                    0
                }
                _ => DefWindowProcW(hwnd, message, wp, lp),
            }
        }
    })
}

unsafe extern "system" fn list_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::ui_guard::run_settings(0, || {
        // SAFETY: invoked by Windows for our own window on the UI thread.
        unsafe {
            let line = || {
                let (row, border) = list_metrics(dpi_of(hwnd));
                let (_, y) = unpack_client_point(lp);
                (y - border).div_euclid(row.max(1))
            };
            match message as i32 {
                WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
                WM_ERASEBKGND => 1,
                WM_PAINT => {
                    let _ = ValidateRect(Some(hwnd), None);
                    let painted = with_surface(|surface| {
                        if let Some(list) = &mut surface.list {
                            list.painted.clear();
                        }
                        if let Err(error) = surface.paint_list() {
                            surface.failure = Some(error);
                        }
                    });
                    if painted.is_none() {
                        push(Event::Paint);
                    }
                    0
                }
                WM_MOUSEMOVE => {
                    push(Event::ListHover(line()));
                    0
                }
                WM_LBUTTONUP => {
                    push(Event::ListClick(line()));
                    0
                }
                _ => DefWindowProcW(hwnd, message, wp, lp),
            }
        }
    })
}
