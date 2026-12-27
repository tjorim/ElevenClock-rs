//! Native Win32/Direct2D calendar pop-up window (Windows, UI thread only).
//!
//! Lifetime follows #240 proposal #4: the window, class registration and Direct2D
//! drawing surface are created on open and released on close, with no timers or
//! background threads. Window callbacks hold no borrowed state across calls that
//! can re-enter and never unwind across FFI (`ui_guard::run`).
use super::{
    CalendarColors, CalendarLayout, ClientRect, HitTarget, Key, POPUP_GAP_DIP, PopupOutcome,
    handle_click, handle_key, header_title, place_popup, weekday_header_label,
};
use crate::{
    bindings::*,
    render::{
        BASE_DPI, PixelSize, RenderError, Renderer, font_size_px,
        native::{RECREATE_TARGET, color, native},
        scale_dip,
    },
    theme::Rgb,
};
use clock_core::{CalendarState, PhysicalRect, TextAlignment, TextStyle};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    marker::PhantomData,
};
use time::Date;
use windows_core::{PCWSTR, w};

const CLASS_NAME: PCWSTR = w!("ElevenClock-rs.CalendarPopup");
const CYCLE_TIMER_ID: usize = 1;
const HEADER_FONT_PT: u8 = 11;
const BUTTON_FONT_PT: u8 = 10;
const DAY_FONT_PT: u8 = 9;
const CAPTION_FONT_PT: u8 = 8;

#[derive(Clone, Copy, Debug)]
enum PopupEvent {
    Paint,
    MouseMove { x: i32, y: i32 },
    MouseLeave,
    MouseDown { x: i32, y: i32 },
    MouseUp { x: i32, y: i32 },
    CancelPress,
    KeyDown { key: Key, shift_or_ctrl: bool },
    Deactivated,
    FocusLost,
    CloseRequested,
}

thread_local! {
    /// Queued UI events from `window_proc`. Borrowed only to push/drain, never
    /// held across Win32 or Direct2D calls.
    static EVENTS: RefCell<VecDeque<PopupEvent>> = const { RefCell::new(VecDeque::new()) };
    /// Whether `TrackMouseEvent(TME_LEAVE)` is currently armed for the popup.
    static TRACKING_MOUSE: Cell<bool> = const { Cell::new(false) };
}

fn push_event(event: PopupEvent) {
    EVENTS.with(|queue| queue.borrow_mut().push_back(event));
}

fn drain_events() -> Vec<PopupEvent> {
    EVENTS.with(|queue| queue.borrow_mut().drain(..).collect())
}

fn reset_callback_state() {
    EVENTS.with(|queue| queue.borrow_mut().clear());
    TRACKING_MOUSE.with(|tracking| tracking.set(false));
}

fn to_d2d_rect(r: ClientRect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left as f32,
        top: r.top as f32,
        right: r.right as f32,
        bottom: r.bottom as f32,
    }
}

fn to_rounded_rect(r: ClientRect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: to_d2d_rect(r),
        radiusX: radius,
        radiusY: radius,
    }
}

fn to_d2d_stroke_rect(r: ClientRect, stroke_px: f32) -> D2D_RECT_F {
    let half = stroke_px * 0.5;
    D2D_RECT_F {
        left: r.left as f32 + half,
        top: r.top as f32 + half,
        right: r.right as f32 - half,
        bottom: r.bottom as f32 - half,
    }
}

struct CalendarFormats {
    dpi: u32,
    font_generation: u64,
    header: IDWriteTextFormat,
    button: IDWriteTextFormat,
    caption: IDWriteTextFormat,
    day: IDWriteTextFormat,
    day_bold: IDWriteTextFormat,
}
impl CalendarFormats {
    fn create(renderer: &Renderer, dpi: u32) -> Result<Self, RenderError> {
        let make = |pt: u8, bold: bool, alignment: TextAlignment| {
            let px = font_size_px(pt, dpi).ok_or(RenderError::InvalidScale)?;
            renderer.text_format(
                px,
                TextStyle {
                    bold,
                    italic: false,
                    alignment,
                },
            )
        };
        Ok(Self {
            dpi,
            font_generation: renderer.font_generation(),
            header: make(HEADER_FONT_PT, true, TextAlignment::Left)?,
            button: make(BUTTON_FONT_PT, false, TextAlignment::Center)?,
            caption: make(CAPTION_FONT_PT, false, TextAlignment::Center)?,
            day: make(DAY_FONT_PT, false, TextAlignment::Center)?,
            day_bold: make(DAY_FONT_PT, true, TextAlignment::Center)?,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PaintKey {
    state: CalendarState,
    colors: CalendarColors,
    dpi: u32,
    size: PixelSize,
    hover: Option<HitTarget>,
    pressed: Option<HitTarget>,
    font_generation: u64,
    device_generation: u64,
}

/// Direct2D/DirectWrite drawing surface for one calendar pop-up HWND.
///
/// Reuses the app's existing [`Renderer`] (factories, system/user font family,
/// 96-DPI-over-physical-pixels target creation and `CreateTextFormat`/`CreateTextLayout`
/// helpers). Drop before destroying the HWND.
pub struct CalendarSurface {
    hwnd: HWND,
    target: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    formats: Option<CalendarFormats>,
    painted: Option<PaintKey>,
    device_generation: u64,
    _ui_thread: PhantomData<*const ()>,
}
impl CalendarSurface {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            target: None,
            brush: None,
            formats: None,
            painted: None,
            device_generation: 0,
            _ui_thread: PhantomData,
        }
    }

    pub fn invalidate_device(&mut self) {
        self.brush = None;
        self.target = None;
        self.painted = None;
        self.device_generation += 1;
    }

    pub fn mark_dirty(&mut self) {
        self.painted = None;
    }

    fn ensure_target(
        &mut self,
        renderer: &Renderer,
        size: PixelSize,
    ) -> Result<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush), RenderError> {
        let pixels = D2D_SIZE_U {
            width: size.width as u32,
            height: size.height as u32,
        };
        if let Some(target) = &self.target {
            // SAFETY: valid render target owned by this UI thread.
            let current = unsafe { target.GetPixelSize() };
            if current.width != pixels.width || current.height != pixels.height {
                // SAFETY: valid target; `pixels` outlives the call.
                if unsafe { target.Resize(&pixels) }.is_err() {
                    self.invalidate_device();
                } else {
                    self.painted = None;
                }
            }
        }
        if self.target.is_none() {
            let target = renderer.create_hwnd_target(self.hwnd, size)?;
            let initial = color(Rgb::new(0, 0, 0));
            // SAFETY: `initial` outlives the call.
            let brush = unsafe { target.CreateSolidColorBrush(&initial, None) }
                .map_err(native("CreateSolidColorBrush"))?;
            self.target = Some(target);
            self.brush = Some(brush);
            self.painted = None;
        }
        Ok((
            self.target.clone().expect("target created above"),
            self.brush.clone().expect("brush created above"),
        ))
    }

    fn ensure_formats(&mut self, renderer: &Renderer, dpi: u32) -> Result<(), RenderError> {
        let matching = self
            .formats
            .as_ref()
            .is_some_and(|f| f.dpi == dpi && f.font_generation == renderer.font_generation());
        if !matching {
            self.formats = Some(CalendarFormats::create(renderer, dpi)?);
        }
        Ok(())
    }

    /// Paint the calendar pop-up, skipping work when nothing changed and
    /// retrying once on `D2DERR_RECREATE_TARGET`.
    pub fn paint(
        &mut self,
        renderer: &Renderer,
        state: &CalendarState,
        colors: CalendarColors,
        layout: &CalendarLayout,
        hover: Option<HitTarget>,
        pressed: Option<HitTarget>,
    ) -> Result<bool, RenderError> {
        let key = PaintKey {
            state: *state,
            colors,
            dpi: layout.dpi,
            size: layout.size,
            hover,
            pressed,
            font_generation: renderer.font_generation(),
            device_generation: self.device_generation,
        };
        if self.painted.as_ref() == Some(&key) && self.target.is_some() {
            return Ok(false);
        }
        self.ensure_formats(renderer, layout.dpi)?;

        for attempt in 0..2 {
            match self.draw(renderer, state, colors, layout, hover, pressed) {
                Ok(()) => {
                    self.painted = Some(PaintKey {
                        device_generation: self.device_generation,
                        ..key
                    });
                    return Ok(true);
                }
                Err(RenderError::Native { code, .. })
                    if code == RECREATE_TARGET.0 && attempt == 0 =>
                {
                    self.invalidate_device();
                }
                Err(error) => {
                    self.painted = None;
                    return Err(error);
                }
            }
        }
        unreachable!("the second attempt always returns")
    }

    fn draw(
        &mut self,
        renderer: &Renderer,
        state: &CalendarState,
        colors: CalendarColors,
        layout: &CalendarLayout,
        hover: Option<HitTarget>,
        pressed: Option<HitTarget>,
    ) -> Result<(), RenderError> {
        let (target, brush) = self.ensure_target(renderer, layout.size)?;
        let formats = self.formats.as_ref().expect("formats ensured above");
        let grid = state.grid();
        let radius = layout.corner_radius_px as f32;
        let border_w = layout.border_px as f32;
        let focus_w = layout.focus_px as f32;

        // Pre-build text layouts before BeginDraw so DirectWrite errors never
        // leave a D2D BeginDraw/EndDraw pair unbalanced.
        let title_text = header_title(state.shown());
        let title_layout = renderer.text_layout(
            &formats.header,
            &title_text,
            layout.header_title.width() as f32,
            layout.header_title.height() as f32,
        )?;
        let prev_layout = renderer.text_layout(
            &formats.button,
            "\u{2039}",
            layout.prev_button.width() as f32,
            layout.prev_button.height() as f32,
        )?;
        let next_layout = renderer.text_layout(
            &formats.button,
            "\u{203A}",
            layout.next_button.width() as f32,
            layout.next_button.height() as f32,
        )?;
        let wk_header_layout = renderer.text_layout(
            &formats.caption,
            "Wk",
            layout.week_header.width() as f32,
            layout.week_header.height() as f32,
        )?;
        let today_btn_layout = renderer.text_layout(
            &formats.button,
            "Today",
            layout.today_button.width() as f32,
            layout.today_button.height() as f32,
        )?;

        let mut weekday_layouts = Vec::with_capacity(clock_core::DAYS_PER_WEEK);
        for (weekday, rect) in grid.rule.weekdays().into_iter().zip(layout.weekday_headers) {
            weekday_layouts.push((
                rect,
                renderer.text_layout(
                    &formats.caption,
                    weekday_header_label(weekday),
                    rect.width() as f32,
                    rect.height() as f32,
                )?,
            ));
        }

        let mut week_layouts = Vec::with_capacity(clock_core::GRID_WEEKS);
        let mut day_layouts =
            Vec::with_capacity(clock_core::GRID_WEEKS * clock_core::DAYS_PER_WEEK);
        for (row, (week, week_rect)) in grid.weeks.iter().zip(layout.week_cells).enumerate() {
            let label = format!("{:02}", week.iso_week.week);
            week_layouts.push((
                week_rect,
                renderer.text_layout(
                    &formats.caption,
                    &label,
                    week_rect.width() as f32,
                    week_rect.height() as f32,
                )?,
            ));
            for (col, (day, cell_rect)) in week.days.iter().zip(layout.day_cells[row]).enumerate() {
                let is_today = day.date == state.today();
                let format = if is_today {
                    &formats.day_bold
                } else {
                    &formats.day
                };
                let label = day.date.day().to_string();
                day_layouts.push((
                    row,
                    col,
                    *day,
                    cell_rect,
                    renderer.text_layout(
                        format,
                        &label,
                        cell_rect.width() as f32,
                        cell_rect.height() as f32,
                    )?,
                ));
            }
        }

        let set_brush = |rgb: Rgb| {
            let c = color(rgb);
            // SAFETY: `c` outlives the call on the UI thread.
            unsafe { brush.SetColor(&c) };
        };
        let draw_text = |rect: ClientRect, text_layout: &IDWriteTextLayout, rgb: Rgb| {
            set_brush(rgb);
            // SAFETY: called between BeginDraw and EndDraw on the UI thread.
            unsafe {
                target.DrawTextLayout(
                    windows_numerics::Vector2 {
                        x: rect.left as f32,
                        y: rect.top as f32,
                    },
                    text_layout,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        };
        let draw_button =
            |rect: ClientRect, target_id: HitTarget, text_layout: &IDWriteTextLayout| {
                let active = hover == Some(target_id) || pressed == Some(target_id);
                let rr = to_rounded_rect(rect, radius);
                // SAFETY: called between BeginDraw and EndDraw.
                unsafe {
                    if active {
                        set_brush(colors.hover);
                        target.FillRoundedRectangle(&rr, &brush);
                    }
                    set_brush(colors.border);
                    target.DrawRoundedRectangle(&rr, &brush, border_w, None);
                }
                draw_text(rect, text_layout, colors.text);
            };

        let bg = color(colors.background);
        let outer = to_d2d_stroke_rect(
            ClientRect::new(0, 0, layout.size.width, layout.size.height),
            border_w,
        );
        let week_div = D2D_RECT_F {
            left: layout.week_divider_x as f32,
            top: layout.week_divider_top as f32,
            right: (layout.week_divider_x + layout.border_px) as f32,
            bottom: layout.week_divider_bottom as f32,
        };
        let footer_div = D2D_RECT_F {
            left: layout.week_header.left as f32,
            top: layout.footer_divider_y as f32,
            right: layout.today_button.right as f32,
            bottom: (layout.footer_divider_y + layout.border_px) as f32,
        };

        // SAFETY: bracketed BeginDraw/EndDraw on the owning UI thread.
        unsafe {
            target.BeginDraw();
            target.Clear(Some(&bg));

            // Window border and structural dividers.
            set_brush(colors.border);
            target.DrawRectangle(&outer, &brush, border_w, None);
            target.FillRectangle(&week_div, &brush);
            target.FillRectangle(&footer_div, &brush);

            // Header: month/year title + previous/next month buttons.
            draw_text(layout.header_title, &title_layout, colors.text);
            draw_button(layout.prev_button, HitTarget::PrevMonth, &prev_layout);
            draw_button(layout.next_button, HitTarget::NextMonth, &next_layout);

            // Column headers: Wk | Mo Tu We Th Fr Sa Su.
            draw_text(layout.week_header, &wk_header_layout, colors.week_numbers);
            for (rect, text_layout) in &weekday_layouts {
                draw_text(*rect, text_layout, colors.muted_text);
            }

            // ISO week numbers.
            for (rect, text_layout) in &week_layouts {
                draw_text(*rect, text_layout, colors.week_numbers);
            }

            // Day grid: today and selected are distinguished by shape, weight
            // and marker bar in addition to color.
            for (row, col, day, rect, text_layout) in &day_layouts {
                let is_today = day.date == state.today();
                let is_selected = day.date == state.selected();
                let is_hovered = day.in_range
                    && (hover
                        == Some(HitTarget::Day {
                            row: *row,
                            col: *col,
                        })
                        || pressed
                            == Some(HitTarget::Day {
                                row: *row,
                                col: *col,
                            }));

                let today_bar = |r: ClientRect, rgb: Rgb| {
                    let bar_w = (r.width() * 36 / 100).max(layout.focus_px * 3);
                    let bar_h = layout.focus_px;
                    let bar_left = r.left + (r.width() - bar_w) / 2;
                    let bar_top = r.bottom - bar_h - layout.border_px * 2;
                    let bar = D2D_RECT_F {
                        left: bar_left as f32,
                        top: bar_top as f32,
                        right: (bar_left + bar_w) as f32,
                        bottom: (bar_top + bar_h) as f32,
                    };
                    set_brush(rgb);
                    target.FillRectangle(&bar, &brush);
                };

                match (is_today, is_selected) {
                    (true, true) => {
                        // Outer ring + inset solid fill + bold text + underline marker.
                        let outer_rr = to_rounded_rect(rect.inset(layout.border_px), radius);
                        let inner_rect = rect.inset(layout.border_px + layout.focus_px);
                        let inner_rr = to_rounded_rect(inner_rect, (radius - 1.0).max(1.0));
                        set_brush(colors.today);
                        target.DrawRoundedRectangle(&outer_rr, &brush, focus_w, None);
                        set_brush(colors.selected);
                        target.FillRoundedRectangle(&inner_rr, &brush);
                        draw_text(*rect, text_layout, colors.selected_text);
                        today_bar(inner_rect, colors.selected_text);
                    }
                    (false, true) => {
                        // Solid fill + crisp outer frame for non-color distinction.
                        let frame_rr = to_rounded_rect(rect.inset(layout.border_px), radius);
                        let fill_rr = to_rounded_rect(rect.inset(layout.border_px * 2), radius);
                        set_brush(colors.selected);
                        target.FillRoundedRectangle(&fill_rr, &brush);
                        set_brush(colors.text);
                        target.DrawRoundedRectangle(&frame_rr, &brush, border_w, None);
                        draw_text(*rect, text_layout, colors.selected_text);
                    }
                    (true, false) => {
                        // Distinct outline + bold text + underline bar.
                        let outline_rr = to_rounded_rect(rect.inset(layout.border_px), radius);
                        if is_hovered {
                            set_brush(colors.hover);
                            target.FillRoundedRectangle(&outline_rr, &brush);
                        }
                        set_brush(colors.today);
                        target.DrawRoundedRectangle(&outline_rr, &brush, focus_w, None);
                        draw_text(*rect, text_layout, colors.today);
                        today_bar(rect.inset(layout.border_px), colors.today);
                    }
                    (false, false) => {
                        if is_hovered {
                            let rr = to_rounded_rect(rect.inset(layout.border_px), radius);
                            set_brush(colors.hover);
                            target.FillRoundedRectangle(&rr, &brush);
                        }
                        let fg = if day.in_shown_month {
                            colors.text
                        } else {
                            colors.muted_text
                        };
                        draw_text(*rect, text_layout, fg);
                    }
                }
            }

            // Footer: Today button.
            draw_button(layout.today_button, HitTarget::Today, &today_btn_layout);

            target.EndDraw(None, None)
        }
        .ok()
        .map_err(native("EndDraw"))
    }
}

struct CalendarClass(HINSTANCE);
impl CalendarClass {
    fn register() -> Result<Self, RenderError> {
        // SAFETY: standard Win32 class registration on the UI thread.
        unsafe {
            let module = GetModuleHandleW(None)
                .ok()
                .map_err(native("GetModuleHandleW"))?;
            let cursor = LoadCursorW(None, IDC_ARROW)
                .ok()
                .map_err(native("LoadCursorW"))?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module,
                lpszClassName: CLASS_NAME,
                hCursor: cursor,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(native("RegisterClassW")(windows_core::Error::from_thread()));
            }
            Ok(Self(module))
        }
    }
}
impl Drop for CalendarClass {
    fn drop(&mut self) {
        // SAFETY: dropped after `OwnedHwnd`, so no window still uses this class.
        let _ = unsafe { UnregisterClassW(CLASS_NAME, Some(self.0)) };
    }
}

struct OwnedHwnd(HWND);
impl Drop for OwnedHwnd {
    fn drop(&mut self) {
        reset_callback_state();
        // SAFETY: window was created and is owned by this UI thread.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

pub fn monitor_work_area(anchor: PhysicalRect) -> Result<PhysicalRect, RenderError> {
    let rect = RECT {
        left: anchor.left(),
        top: anchor.top(),
        right: anchor.right(),
        bottom: anchor.bottom(),
    };
    // SAFETY: plain read-only monitor query.
    let monitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST as u32) }
        .ok()
        .map_err(native("MonitorFromRect"))?;
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is correctly sized and writable.
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .ok()
        .map_err(native("GetMonitorInfoW"))?;
    let w = info.rcWork;
    PhysicalRect::new(w.left, w.top, w.right - w.left, w.bottom - w.top)
        .map_err(|_| RenderError::InvalidScale)
}

/// Default anchor rectangle for the development example: a clock-sized slot at
/// the bottom-right of the primary display's taskbar (or bottom-right of the
/// monitor when no bottom taskbar is docked).
pub fn default_anchor() -> Result<PhysicalRect, RenderError> {
    let origin = RECT {
        left: 0,
        top: 0,
        right: 1,
        bottom: 1,
    };
    // SAFETY: plain read-only monitor query.
    let monitor = unsafe { MonitorFromRect(&origin, MONITOR_DEFAULTTONEAREST as u32) }
        .ok()
        .map_err(native("MonitorFromRect"))?;
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is correctly sized and writable.
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .ok()
        .map_err(native("GetMonitorInfoW"))?;
    let mon = info.rcMonitor;
    let work = info.rcWork;
    let clock_w = 76;
    if mon.bottom > work.bottom {
        let bar_h = (mon.bottom - work.bottom).max(1);
        PhysicalRect::new(work.right - clock_w - 8, work.bottom, clock_w, bar_h)
            .map_err(|_| RenderError::InvalidScale)
    } else {
        let clock_h = 48;
        PhysicalRect::new(
            mon.right - clock_w - 8,
            mon.bottom - clock_h,
            clock_w,
            clock_h,
        )
        .map_err(|_| RenderError::InvalidScale)
    }
}

/// Live native calendar pop-up. Created on open, released on close (drop).
pub struct CalendarPopup {
    // Drop order is significant:
    // 1. `surface` releases Direct2D target & brush while the HWND is alive.
    // 2. `window` destroys the HWND while the class is still registered.
    // 3. `_class` unregisters the window class.
    surface: CalendarSurface,
    window: OwnedHwnd,
    _class: CalendarClass,
    state: CalendarState,
    colors: CalendarColors,
    layout: CalendarLayout,
    bounds: PhysicalRect,
    hover: Option<HitTarget>,
    pressed: Option<HitTarget>,
    focused: bool,
    dismiss_on_focus_loss: bool,
    open: bool,
}
impl CalendarPopup {
    /// Create, place, paint and show the pop-up beside `anchor`.
    pub fn open(
        renderer: &Renderer,
        anchor: PhysicalRect,
        today: Date,
        colors: CalendarColors,
    ) -> Result<Self, RenderError> {
        Self::open_with_dismiss(renderer, anchor, today, colors, true)
    }

    /// Create, place, paint and show the pop-up beside `anchor`, optionally
    /// keeping it open on focus loss (for screenshots and automated harnesses).
    pub fn open_with_dismiss(
        renderer: &Renderer,
        anchor: PhysicalRect,
        today: Date,
        colors: CalendarColors,
        dismiss_on_focus_loss: bool,
    ) -> Result<Self, RenderError> {
        reset_callback_state();
        let work_area = monitor_work_area(anchor)?;
        let class = CalendarClass::register()?;
        // SAFETY: creates a hidden popup on the anchor's monitor so
        // GetDpiForWindow reports that monitor's DPI without needing shcore.dll.
        let hwnd = unsafe {
            let module = GetModuleHandleW(None)
                .ok()
                .map_err(native("GetModuleHandleW"))?;
            CreateWindowExW(
                (WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as u32,
                CLASS_NAME,
                w!("ElevenClock-rs Calendar"),
                WS_POPUP,
                anchor.left(),
                anchor.top(),
                1,
                1,
                None,
                None,
                Some(module),
                None,
            )
            .ok()
            .map_err(native("CreateWindowExW"))?
        };
        let window = OwnedHwnd(hwnd);

        let query_dpi = |h: HWND| {
            // SAFETY: valid window owned by this thread.
            let d = unsafe { GetDpiForWindow(h) };
            if d == 0 { BASE_DPI } else { d }
        };
        let mut dpi = query_dpi(window.0);
        let mut layout = CalendarLayout::for_dpi(dpi);
        let mut bounds = place_popup(
            anchor,
            work_area,
            layout.size,
            scale_dip(POPUP_GAP_DIP, dpi),
        );
        // SAFETY: sizes and positions our own hidden window.
        unsafe {
            SetWindowPos(
                window.0,
                None,
                bounds.left(),
                bounds.top(),
                bounds.width(),
                bounds.height(),
                (SWP_NOACTIVATE | SWP_NOZORDER) as u32,
            )
            .ok()
            .map_err(native("SetWindowPos"))?;
        }
        // Re-check DPI if the placed bounds landed on a different scale.
        let final_dpi = query_dpi(window.0);
        if final_dpi != dpi {
            dpi = final_dpi;
            layout = CalendarLayout::for_dpi(dpi);
            bounds = place_popup(
                anchor,
                work_area,
                layout.size,
                scale_dip(POPUP_GAP_DIP, dpi),
            );
            // SAFETY: re-sizes our own hidden window at its target monitor DPI.
            unsafe {
                SetWindowPos(
                    window.0,
                    None,
                    bounds.left(),
                    bounds.top(),
                    bounds.width(),
                    bounds.height(),
                    (SWP_NOACTIVATE | SWP_NOZORDER) as u32,
                )
                .ok()
                .map_err(native("SetWindowPos"))?;
            }
        }

        // Best-effort Windows 11 rounded corners and drop shadow.
        let preference = DWMWCP_ROUND;
        // SAFETY: valid HWND and pointer to a 4-byte DWM enum value.
        let _ = unsafe {
            DwmSetWindowAttribute(
                window.0,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                std::ptr::from_ref(&preference).cast(),
                std::mem::size_of_val(&preference) as u32,
            )
        };

        let state = CalendarState::new(today);
        let mut surface = CalendarSurface::new(window.0);
        // Paint the first frame before exposing the window to avoid a blank flash.
        surface.paint(renderer, &state, colors, &layout, None, None)?;

        // SAFETY: shows and attempts to focus our own popup on the UI thread.
        let focused = unsafe {
            let _ = ShowWindow(window.0, SW_SHOW);
            let fg = SetForegroundWindow(window.0).as_bool();
            let _ = SetFocus(Some(window.0));
            fg
        };
        // Discard any synchronous WM_PAINT queued during ShowWindow while
        // preserving any immediate close/deactivation signal.
        let pending = drain_events();
        let mut open = true;
        for event in pending {
            if matches!(event, PopupEvent::CloseRequested)
                || (dismiss_on_focus_loss
                    && matches!(event, PopupEvent::Deactivated | PopupEvent::FocusLost))
            {
                open = false;
            }
        }
        // Request one confirming paint now that the window is visible.
        if open {
            surface.mark_dirty();
            surface.paint(renderer, &state, colors, &layout, None, None)?;
        }

        Ok(Self {
            surface,
            window,
            _class: class,
            state,
            colors,
            layout,
            bounds,
            hover: None,
            pressed: None,
            focused,
            dismiss_on_focus_loss,
            open,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.window.0
    }

    pub fn state(&self) -> &CalendarState {
        &self.state
    }

    pub fn bounds(&self) -> PhysicalRect {
        self.bounds
    }

    pub fn dpi(&self) -> u32 {
        self.layout.dpi
    }

    /// Whether Windows granted foreground activation when the pop-up opened.
    pub fn focused(&self) -> bool {
        self.focused
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Drain queued window events, update state and repaint as needed.
    /// Returns `Ok(true)` while open, `Ok(false)` once closed.
    pub fn service(&mut self, renderer: &Renderer) -> Result<bool, RenderError> {
        if !self.open {
            return Ok(false);
        }
        let mut need_paint = false;
        for event in drain_events() {
            match event {
                PopupEvent::Paint => {
                    self.surface.mark_dirty();
                    need_paint = true;
                }
                PopupEvent::MouseMove { x, y } => {
                    let next = self.layout.hit_test(x, y);
                    if next != self.hover {
                        self.hover = next;
                        need_paint = true;
                    }
                }
                PopupEvent::MouseLeave => {
                    if self.hover.take().is_some() {
                        need_paint = true;
                    }
                }
                PopupEvent::MouseDown { x, y } => {
                    let target = self.layout.hit_test(x, y);
                    if target != self.pressed {
                        self.pressed = target;
                        need_paint = true;
                    }
                }
                PopupEvent::MouseUp { x, y } => {
                    let released = self.layout.hit_test(x, y);
                    let was_pressed = self.pressed.take();
                    if was_pressed.is_some() {
                        need_paint = true;
                    }
                    if let (Some(down), Some(up)) = (was_pressed, released)
                        && down == up
                        && handle_click(&mut self.state, up) == PopupOutcome::Repaint
                    {
                        need_paint = true;
                    }
                }
                PopupEvent::CancelPress => {
                    if self.pressed.take().is_some() {
                        need_paint = true;
                    }
                }
                PopupEvent::KeyDown { key, shift_or_ctrl } => {
                    match handle_key(&mut self.state, key, shift_or_ctrl) {
                        PopupOutcome::Close => {
                            self.open = false;
                            break;
                        }
                        PopupOutcome::Repaint => need_paint = true,
                        PopupOutcome::Ignored => {}
                    }
                }
                PopupEvent::Deactivated | PopupEvent::FocusLost => {
                    if self.dismiss_on_focus_loss {
                        self.open = false;
                        break;
                    }
                }
                PopupEvent::CloseRequested => {
                    self.open = false;
                    break;
                }
            }
        }
        if !self.open {
            return Ok(false);
        }
        if need_paint {
            self.surface.paint(
                renderer,
                &self.state,
                self.colors,
                &self.layout,
                self.hover,
                self.pressed,
            )?;
        }
        Ok(true)
    }

    /// Run a blocking Win32 message loop for at most `duration`, then mark the
    /// pop-up closed. Used by cycle harnesses to exercise open/paint/close.
    pub fn run_for(
        &mut self,
        renderer: &Renderer,
        duration: std::time::Duration,
    ) -> Result<(), RenderError> {
        let ms = duration.as_millis().clamp(1, u128::from(u32::MAX)) as u32;
        // SAFETY: arms a one-shot wakeup timer on our own window and kills it below.
        unsafe {
            let _ = SetTimer(Some(self.window.0), CYCLE_TIMER_ID, ms, None);
        }
        let result = self.run_until_closed(renderer);
        // SAFETY: cancels the timer on our own window before returning.
        unsafe {
            let _ = KillTimer(Some(self.window.0), CYCLE_TIMER_ID);
        }
        result
    }

    /// Run a blocking Win32 message loop until the pop-up closes (Escape, loss
    /// of focus, DPI change, or window close). Creates no timers.
    pub fn run_until_closed(&mut self, renderer: &Renderer) -> Result<(), RenderError> {
        let mut msg = MSG::default();
        while self.open {
            // SAFETY: standard UI-thread message loop.
            let status = unsafe { GetMessageW(&mut msg, None, 0, 0).0 };
            if status <= 0 {
                self.open = false;
                break;
            }
            // SAFETY: dispatches the message received above.
            unsafe {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
            if crate::ui_guard::take_panic() {
                self.open = false;
                return Err(RenderError::Native {
                    operation: "CalendarPopup callback panic",
                    code: 0x8000_4005u32 as i32,
                });
            }
            if !self.service(renderer)? {
                break;
            }
        }
        Ok(())
    }
}

fn translate_vk(wparam: WPARAM) -> Option<Key> {
    match wparam as i32 {
        VK_LEFT => Some(Key::Left),
        VK_RIGHT => Some(Key::Right),
        VK_UP => Some(Key::Up),
        VK_DOWN => Some(Key::Down),
        VK_PRIOR => Some(Key::PageUp),
        VK_NEXT => Some(Key::PageDown),
        VK_HOME => Some(Key::Home),
        VK_END => Some(Key::End),
        VK_ESCAPE => Some(Key::Escape),
        code if code == i32::from(b'T') => Some(Key::Today),
        _ => None,
    }
}

fn unpack_client_point(lp: LPARAM) -> (i32, i32) {
    (
        i32::from(lp as u16 as i16),
        i32::from((lp >> 16) as u16 as i16),
    )
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Never unwind across FFI: panic is recorded and the loop closes cleanly.
    // SAFETY: invoked by Windows for our own popup window on the UI thread.
    crate::ui_guard::run(0, || unsafe { window_proc_body(hwnd, message, wp, lp) })
}

/// # Safety
/// Called only for our own `CalendarPopup` window on the UI thread.
unsafe fn window_proc_body(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: contract above; no RefCell borrow is held across any Win32 call.
    unsafe {
        match message as i32 {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                push_event(PopupEvent::Paint);
                let _ = ValidateRect(Some(hwnd), None);
                0
            }
            WM_MOUSEMOVE => {
                if !TRACKING_MOUSE.with(Cell::get) {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE as u32,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut track).as_bool() {
                        TRACKING_MOUSE.with(|t| t.set(true));
                    }
                }
                let (x, y) = unpack_client_point(lp);
                push_event(PopupEvent::MouseMove { x, y });
                0
            }
            WM_MOUSELEAVE => {
                TRACKING_MOUSE.with(|t| t.set(false));
                push_event(PopupEvent::MouseLeave);
                0
            }
            WM_LBUTTONDOWN => {
                let (x, y) = unpack_client_point(lp);
                push_event(PopupEvent::MouseDown { x, y });
                let _ = SetCapture(hwnd);
                0
            }
            WM_LBUTTONUP => {
                let (x, y) = unpack_client_point(lp);
                // Queue the click first: ReleaseCapture sends WM_CAPTURECHANGED before it
                // returns, and the CancelPress that queues would discard the press.
                push_event(PopupEvent::MouseUp { x, y });
                let _ = ReleaseCapture();
                0
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                push_event(PopupEvent::CancelPress);
                if message == WM_CANCELMODE as u32 {
                    let _ = ReleaseCapture();
                }
                0
            }
            WM_KEYDOWN => {
                if let Some(key) = translate_vk(wp) {
                    let shift = GetKeyState(VK_SHIFT) < 0;
                    let ctrl = GetKeyState(VK_CONTROL) < 0;
                    push_event(PopupEvent::KeyDown {
                        key,
                        shift_or_ctrl: shift || ctrl,
                    });
                    0
                } else {
                    DefWindowProcW(hwnd, message, wp, lp)
                }
            }
            WM_ACTIVATE => {
                if (wp & 0xFFFF) as i32 == WA_INACTIVE {
                    push_event(PopupEvent::Deactivated);
                }
                DefWindowProcW(hwnd, message, wp, lp)
            }
            WM_KILLFOCUS => {
                push_event(PopupEvent::FocusLost);
                DefWindowProcW(hwnd, message, wp, lp)
            }
            WM_TIMER if wp == CYCLE_TIMER_ID => {
                push_event(PopupEvent::CloseRequested);
                0
            }
            WM_CLOSE | WM_DPICHANGED => {
                push_event(PopupEvent::CloseRequested);
                0
            }
            _ => DefWindowProcW(hwnd, message, wp, lp),
        }
    }
}
