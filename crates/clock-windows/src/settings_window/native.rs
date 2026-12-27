//! The Settings window on Windows (UI thread only): the window and its drawing,
//! the two edit controls, the preview's own window and the open list.
//!
//! Everything exists only while the window is open. It has no timer or thread.
//! Window procedures queue [`Event`]s, or repaint from the state they own when
//! Windows runs a loop of its own, as while the window is being sized;
//! [`SettingsWindow::service`] acts on the queue outside the callbacks.
use super::{
    Font, Id, TITLE,
    paint::{Align, Cmd, edit_rect, list_metrics, paint, paint_popup},
    provider::{
        ENTRY, Element, LIST, Request, Role, SettingsAccessible, Snapshot, WM_SETTINGS_AUTOMATION,
    },
    scene::{Kind, MINIMUM_SIZE, Measure, PREFERRED_SIZE, PageData, Scene, Widget, layout},
    session::{Effect, Host, PreviewTaskbar, Session, dimmed},
    theme::{Appearance, Chrome, SystemColors},
    view::{Act, Key, Modifiers, View, place_list},
};
use crate::{
    accessibility::{is_root_object, return_object},
    bindings::*,
    matching,
    preferences_store::PreferencesStore,
    render::{
        BASE_DPI, PaintOutcome, PaintRequest, PixelSize, RenderError, Renderer, WorstCase,
        native::{ClockSurface, RECREATE_TARGET, color, native},
        scale_dip,
    },
    settings_model::{PreviewClock, SettingsController},
    theme::{self, Rgb, SystemAppearance, TaskbarColors, clock_palette},
    ui::{
        ClientRect,
        native::{Target, to_d2d_rect, to_d2d_stroke_rect, to_rounded_rect, unpack_client_point},
    },
};
use clock_core::{ClockText, CompiledFormat, FontColor, PhysicalRect, TextAlignment, TextStyle};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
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
const FORMAT_CONTROL: isize = 101;
const SIZE_CONTROL: isize = 102;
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

fn main_window() -> HWND {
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

/// What draws the preview's clock, with the code that draws the real one.
struct Preview {
    child: Child,
    renderer: Renderer,
    surface: ClockSurface,
    clock: Option<PreviewClock>,
    /// The worst case of the format it was built for.
    worst_case: Option<(CompiledFormat, WorstCase)>,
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
    format_edit: Child,
    size_edit: Child,
    /// The fonts of the edit controls, and the DPI they are for.
    edit_fonts: Option<(u32, HFONT, HFONT)>,
    preview: Preview,
    list: Option<ListWindow>,
    failure: Option<RenderError>,
}

impl Surface {
    /// Lay out, draw and place everything for the current values and size.
    fn render(&mut self) {
        if let Err(error) = self.try_render() {
            self.failure = Some(error);
        }
    }

    fn try_render(&mut self) -> Result<(), RenderError> {
        // SAFETY: a plain query; a minimized window is not drawn.
        if unsafe { IsIconic(self.hwnd) }.as_bool() {
            return Ok(());
        }
        let size = client_size(self.hwnd);
        let dpi = dpi_of(self.hwnd);
        self.text.dpi.set(dpi);
        self.scene = layout(&self.data, size, dpi, self.view.scroll, &self.text);
        self.view.settle(&self.scene);
        self.place_controls(dpi);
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
        self.paint_preview(dpi, false)?;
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
            for child in [self.format_edit.hwnd, self.size_edit.hwnd] {
                let _ = InvalidateRect(Some(child), None, true);
            }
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
        for (edit, font) in [(self.format_edit.hwnd, mono), (self.size_edit.hwnd, body)] {
            // SAFETY: messages to our own controls; the font outlives its use.
            unsafe {
                SendMessageW(edit, WM_SETFONT as u32, font as usize, 1);
                SendMessageW(
                    edit,
                    EM_SETMARGINS as u32,
                    (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                    0,
                );
            }
        }
        if let Some((_, old_mono, old_body)) = self.edit_fonts.replace((dpi, mono, body)) {
            // SAFETY: no control uses these any longer.
            unsafe {
                let _ = DeleteObject(old_mono as HGDIOBJ);
                let _ = DeleteObject(old_body as HGDIOBJ);
            }
        }
    }

    fn place_controls(&mut self, dpi: u32) {
        self.fonts_for(dpi);
        let line = self.text.line(Font::Mono);
        for (id, multiline) in [(Id::Format, true), (Id::Size, false)] {
            let place = self.scene.widget(id).map(|widget| {
                let rect = edit_rect(widget.rect, multiline, line, dpi);
                let clip = self.scene.visible(widget).unwrap_or_default();
                (rect, clip)
            });
            let enabled = self.scene.widget(id).is_some_and(|w| w.enabled);
            let child = if multiline {
                &mut self.format_edit
            } else {
                &mut self.size_edit
            };
            if child.place(place) {
                // What it uncovered.
                self.painted.clear();
                self.preview.surface.mark_dirty();
            }
            // SAFETY: our own control.
            unsafe {
                SendMessageW(child.hwnd, EM_SETREADONLY as u32, usize::from(!enabled), 0);
            }
        }
    }

    /// The clock in the preview strip.
    fn paint_preview(&mut self, dpi: u32, again: bool) -> Result<(), RenderError> {
        let shown = self.preview.clock.as_ref().filter(|_| {
            self.scene
                .widget(Id::Preview)
                .is_some_and(|w| self.scene.visible(w).is_some())
        });
        let Some(clock) = shown else {
            self.preview.child.place(None);
            return Ok(());
        };
        let rect = self.scene.clock;
        let clip = if self.scene.widget(Id::Preview).is_some_and(|w| w.scrolls) {
            self.scene.viewport
        } else {
            rect
        };
        self.preview.child.place(Some((rect, clip)));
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
        let background = clock.background_color.map(Rgb::from);
        let (palette, edge) = clock_palette(self.taskbar.system, self.taskbar.colors, background);
        // A clock that is no longer the draft's is dimmed.
        let stale = self.data.preview.stale;
        let font_color = if stale {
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
        if again {
            self.preview.surface.mark_dirty();
        }
        let text = ClockText {
            lines: clock.lines.clone(),
        };
        let outcome = self.preview.surface.paint(
            &self.preview.renderer,
            &PaintRequest {
                text: &text,
                worst_case,
                dpi,
                font_pt: clock.font_pt,
                style: clock.style,
                font_color,
                palette,
                edge,
                text_area: None,
                divider: None,
                vertical: false,
            },
        )?;
        // Too large for this taskbar: the message at the editor says so.
        if matches!(outcome, PaintOutcome::Overflow(_)) {
            self.preview.child.place(None);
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
        let Some(rect) = self.scene.widget(owner).map(|w| w.rect) else {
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
            Kind::Link | Kind::Button | Kind::Primary | Kind::Chip | Kind::Step { .. } => {
                Role::Button
            }
            Kind::Swatch(current) => {
                if let Some(c) = current {
                    name = format!("{name}, now #{:02x}{:02x}{:02x}", c.r, c.g, c.b);
                }
                Role::Button
            }
            Kind::Check | Kind::Switch => Role::CheckBox,
            Kind::Segment => Role::Radio,
            Kind::DropDown => {
                value = widget.text.clone();
                on = open == Some(widget.id);
                Role::ComboBox
            }
            Kind::Text { .. } => Role::Text,
            Kind::Heading => Role::Heading,
            Kind::Message { .. } | Kind::Status => Role::Live,
            Kind::Preview => Role::Image,
            Kind::Card | Kind::Edit { .. } => return None,
        };
        Some(Element {
            code: code(widget.id),
            role,
            name,
            value,
            rect: widget.rect,
            offscreen: self.scene.visible(widget).is_none(),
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
            .widgets
            .iter()
            .find(|w| code(w.id) == wanted)
            .map(|w| w.id)
    }

    /// The edit control that the view's focus is on.
    fn edit_of(&self, id: Id) -> Option<HWND> {
        match id {
            Id::Format => Some(self.format_edit.hwnd),
            Id::Size => Some(self.size_edit.hwnd),
            _ => None,
        }
    }
}

/// A number for each widget, stable across layouts.
fn code(id: Id) -> u32 {
    let (kind, value) = match id {
        Id::Nav(page) => (1, page as u32),
        Id::Exit => (2, 0),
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

/// The open Settings window.
pub struct SettingsWindow<S: PreferencesStore, H: Host> {
    // Drop order: the window, then its classes.
    window: Window,
    _classes: Classes,
    session: Session<S>,
    host: H,
    open: bool,
    /// An access key was used while Alt is still down.
    alt_used: bool,
    started: Instant,
}

impl<S: PreferencesStore, H: Host> SettingsWindow<S, H> {
    /// Create, place, draw and show the window on the monitor of the pointer.
    /// The thread has one at a time.
    pub fn open(controller: SettingsController<S>, mut host: H) -> Result<Self, RenderError> {
        if !main_window().is_null() {
            return Err(native("Settings is open")(windows_core::Error::empty()));
        }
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
        let title = wide(TITLE);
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
        let (width, height) = frame_size(PREFERRED_SIZE, dpi);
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

        let child = |class: PCWSTR, text: PCWSTR, style: i32, id: isize| {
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
                    Some(hwnd),
                    Some(id as HMENU),
                    Some(classes.0),
                    None,
                )
            }
            .ok()
            .map_err(native("CreateWindowExW"))
        };
        // A label before each field names it for a screen reader; neither shows.
        child(w!("STATIC"), w!("Format"), WS_VISIBLE, 0)?;
        let format_edit = child(
            w!("EDIT"),
            w!(""),
            ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL,
            FORMAT_CONTROL,
        )?;
        child(
            w!("STATIC"),
            w!("Maximum font size in points"),
            WS_VISIBLE,
            0,
        )?;
        let size_edit = child(w!("EDIT"), w!(""), ES_AUTOHSCROLL, SIZE_CONTROL)?;
        let preview_window = child(PREVIEW_CLASS, w!(""), 0, 0)?;

        let session = Session::new(controller, &mut host);
        let view = View::default();
        let data = session.data(&mut host, view.page, dpi);
        let appearance = system_appearance();
        let renderer = Renderer::new()?;
        let preview_renderer = Renderer::new()?;
        let preview_surface = preview_renderer.create_surface(preview_window);
        let text = Text {
            renderer,
            formats: RefCell::new(HashMap::new()),
            dpi: Cell::new(dpi),
        };
        let scene = layout(&data, client_size(hwnd), dpi, 0, &text);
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
            format_edit: Child::new(format_edit),
            size_edit: Child::new(size_edit),
            edit_fonts: None,
            preview: Preview {
                child: Child::new(preview_window),
                renderer: preview_renderer,
                surface: preview_surface,
                clock: session.preview_clock().cloned(),
                worst_case: None,
            },
            list: None,
            failure: None,
        };
        surface.set_appearance(appearance);
        set_edit_texts(&surface, &session);
        surface.render();
        if let Some(error) = surface.failure.take() {
            return Err(error);
        }
        SURFACE.set(Some(surface));

        // SAFETY: shows and activates our own window.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
        after_showing();
        with_surface(|surface| {
            surface.painted.clear();
            surface.preview.surface.mark_dirty();
            surface.render();
        });
        Ok(Self {
            window,
            _classes: classes,
            session,
            host,
            open: true,
            alt_used: false,
            started: Instant::now(),
        })
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Keys and the wheel, before the message is translated and dispatched:
    /// true if it was used.
    pub fn handle_message(&mut self, message: &MSG) -> bool {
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
                    surface.view.wheel(&surface.scene, delta);
                    if surface.view.popup.is_none() {
                        surface.sync_list();
                    }
                    surface.render();
                });
                true
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let used = self.key(message);
                if used && message.message == WM_SYSKEYDOWN as u32 {
                    self.alt_used = true;
                }
                used
            }
            // Windows would take Alt, released after a key it never saw, as a
            // call for the window menu.
            WM_SYSKEYUP if message.wParam == VK_MENU as usize => std::mem::take(&mut self.alt_used),
            _ => false,
        }
    }

    fn key(&mut self, message: &MSG) -> bool {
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
        let typing = with_surface(|surface| surface.view.popup.is_some()) == Some(true);
        if matches!(key, Key::Char(_)) && !alt && !typing {
            return false;
        }
        // What was typed last counts before the key does.
        self.pull_edits();
        let Some((acts, used)) = with_surface(|surface| {
            let modifiers = Modifiers { shift, ctrl, alt };
            let result = surface.view.key(&surface.scene, key, modifiers, now);
            surface.sync_list();
            result
        }) else {
            return false;
        };
        if used {
            self.run(acts);
            self.refresh(true);
        }
        used
    }

    /// Take the edit controls' text into the draft.
    fn pull_edits(&mut self) {
        let Some((format, size)) = with_surface(|s| (s.format_edit.hwnd, s.size_edit.hwnd)) else {
            return;
        };
        self.session
            .set_format(&mut self.host, &window_text(format));
        self.session
            .set_font_size(&mut self.host, &window_text(size));
    }

    fn run(&mut self, acts: Vec<Act>) {
        for act in acts {
            if !self.open {
                return;
            }
            let Some(view) = with_surface(|s| s.view.clone()) else {
                return;
            };
            let effects = self.session.perform(&mut self.host, &view, act);
            self.apply(effects);
        }
    }

    fn apply(&mut self, effects: Vec<Effect>) {
        let hwnd = self.window.0;
        for effect in effects {
            match effect {
                Effect::Reload => {
                    with_surface(|surface| set_edit_texts(surface, &self.session));
                }
                Effect::Insert(part) => {
                    let text = wide(&part);
                    if let Some(edit) = with_surface(|s| s.format_edit.hwnd) {
                        // SAFETY: `text` is NUL-terminated and outlives the call;
                        // the replacement can be undone.
                        unsafe {
                            SendMessageW(edit, EM_REPLACESEL as u32, 1, text.as_ptr() as isize);
                        }
                    }
                    self.pull_edits();
                }
                Effect::OpenList {
                    owner,
                    items,
                    selected,
                } => {
                    with_surface(|surface| {
                        surface.view.reveal(&surface.scene, owner);
                        surface.render();
                        surface.view.open(owner, items, selected, 12);
                        surface.sync_list();
                    });
                }
                Effect::PickColor(id, start) => {
                    if let Some(color) = choose_color(hwnd, start) {
                        self.session.set_color(&mut self.host, id, color);
                    }
                }
                Effect::ConfirmRecovery { close } => {
                    let yes = confirm_recovery(hwnd);
                    let Some(view) = with_surface(|s| s.view.clone()) else {
                        continue;
                    };
                    let effects = self.session.apply(&mut self.host, &view, close, Some(yes));
                    self.apply(effects);
                }
                Effect::Focus(id, selection) => {
                    // The layout has to know about the message first.
                    self.refresh(false);
                    let edit = with_surface(|surface| {
                        surface.view.keyboard = true;
                        surface.view.set_focus(&surface.scene, id);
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
                        surface.edit_of(id)
                    });
                    if let Some(edit) = edit.flatten() {
                        // SAFETY: moves the keyboard between our own windows,
                        // only while this window has it.
                        unsafe {
                            if GetForegroundWindow() == hwnd {
                                let _ = SetFocus(Some(edit));
                            }
                        }
                    }
                }
                Effect::Close => self.open = false,
            }
        }
    }

    /// Show the session's current values; `focus` also moves the keyboard to
    /// where the view has it.
    fn refresh(&mut self, focus: bool) {
        if !self.open {
            return;
        }
        let Some(page) = with_surface(|s| s.view.page) else {
            return;
        };
        let dpi = dpi_of(self.window.0);
        let data = self.session.data(&mut self.host, page, dpi);
        let clock = self.session.preview_clock().cloned();
        let target = with_surface(|surface| {
            surface.data = data;
            surface.preview.clock = clock;
            surface.sync_list();
            surface.render();
            surface.edit_of(surface.view.focus).unwrap_or(surface.hwnd)
        });
        if let Some(target) = target
            && focus
        {
            // SAFETY: moves the keyboard between our own windows, only while
            // this window has it.
            unsafe {
                if GetForegroundWindow() == self.window.0 && GetFocus() != target {
                    let _ = SetFocus(Some(target));
                    with_surface(|surface| surface.publish());
                }
            }
        }
    }

    /// Act on what the window procedures queued. Returns whether the window is
    /// still open.
    pub fn service(&mut self) -> Result<bool, RenderError> {
        // Whether the values may have changed, or only what is under the pointer.
        let mut changed = false;
        let mut pointed = false;
        let mut focus = false;
        while self.open
            && let Some(event) = next_event()
        {
            if matches!(
                event,
                Event::PointerMove(..)
                    | Event::PointerLeave
                    | Event::CancelPress
                    | Event::ListHover(_)
                    | Event::Paint
            ) {
                pointed = true;
            } else {
                changed = true;
            }
            match event {
                Event::Edited => self.pull_edits(),
                Event::Close => {
                    let effects = self.session.close();
                    self.apply(effects);
                }
                Event::Refresh => {
                    TASKBAR.set(None);
                    let taskbar = self.host.preview_taskbar();
                    let appearance = system_appearance();
                    with_surface(|surface| {
                        surface.taskbar = taskbar;
                        surface.set_appearance(appearance);
                        surface.text.formats.borrow_mut().clear();
                        surface.painted.clear();
                        surface.preview.surface.mark_dirty();
                        surface.preview.renderer.refresh_system_font();
                    });
                    self.session.evaluate(&mut self.host);
                }
                Event::Paint => {
                    with_surface(|surface| {
                        surface.painted.clear();
                        surface.preview.surface.mark_dirty();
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
                        surface.view.reveal(&surface.scene, id);
                        surface.view.close_popup();
                        surface.sync_list();
                    });
                }
                Event::CancelPress => {
                    with_surface(|surface| surface.view.pressed = None);
                }
                Event::PointerMove(x, y) => {
                    with_surface(|surface| surface.view.pointer_move(&surface.scene, x, y));
                }
                Event::PointerLeave => {
                    with_surface(|surface| surface.view.pointer_leave());
                }
                Event::PointerDown(x, y) => {
                    focus = true;
                    with_surface(|surface| {
                        surface.view.pointer_down(&surface.scene, x, y);
                        surface.sync_list();
                    });
                }
                Event::PointerUp(x, y) => {
                    self.pull_edits();
                    let acts =
                        with_surface(|surface| surface.view.pointer_up(&surface.scene, x, y));
                    self.run(acts.unwrap_or_default());
                }
                Event::ListHover(line) => {
                    with_surface(|surface| {
                        if let Ok(line) = usize::try_from(line) {
                            surface.view.popup_hover(line);
                        }
                    });
                }
                Event::ListClick(line) => {
                    let acts = with_surface(|surface| {
                        let acts = usize::try_from(line)
                            .map_or_else(|_| Vec::new(), |line| surface.view.popup_click(line));
                        surface.sync_list();
                        acts
                    });
                    self.run(acts.unwrap_or_default());
                }
                Event::Automation(request) => {
                    focus = true;
                    self.pull_edits();
                    let acts = with_surface(|surface| {
                        let acts = automate(surface, request);
                        surface.sync_list();
                        acts
                    });
                    self.run(acts.unwrap_or_default());
                }
            }
        }
        if changed {
            self.refresh(focus);
        } else if pointed {
            with_surface(Surface::render);
        }
        if let Some(error) = with_surface(|s| s.failure.take()).flatten() {
            self.open = false;
            return Err(error);
        }
        Ok(self.open)
    }

    /// Run a message loop until the window closes. For the development example.
    pub fn run_until_closed(&mut self) -> Result<(), RenderError> {
        let mut message = MSG::default();
        while self.open {
            // SAFETY: a standard UI-thread message loop.
            let status = unsafe { GetMessageW(&mut message, None, 0, 0).0 };
            if status <= 0 {
                self.open = false;
                break;
            }
            if !self.handle_message(&message) {
                // SAFETY: dispatches the message received above.
                unsafe {
                    let _ = TranslateMessage(&message);
                    let _ = DispatchMessageW(&message);
                }
            }
            if crate::ui_guard::take_panic() {
                self.open = false;
                return Err(RenderError::Native {
                    operation: "Settings callback panic",
                    code: 0x8000_4005u32 as i32,
                });
            }
            self.service()?;
        }
        Ok(())
    }
}

/// What the app holds while Settings is closed: its renderer and a window that
/// has been drawn with it. The measurements of the development example start
/// from here, so that they count what opening Settings adds.
pub struct Idle {
    hwnd: HWND,
    _surface: ClockSurface,
    _renderer: Renderer,
}
impl Drop for Idle {
    fn drop(&mut self) {
        // SAFETY: our own window.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
pub fn idle_like_the_app() -> Result<Idle, RenderError> {
    // SAFETY: a hidden window of a system class.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW as u32,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            80,
            48,
            None,
            None,
            None,
            None,
        )
    }
    .ok()
    .map_err(native("CreateWindowExW"))?;
    let renderer = Renderer::new()?;
    let mut surface = renderer.create_surface(hwnd);
    let (palette, edge) = clock_palette(theme::system_appearance(), None, None);
    surface.fill(&renderer, palette, edge)?;
    Ok(Idle {
        hwnd,
        _surface: surface,
        _renderer: renderer,
    })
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
                Some(id) => surface.view.activate(&surface.scene, id),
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
                surface.view.set_focus(&surface.scene, id);
            }
            Vec::new()
        }
    }
}

fn set_edit_texts<S: PreferencesStore>(surface: &Surface, session: &Session<S>) {
    let draft = session.controller.draft();
    for (edit, value) in [
        (
            surface.format_edit.hwnd,
            draft.format.replace("\r\n", "\n").replace('\n', "\r\n"),
        ),
        (surface.size_edit.hwnd, draft.font_size.clone()),
    ] {
        if window_text(edit) != value {
            let text = wide(&value);
            // SAFETY: `text` is NUL-terminated and outlives the call.
            let _ = unsafe { SetWindowTextW(edit, PCWSTR(text.as_ptr())) };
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

/// The Windows color dialog; `None` on cancel.
fn choose_color(owner: HWND, start: Option<FontColor>) -> Option<FontColor> {
    let mut custom = [0 as COLORREF; 16];
    let mut dialog = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: start.map_or(0, |c| colorref(c.into())),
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

fn confirm_recovery(owner: HWND) -> bool {
    let text = wide(crate::settings_model::RECOVERY_QUESTION);
    // SAFETY: a modal box owned by our window; `text` outlives the call.
    unsafe {
        MessageBoxW(
            Some(owner),
            PCWSTR(text.as_ptr()),
            w!("ElevenClock-rs"),
            (MB_YESNO | MB_ICONQUESTION) as u32,
        ) == IDYES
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
    crate::ui_guard::run(0, || unsafe { window_body(hwnd, message, wp, lp) })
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
                let id = match (wp & 0xFFFF) as isize {
                    FORMAT_CONTROL => Some(Id::Format),
                    SIZE_CONTROL => Some(Id::Size),
                    _ => None,
                };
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
    crate::ui_guard::run(0, || {
        // SAFETY: invoked by Windows for our own window on the UI thread.
        unsafe {
            match message as i32 {
                WM_ERASEBKGND => 1,
                WM_PAINT => {
                    let _ = ValidateRect(Some(hwnd), None);
                    let painted = with_surface(|surface| {
                        let dpi = surface.text.dpi.get();
                        if let Err(error) = surface.paint_preview(dpi, true) {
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
    crate::ui_guard::run(0, || {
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
