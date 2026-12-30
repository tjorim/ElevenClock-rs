//! Native Win32/Direct2D calendar pop-up window (Windows, UI thread only).
//!
//! The window, its class registration and the Direct2D drawing surface are created
//! on open and released on close, so a closed pop-up costs nothing. It has no
//! timer or thread of its own ([`CalendarPopup::run_for`], for harnesses, is the
//! exception). The window procedure only queues values; [`CalendarPopup::service`]
//! acts on them outside the callback, and a panic never unwinds across FFI.
use super::{
    CalendarColors, CalendarLayout, ClientRect, CloseCause, DayLine, Focus, HitTarget, Key,
    MonthWheel, POPUP_GAP_DIP, PopupOutcome, calendar_fonts, handle_click, handle_key,
    handle_wheel, header_title, place_popup,
    provider::{CalendarAccessible, WM_POPUP_AUTOMATION},
    span_labels,
    themes::CalendarStyle,
    title_labels,
    tree::{Action, Snapshot, notices},
};
use crate::{
    accessibility::{is_root_object, return_object},
    bindings::*,
    render::{
        BASE_DPI, PixelSize, RenderError, Renderer, font_size_px,
        native::{RECREATE_TARGET, color, native},
        scale_dip,
    },
    support::WindowsClipboard,
    theme::Rgb,
    ui::native::{Target, to_d2d_rect, to_d2d_stroke_rect, to_rounded_rect, unpack_client_point},
};
use clock_core::{
    CalendarOptions, CalendarSpacing, CalendarView, CompiledFormat, Names, PhysicalRect,
    TextAlignment, TextStyle,
    calendar::{CalendarState, DAYS_PER_WEEK, TALL_WEEKS, YearMonth},
};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::VecDeque,
    marker::PhantomData,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use time::Date;
use windows_core::{PCWSTR, w};

const CLASS_NAME: PCWSTR = w!("ElevenClock-rs.CalendarPopup");
const CYCLE_TIMER_ID: usize = 1;
/// Ends [`CalendarPopup::serve_for`]; taken from the queue, never dispatched.
const SERVE_TIMER_ID: usize = 2;
/// A frame waits for input that is already queued, but while more keeps coming no
/// longer than this.
const LONGEST_WAIT: Duration = Duration::from_millis(33);
/// Longer than any month's name in any font.
const MEASURE_LENGTH: f32 = 10_000.0;
/// Posted to our own window so that a message loop blocked in `GetMessageW`
/// returns after a *sent* message (deactivation, close) queued an event.
const WM_POPUP_WAKE: u32 = WM_APP as u32 + 1;

#[derive(Clone, Copy, Debug)]
enum PopupEvent {
    Paint,
    MouseMove { x: i32, y: i32 },
    MouseLeave,
    MouseDown { x: i32, y: i32 },
    MouseUp { x: i32, y: i32 },
    CancelPress,
    KeyDown { key: Key, shift_or_ctrl: bool },
    Wheel { delta: i32, at: Instant },
    Automation(Action),
    FocusGained,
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
    /// What a screen reader would be told, from before the window is shown
    /// until it is destroyed.
    static SNAPSHOT: RefCell<Option<Snapshot>> = const { RefCell::new(None) };
    /// Created when a UI Automation client first asks or listens. Never borrowed
    /// across a call out: the `Rc` is cloned first.
    static ACCESSIBLE: RefCell<Option<Rc<CalendarAccessible>>> = const { RefCell::new(None) };
}

fn accessible(hwnd: HWND) -> Option<Rc<CalendarAccessible>> {
    let snapshot = SNAPSHOT.with_borrow(Clone::clone)?;
    Some(ACCESSIBLE.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| Rc::new(CalendarAccessible::new(hwnd, snapshot)))
            .clone()
    }))
}

/// Give UI Automation the new state and, if anyone listens, say what changed.
fn publish(hwnd: HWND, snapshot: Snapshot, invoked: &[Action]) {
    let old = SNAPSHOT.replace(Some(snapshot.clone()));
    let notices = old.map_or_else(Vec::new, |old| notices(&old, &snapshot));
    if let Some(current) = ACCESSIBLE.with(|slot| slot.borrow().clone()) {
        current.set(snapshot);
    }
    // SAFETY: a plain query.
    if (notices.is_empty() && invoked.is_empty()) || !unsafe { UiaClientsAreListening() } {
        return;
    }
    let Some(accessible) = accessible(hwnd) else {
        return;
    };
    for action in invoked {
        if let Action::Invoke(element) = action {
            accessible.raise_invoked(*element);
        }
    }
    for notice in notices {
        accessible.raise(notice);
    }
}

/// Detach UI Automation before the window goes.
fn retract() {
    SNAPSHOT.set(None);
    if let Some(accessible) = ACCESSIBLE.with(|slot| slot.borrow_mut().take()) {
        accessible.disconnect();
    }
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

struct CalendarFormats {
    dpi: u32,
    spacing: CalendarSpacing,
    font_generation: u64,
    /// The theme's font, if it names one.
    family: Option<Arc<str>>,
    header: IDWriteTextFormat,
    button: IDWriteTextFormat,
    caption: IDWriteTextFormat,
    day: IDWriteTextFormat,
    day_bold: IDWriteTextFormat,
    /// The selected day in the user's format.
    value: IDWriteTextFormat,
    view: CalendarView,
    /// The month names of a tall view; nothing for the others.
    labels: Option<MonthFormats>,
}

/// How a tall view writes its months: in the strip, or as headings.
struct MonthFormats {
    /// The selected day's month.
    current: IDWriteTextFormat,
    other: IDWriteTextFormat,
    /// Another month's where there is no muted color to set it apart.
    small: IDWriteTextFormat,
}
impl CalendarFormats {
    fn create(
        renderer: &Renderer,
        dpi: u32,
        spacing: CalendarSpacing,
        family: Option<Arc<str>>,
        view: CalendarView,
    ) -> Result<Self, RenderError> {
        let fonts = calendar_fonts(spacing);
        let make = |pt: u8, bold: bool, alignment: TextAlignment| {
            let px = font_size_px(pt, dpi).ok_or(RenderError::InvalidScale)?;
            let style = TextStyle {
                bold,
                italic: false,
                alignment,
            };
            match &family {
                Some(family) => renderer.text_format_family(family, px, style),
                None => renderer.text_format(px, style),
            }
        };
        let value = make(fonts.day, false, TextAlignment::Left)?;
        renderer.trim_with_ellipsis(&value)?;
        let header = make(fonts.header, true, TextAlignment::Left)?;
        // Month names of other languages, and a theme's font, may be wider than
        // what the layout was made for. Cut, they stay clear of the buttons.
        renderer.trim_with_ellipsis(&header)?;
        let caption = make(fonts.caption, false, TextAlignment::Center)?;
        renderer.trim_with_ellipsis(&caption)?;
        // Cut with an ellipsis where even the short name is too wide, as in a
        // theme's font.
        let label = |pt: u8, bold: bool, alignment: TextAlignment| {
            let format = make(pt, bold, alignment)?;
            renderer.trim_with_ellipsis(&format)?;
            Ok::<_, RenderError>(format)
        };
        let labels = match view {
            CalendarView::Continuous => Some(MonthFormats {
                current: label(fonts.caption, true, TextAlignment::Center)?,
                other: label(fonts.caption, false, TextAlignment::Center)?,
                small: label(fonts.caption, false, TextAlignment::Center)?,
            }),
            CalendarView::Stacked => Some(MonthFormats {
                current: label(fonts.day, true, TextAlignment::Left)?,
                other: label(fonts.day, true, TextAlignment::Left)?,
                small: label(fonts.caption, false, TextAlignment::Left)?,
            }),
            CalendarView::Month | CalendarView::SideBySide => None,
        };
        Ok(Self {
            view,
            labels,
            value,
            dpi,
            spacing,
            font_generation: renderer.font_generation(),
            header,
            button: make(fonts.button, false, TextAlignment::Center)?,
            caption,
            day: make(fonts.day, false, TextAlignment::Center)?,
            day_bold: make(fonts.day, true, TextAlignment::Center)?,
            family,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PaintKey {
    state: CalendarState,
    day: DayLine,
    colors: CalendarColors,
    family: Option<Arc<str>>,
    layout: CalendarLayout,
    hover: Option<HitTarget>,
    pressed: Option<HitTarget>,
    focus: Focus,
    keys: bool,
    font_generation: u64,
    device_generation: u64,
}

/// The calendar drawn into a window that takes no input: the Settings preview.
/// It is the pop-up's own drawing.
pub(crate) struct CalendarPictureSurface(CalendarSurface);
impl CalendarPictureSurface {
    pub(crate) fn new(hwnd: HWND) -> Self {
        Self(CalendarSurface::new(hwnd))
    }
    pub(crate) fn mark_dirty(&mut self) {
        self.0.mark_dirty();
    }
    /// Draw `today` selected, at `dpi`; nothing when it is already shown.
    pub(crate) fn paint(
        &mut self,
        renderer: &Renderer,
        options: CalendarOptions,
        style: &CalendarStyle,
        format: &CompiledFormat,
        today: Date,
        dpi: u32,
    ) -> Result<(), RenderError> {
        let mut state = CalendarState::new(today);
        state.set_view(options.view);
        let day = DayLine::new(format, today);
        let layout = CalendarLayout::new(dpi, options).with_corners(style.corner_radius);
        self.0
            .paint(
                renderer,
                &state,
                &day,
                style,
                &layout,
                InputState::default(),
            )
            .map(drop)
    }
}

/// Where the pointer and the keyboard are; drawn on top of the calendar.
#[derive(Clone, Copy, Debug, Default)]
struct InputState {
    hover: Option<HitTarget>,
    pressed: Option<HitTarget>,
    focus: Focus,
    /// The last input was a key: the day the keyboard is on is framed also
    /// where it is not selected.
    keys: bool,
}

/// Direct2D drawing surface of one pop-up window, using the app's [`Renderer`]
/// for factories, fonts and targets. Drop before destroying the HWND.
struct CalendarSurface {
    hwnd: HWND,
    target: Target,
    formats: Option<CalendarFormats>,
    painted: Option<PaintKey>,
    _ui_thread: PhantomData<*const ()>,
}
impl CalendarSurface {
    fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            target: Target::default(),
            formats: None,
            painted: None,
            _ui_thread: PhantomData,
        }
    }

    fn invalidate_device(&mut self) {
        self.target.invalidate();
        self.painted = None;
    }

    fn mark_dirty(&mut self) {
        self.painted = None;
    }

    fn ensure_target(
        &mut self,
        renderer: &Renderer,
        size: PixelSize,
    ) -> Result<(ID2D1HwndRenderTarget, ID2D1SolidColorBrush), RenderError> {
        let (target, brush, fresh) = self.target.ensure(renderer, self.hwnd, size)?;
        if fresh {
            self.painted = None;
        }
        Ok((target, brush))
    }

    fn ensure_formats(
        &mut self,
        renderer: &Renderer,
        dpi: u32,
        spacing: CalendarSpacing,
        family: Option<Arc<str>>,
        view: CalendarView,
    ) -> Result<(), RenderError> {
        let matching = self.formats.as_ref().is_some_and(|f| {
            f.view == view
                && f.dpi == dpi
                && f.spacing == spacing
                && f.font_generation == renderer.font_generation()
                && f.family == family
        });
        if !matching {
            self.formats = Some(CalendarFormats::create(
                renderer, dpi, spacing, family, view,
            )?);
        }
        Ok(())
    }

    /// Paint the calendar pop-up, skipping work when nothing changed and
    /// retrying once on `D2DERR_RECREATE_TARGET`.
    fn paint(
        &mut self,
        renderer: &Renderer,
        state: &CalendarState,
        day: &DayLine,
        style: &CalendarStyle,
        layout: &CalendarLayout,
        input: InputState,
    ) -> Result<bool, RenderError> {
        let key = PaintKey {
            state: *state,
            day: day.clone(),
            colors: style.colors,
            family: style.font.clone(),
            layout: *layout,
            hover: input.hover,
            pressed: input.pressed,
            focus: input.focus,
            keys: input.keys,
            font_generation: renderer.font_generation(),
            device_generation: self.target.device_generation(),
        };
        if self.painted.as_ref() == Some(&key) && self.target.exists() {
            return Ok(false);
        }
        let CalendarOptions { spacing, view, .. } = layout.options;
        self.ensure_formats(renderer, layout.dpi, spacing, style.font.clone(), view)?;

        for attempt in 0..2 {
            match self.draw(renderer, state, day, style.colors, layout, input) {
                Ok(()) => {
                    self.painted = Some(PaintKey {
                        device_generation: self.target.device_generation(),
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
        day_line: &DayLine,
        colors: CalendarColors,
        layout: &CalendarLayout,
        input: InputState,
    ) -> Result<(), RenderError> {
        let InputState {
            hover,
            pressed,
            focus,
            keys,
        } = input;
        let (target, brush) = self.ensure_target(renderer, layout.size)?;
        let names = day_line.names();
        let formats = self.formats.as_ref().expect("formats ensured above");
        let radius = layout.corner_radius_px as f32;
        let border_w = layout.border_px as f32;
        let focus_w = layout.focus_px as f32;

        // Pre-build text layouts before BeginDraw so DirectWrite errors never
        // leave a D2D BeginDraw/EndDraw pair unbalanced.
        // Without the selected day there is no box for a failed copy: it is said
        // in place of the month title until another day is selected.
        let failure = (layout.day_text.is_none() && day_line.failed()).then(|| day_line.status());
        let view = layout.options.view;
        let grids: Vec<_> = (0..state.grids())
            .filter_map(|slot| state.grid_at(slot))
            .collect();
        // Side by side every month has its title; otherwise there is one, the
        // selected day's.
        let columns = if view == CalendarView::SideBySide {
            grids.len()
        } else {
            1
        };
        let mut title_layouts = Vec::with_capacity(columns);
        for grid in grids.iter().take(columns) {
            let month = if columns > 1 {
                grid.month
            } else {
                state.shown()
            };
            // A failed copy takes the place of the selected day's month.
            let failure = failure.filter(|_| month == state.shown());
            let format = if failure.is_some() {
                &formats.value
            } else {
                &formats.header
            };
            let (width, height) = (
                layout.header_title.width() as f32,
                layout.header_title.height() as f32,
            );
            let title = match failure {
                Some(failure) => Cow::Borrowed(failure),
                None => fitting(renderer, format, title_labels(names, month), width)?.into(),
            };
            title_layouts.push(renderer.text_layout(format, &title, width, height)?);
        }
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
        // The tall views turn the same two characters up and down, around the
        // middle of what is drawn of each.
        let turned = if view.is_tall() {
            Some([
                turned_up_or_down(&prev_layout, layout.prev_button)?,
                turned_up_or_down(&next_layout, layout.next_button)?,
            ])
        } else {
            None
        };
        // The months beside the continuous view's weeks, or above the stacked
        // view's grids.
        let mut spans = Vec::new();
        let mut headings = Vec::new();
        if let Some(labels) = &formats.labels {
            let small = colors.muted_text == colors.text;
            let format = |month| {
                if month == state.shown() {
                    &labels.current
                } else if small {
                    &labels.small
                } else {
                    &labels.other
                }
            };
            if view == CalendarView::Continuous {
                for span in grids.iter().flat_map(|grid| grid.month_spans()) {
                    let Some(rect) = layout.span_rect(span.row, span.rows) else {
                        continue;
                    };
                    let inset = layout.border_px * 2;
                    let rect = ClientRect {
                        top: rect.top + inset,
                        bottom: rect.bottom - inset,
                        ..rect
                    };
                    let month = span.month;
                    let text = strip_label(renderer, format(month), names, month, rect)?;
                    spans.push((span.month == state.shown(), rect, text));
                }
            } else {
                for (slot, grid) in grids.iter().enumerate() {
                    let row = layout.heading_rect(state, slot);
                    let indent = layout.border_px * 4;
                    let rect = ClientRect {
                        left: row.left + indent,
                        ..row
                    };
                    let text = renderer.text_layout(
                        format(grid.month),
                        &header_title(names, grid.month),
                        rect.width() as f32,
                        rect.height() as f32,
                    )?;
                    // The line runs from two indents past the name.
                    let line = rect.left + text_width(&text)?.ceil() as i32 + indent * 2;
                    headings.push((grid.month == state.shown(), rect, line, text));
                }
            }
        }
        // Hidden parts have no place, and so nothing to lay out or draw.
        let button = |rect: ClientRect, label: &str| {
            renderer
                .text_layout(
                    &formats.button,
                    label,
                    rect.width() as f32,
                    rect.height() as f32,
                )
                .map(|text| (rect, text))
        };
        let today_button = layout
            .today_button
            .map(|rect| button(rect, "Today"))
            .transpose()?;
        let wk_header = layout
            .week_header
            .map(|rect| {
                renderer
                    .text_layout(
                        &formats.caption,
                        "Wk",
                        rect.width() as f32,
                        rect.height() as f32,
                    )
                    .map(|text| (rect, text))
            })
            .transpose()?;
        let copy_button = layout
            .copy_button
            .map(|rect| button(rect, day_line.button_label()))
            .transpose()?;
        let day_text = layout
            .day_text
            .map(|rect| {
                renderer
                    .text_layout(
                        &formats.value,
                        &day_line.shown(),
                        rect.width() as f32,
                        rect.height() as f32,
                    )
                    .map(|text| (rect, text))
            })
            .transpose()?;

        // The column headers are the same above every month.
        let mut weekday_layouts = Vec::with_capacity(DAYS_PER_WEEK);
        for (weekday, rect) in state
            .rule()
            .weekdays()
            .into_iter()
            .zip(layout.weekday_headers)
        {
            weekday_layouts.push((
                rect,
                renderer.text_layout(
                    &formats.caption,
                    names.weekday_shortest(weekday),
                    rect.width() as f32,
                    rect.height() as f32,
                )?,
            ));
        }

        let mut week_layouts = Vec::with_capacity(TALL_WEEKS * columns);
        let mut day_layouts = Vec::with_capacity(TALL_WEEKS * DAYS_PER_WEEK * columns);
        for (month, grid) in grids.iter().enumerate() {
            for (row, week) in grid.weeks().iter().enumerate() {
                // In a month's own grid, a row can hold nothing of it.
                if !week.days.iter().any(|day| state.shows(day)) {
                    continue;
                }
                if let Some(week_rect) = layout.week_rect(state, month, row) {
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
                }
                let cells = week.days.iter().enumerate();
                for (col, day) in cells.filter(|(_, day)| state.shows(day)) {
                    let cell_rect = layout.day_rect(state, month, row, col);
                    let is_today = day.date == state.today();
                    let format = if is_today {
                        &formats.day_bold
                    } else if state.is_dimmed(day) && colors.muted_text == colors.text {
                        // Without a muted color, neighbouring months are set smaller.
                        &formats.caption
                    } else {
                        &formats.day
                    };
                    let label = day.date.day().to_string();
                    day_layouts.push((
                        HitTarget::Day { month, row, col },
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
        }

        // The line beside the week numbers, per month where they have their own;
        // under the stacked view's headings there is none.
        let mut dividers = Vec::new();
        if let Some(divider) = layout.week_divider {
            if view == CalendarView::Stacked {
                dividers.push(ClientRect {
                    bottom: layout.weekday_headers[0].bottom,
                    ..divider
                });
                for slot in 0..grids.len() {
                    let top = layout.heading_rect(state, slot).bottom;
                    let height = layout.day_cells[0][0].height() * state.grid_rows(slot) as i32;
                    dividers.push(ClientRect::new(divider.left, top, divider.width(), height));
                }
            } else {
                dividers.extend((0..columns).map(|month| layout.in_month(month, divider)));
            }
        }
        // Where each month starts in the continuous view, along the cell edges.
        let mut steps = Vec::new();
        if view == CalendarView::Continuous {
            for (_, day, rect, _) in &day_layouts {
                if day.date.day() == 1 {
                    let left = layout.day_cells[0][0].left;
                    let right = layout.day_cells[0][DAYS_PER_WEEK - 1].right;
                    steps.extend(month_step(*rect, left, right, layout.border_px));
                }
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
        // Text turned a quarter, which ClearType's colored edges do not suit.
        let draw_turned =
            |turn: &windows_numerics::Matrix3x2, text_layout: &IDWriteTextLayout, rgb: Rgb| {
                set_brush(rgb);
                // SAFETY: called between BeginDraw and EndDraw on the UI thread;
                // both matrices outlive their calls.
                unsafe {
                    target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                    target.SetTransform(turn);
                    target.DrawTextLayout(
                        windows_numerics::Vector2 { x: 0.0, y: 0.0 },
                        text_layout,
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                    target.SetTransform(&windows_numerics::Matrix3x2 {
                        m11: 1.0,
                        m12: 0.0,
                        m21: 0.0,
                        m22: 1.0,
                        m31: 0.0,
                        m32: 0.0,
                    });
                    target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
                }
            };
        let draw_button = |rect: ClientRect,
                           target_id: HitTarget,
                           text_layout: &IDWriteTextLayout,
                           turn: Option<windows_numerics::Matrix3x2>| {
            let active = hover == Some(target_id) || pressed == Some(target_id);
            // High contrast has no hover color: thicken the outline instead.
            let outline = if active && colors.hover == colors.background {
                focus_w
            } else {
                border_w
            };
            let rr = to_rounded_rect(rect, radius);
            // SAFETY: called between BeginDraw and EndDraw.
            unsafe {
                if active {
                    set_brush(colors.hover);
                    target.FillRoundedRectangle(&rr, &brush);
                }
                set_brush(colors.border);
                target.DrawRoundedRectangle(&rr, &brush, outline, None);
            }
            match turn {
                None => draw_text(rect, text_layout, colors.text),
                Some(turn) => draw_turned(&turn, text_layout, colors.text),
            }
            if focus.button() == Some(target_id) {
                // Outside the button, with a gap, so that it stays apart
                // from the outline that hover thickens in high contrast.
                let by = layout.border_px * 2 + layout.focus_px;
                let ring = to_d2d_stroke_rect(rect.inset(-by), focus_w);
                // SAFETY: called between BeginDraw and EndDraw.
                unsafe {
                    set_brush(colors.text);
                    target.DrawRectangle(&ring, &brush, focus_w, None);
                }
            }
        };

        let bg = color(colors.background);
        let outer = to_d2d_stroke_rect(
            ClientRect::new(0, 0, layout.size.width, layout.size.height),
            border_w,
        );
        let months = 0..columns;
        let footer_div = layout.footer_divider_y.map(|y| D2D_RECT_F {
            left: layout.header_title.left as f32,
            top: y as f32,
            right: layout.next_button.right as f32,
            bottom: (y + layout.border_px) as f32,
        });

        // SAFETY: bracketed BeginDraw/EndDraw on the owning UI thread.
        unsafe {
            target.BeginDraw();
            target.Clear(Some(&bg));

            // Window border and structural dividers.
            set_brush(colors.border);
            target.DrawRectangle(&outer, &brush, border_w, None);
            for divider in &dividers {
                target.FillRectangle(&to_d2d_rect(*divider), &brush);
            }
            if let Some(footer_div) = &footer_div {
                target.FillRectangle(footer_div, &brush);
            }

            // Header: month/year title + previous/next month buttons. Clipped, so
            // that a theme's font cannot take a failed copy's lines out of it.
            set_brush(colors.text);
            for (month, title_layout) in title_layouts.iter().enumerate() {
                let rect = layout.in_month(month, layout.header_title);
                target.DrawTextLayout(
                    windows_numerics::Vector2 {
                        x: rect.left as f32,
                        y: rect.top as f32,
                    },
                    title_layout,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
            let [prev_turn, next_turn] = turned.map_or([None, None], |turns| turns.map(Some));
            draw_button(
                layout.prev_button,
                HitTarget::PrevMonth,
                &prev_layout,
                prev_turn,
            );
            draw_button(
                layout.next_button,
                HitTarget::NextMonth,
                &next_layout,
                next_turn,
            );

            // Column headers: Wk | Mo Tu We Th Fr Sa Su.
            for month in months.clone() {
                if let Some((rect, text_layout)) = &wk_header {
                    let rect = layout.in_month(month, *rect);
                    draw_text(rect, text_layout, colors.week_numbers);
                }
                for (rect, text_layout) in &weekday_layouts {
                    let rect = layout.in_month(month, *rect);
                    draw_text(rect, text_layout, colors.muted_text);
                }
            }

            // The continuous view's strip: the selected day's month stands out
            // by its outline and weight.
            for (current, rect, text_layout) in &spans {
                let rr = to_rounded_rect(*rect, radius.min(rect.width() as f32 / 4.0));
                if colors.hover != colors.background {
                    set_brush(colors.hover);
                    target.FillRoundedRectangle(&rr, &brush);
                }
                // High contrast has no color to fill with: outlines alone.
                if *current || colors.hover == colors.background {
                    set_brush(colors.border);
                    let width = if *current && colors.hover == colors.background {
                        focus_w
                    } else {
                        border_w
                    };
                    target.DrawRoundedRectangle(&rr, &brush, width, None);
                }
                let color = if *current {
                    colors.text
                } else {
                    colors.muted_text
                };
                draw_turned(&turned_upwards(*rect), text_layout, color);
            }
            for step in &steps {
                set_brush(colors.muted_text);
                target.FillRectangle(&to_d2d_rect(*step), &brush);
            }
            // The stacked view's headings, each with a line after its name.
            for (current, rect, line, text_layout) in &headings {
                let color = if *current {
                    colors.text
                } else {
                    colors.muted_text
                };
                draw_text(*rect, text_layout, color);
                let right = layout.next_button.right;
                if *line < right {
                    set_brush(colors.border);
                    let top = rect.top + rect.height() / 2;
                    let rule = ClientRect::new(*line, top, right - *line, layout.border_px);
                    target.FillRectangle(&to_d2d_rect(rule), &brush);
                }
            }

            // ISO week numbers.
            for (rect, text_layout) in &week_layouts {
                draw_text(*rect, text_layout, colors.week_numbers);
            }

            // Day grid: today and selected are distinguished by shape, weight
            // and marker bar in addition to color.
            for (cell, day, rect, text_layout) in &day_layouts {
                let is_today = day.date == state.today();
                let chosen = day.date == state.selected();
                // Among another month's days it is only outlined, as today is:
                // a fill would look as if it were of the month that is shown.
                let is_selected = chosen && !state.is_dimmed(day);
                let is_hovered = day.in_range && (hover == Some(*cell) || pressed == Some(*cell));

                let today_bar = |r: ClientRect, rgb: Rgb| {
                    let bar_w = (r.width() * 36 / 100).max(layout.focus_px * 3);
                    let bar_h = layout.focus_px;
                    let bar_left = r.left + (r.width() - bar_w) / 2;
                    let bar_top = r.bottom - bar_h - layout.today_bar_gap_px;
                    let bar = D2D_RECT_F {
                        left: bar_left as f32,
                        top: bar_top as f32,
                        right: (bar_left + bar_w) as f32,
                        bottom: (bar_top + bar_h) as f32,
                    };
                    set_brush(rgb);
                    target.FillRectangle(&bar, &brush);
                };

                // The grid's focused day is the selected one: a thick frame at the
                // cell's edge, with the selection's fill pulled in to leave a gap.
                let has_focus = focus == Focus::Grid
                    && day.date == state.cursor()
                    && state.shows(day)
                    && (is_selected || keys);
                let focused_fill = rect.inset(layout.focus_px + layout.border_px * 2);

                match (is_today, is_selected) {
                    (true, true) => {
                        // Outer ring + inset solid fill + bold text + underline marker.
                        let outer_rr = to_rounded_rect(rect.inset(layout.border_px), radius);
                        let inner_rect = if has_focus {
                            focused_fill
                        } else {
                            rect.inset(layout.border_px + layout.focus_px)
                        };
                        let inner_rr = to_rounded_rect(inner_rect, (radius - 1.0).max(0.0));
                        // The focus frame takes the place of today's ring; bold
                        // text and the bar still mark today.
                        if !has_focus {
                            set_brush(colors.today);
                            target.DrawRoundedRectangle(&outer_rr, &brush, focus_w, None);
                        }
                        set_brush(colors.selected);
                        target.FillRoundedRectangle(&inner_rr, &brush);
                        draw_text(*rect, text_layout, colors.selected_text);
                        today_bar(inner_rect, colors.selected_text);
                    }
                    (false, true) => {
                        // Solid fill + crisp outer frame for non-color distinction.
                        let frame_rr = to_rounded_rect(rect.inset(layout.border_px), radius);
                        let fill = if has_focus {
                            focused_fill
                        } else {
                            rect.inset(layout.border_px * 2)
                        };
                        set_brush(colors.selected);
                        target.FillRoundedRectangle(&to_rounded_rect(fill, radius), &brush);
                        if !has_focus {
                            set_brush(colors.text);
                            target.DrawRoundedRectangle(&frame_rr, &brush, border_w, None);
                        }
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
                            if colors.hover == colors.background {
                                set_brush(colors.border);
                                target.DrawRoundedRectangle(&rr, &brush, border_w, None);
                            }
                        }
                        if chosen {
                            let rr = to_rounded_rect(rect.inset(layout.border_px), radius);
                            set_brush(colors.muted_text);
                            target.DrawRoundedRectangle(&rr, &brush, border_w, None);
                        }
                        let fg = if state.is_dimmed(day) {
                            colors.muted_text
                        } else {
                            colors.text
                        };
                        draw_text(*rect, text_layout, fg);
                    }
                }
                if has_focus {
                    set_brush(colors.text);
                    target.DrawRectangle(
                        &to_d2d_stroke_rect(*rect, focus_w),
                        &brush,
                        focus_w,
                        None,
                    );
                }
            }

            // Footer: Today button.
            if let Some((rect, text_layout)) = &today_button {
                draw_button(*rect, HitTarget::Today, text_layout, None);
            }

            // The selected day. Clipped, so that no text can leave its box.
            if let Some((rect, text_layout)) = &day_text {
                set_brush(colors.text);
                target.DrawTextLayout(
                    windows_numerics::Vector2 {
                        x: rect.left as f32,
                        y: rect.top as f32,
                    },
                    text_layout,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
            if let Some((rect, text_layout)) = &copy_button {
                draw_button(*rect, HitTarget::Copy, text_layout, None);
            }

            target.EndDraw(None, None)
        }
        .ok()
        .map_err(native("EndDraw"))
    }
}

fn text_width(layout: &IDWriteTextLayout) -> Result<f32, RenderError> {
    let mut metrics = DWRITE_TEXT_METRICS::default();
    // SAFETY: `metrics` is writable.
    unsafe { layout.GetMetrics(&mut metrics) }
        .ok()
        .map_err(native("GetMetrics"))?;
    Ok(metrics.widthIncludingTrailingWhitespace)
}

/// The name of `month` for the part `rect` of the strip, read from the bottom
/// up: in full where that fits, and short, at worst cut, where not.
fn strip_label(
    renderer: &Renderer,
    format: &IDWriteTextFormat,
    names: &Names,
    month: YearMonth,
    rect: ClientRect,
) -> Result<IDWriteTextLayout, RenderError> {
    let (length, width) = (rect.height() as f32, rect.width() as f32);
    let text = fitting(renderer, format, span_labels(names, month), length)?;
    renderer.text_layout(format, &text, length, width)
}

/// `full` where it fits in `length`, else `short`.
fn fitting(
    renderer: &Renderer,
    format: &IDWriteTextFormat,
    [full, short]: [String; 2],
    length: f32,
) -> Result<String, RenderError> {
    // Measured in a box with room to spare, where nothing is cut.
    let measured = renderer.text_layout(format, &full, MEASURE_LENGTH, MEASURE_LENGTH)?;
    Ok(if text_width(&measured)? <= length {
        full
    } else {
        short
    })
}

/// Turns a layout made as long as `rect` is high, and as high as it is wide, to
/// read upwards in it.
fn turned_upwards(rect: ClientRect) -> windows_numerics::Matrix3x2 {
    windows_numerics::Matrix3x2 {
        m11: 0.0,
        m12: -1.0,
        m21: 1.0,
        m22: 0.0,
        m31: rect.left as f32,
        m32: rect.bottom as f32,
    }
}

/// Turns the arrow of a month button a quarter clockwise, so that the left one
/// points up and the right one down, with what is drawn of it in the middle of
/// `button`.
fn turned_up_or_down(
    layout: &IDWriteTextLayout,
    button: ClientRect,
) -> Result<windows_numerics::Matrix3x2, RenderError> {
    let mut over = DWRITE_OVERHANG_METRICS::default();
    // SAFETY: `over` is writable.
    unsafe { layout.GetOverhangMetrics(&mut over) }
        .ok()
        .map_err(native("GetOverhangMetrics"))?;
    // The overhangs are how far the ink reaches past the box, which is as large
    // as the button.
    let x = (button.width() as f32 + over.right - over.left) / 2.0;
    let y = (button.height() as f32 + over.bottom - over.top) / 2.0;
    Ok(windows_numerics::Matrix3x2 {
        m11: 0.0,
        m12: 1.0,
        m21: -1.0,
        m22: 0.0,
        m31: (button.left + button.right) as f32 / 2.0 + y,
        m32: (button.top + button.bottom) as f32 / 2.0 - x,
    })
}

/// The line above and before the first of a month: along the top of its cell and
/// of the cells after it, and, where it does not start a week, down its left
/// side and along the bottom of the cells before it.
fn month_step(first: ClientRect, left: i32, right: i32, width: i32) -> Vec<ClientRect> {
    let top = ClientRect::new(first.left, first.top, right - first.left, width);
    if first.left == left {
        return vec![top];
    }
    vec![
        top,
        ClientRect::new(first.left, first.top, width, first.height() + width),
        ClientRect::new(left, first.bottom, first.left - left, width),
    ]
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

struct OwnedHwnd {
    hwnd: HWND,
    /// The window that had the focus before the pop-up opened.
    previous: HWND,
}
impl OwnedHwnd {
    /// Give the focus back, but only while the pop-up still has it: after a
    /// click elsewhere it stays where the user put it.
    fn return_focus(&self) {
        // SAFETY: plain window queries; a window that is gone is not activated.
        unsafe {
            if GetForegroundWindow() == self.hwnd
                && !self.previous.is_null()
                && IsWindow(Some(self.previous)).as_bool()
                && IsWindowVisible(self.previous).as_bool()
            {
                let _ = SetForegroundWindow(self.previous);
            }
        }
    }
}
impl Drop for OwnedHwnd {
    fn drop(&mut self) {
        retract();
        self.return_focus();
        reset_callback_state();
        // SAFETY: window was created and is owned by this UI thread.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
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

/// Where the calendar goes without a clock to put it beside: a clock-sized slot at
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
    format: CompiledFormat,
    day: DayLine,
    style: CalendarStyle,
    layout: CalendarLayout,
    /// What it was opened beside.
    anchor: PhysicalRect,
    bounds: PhysicalRect,
    hover: Option<HitTarget>,
    pressed: Option<HitTarget>,
    focus: Focus,
    /// The last input was a key.
    keys: bool,
    /// Where the pointer is, while it is over the window.
    pointer: Option<(i32, i32)>,
    wheel: MonthWheel,
    focused: bool,
    /// Whether the window has the keyboard now.
    active: bool,
    dismiss_on_focus_loss: bool,
    open: bool,
    /// Since when what is on screen is out of date.
    outdated: Option<Instant>,
}
impl CalendarPopup {
    /// Create, place, paint and show the pop-up beside `anchor`.
    pub fn open(
        renderer: &Renderer,
        anchor: PhysicalRect,
        today: Date,
        style: CalendarStyle,
        options: CalendarOptions,
        format: &CompiledFormat,
    ) -> Result<Self, RenderError> {
        Self::open_with_dismiss(renderer, anchor, today, style, options, format, true)
    }

    /// Create, place, paint and show the pop-up beside `anchor`, optionally
    /// keeping it open on focus loss (for screenshots and automated harnesses).
    pub fn open_with_dismiss(
        renderer: &Renderer,
        anchor: PhysicalRect,
        today: Date,
        style: CalendarStyle,
        options: CalendarOptions,
        format: &CompiledFormat,
        dismiss_on_focus_loss: bool,
    ) -> Result<Self, RenderError> {
        reset_callback_state();
        // SAFETY: plain query, before our own window exists.
        let previous = unsafe { GetForegroundWindow() };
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
        SNAPSHOT.set(None);
        let window = OwnedHwnd { hwnd, previous };

        let query_dpi = |h: HWND| {
            // SAFETY: valid window owned by this thread.
            let d = unsafe { GetDpiForWindow(h) };
            if d == 0 { BASE_DPI } else { d }
        };
        let mut dpi = query_dpi(window.hwnd);
        // In a smaller spacing than the chosen one where that does not fit.
        let layout_for = |dpi| {
            CalendarLayout::fitting(dpi, options, anchor, work_area)
                .with_corners(style.corner_radius)
        };
        let mut layout = layout_for(dpi);
        let mut bounds = place_popup(
            anchor,
            work_area,
            layout.size,
            scale_dip(POPUP_GAP_DIP, dpi),
        );
        // SAFETY: sizes and positions our own hidden window.
        unsafe {
            SetWindowPos(
                window.hwnd,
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
        let final_dpi = query_dpi(window.hwnd);
        if final_dpi != dpi {
            dpi = final_dpi;
            layout = layout_for(dpi);
            bounds = place_popup(
                anchor,
                work_area,
                layout.size,
                scale_dip(POPUP_GAP_DIP, dpi),
            );
            // SAFETY: re-sizes our own hidden window at its target monitor DPI.
            unsafe {
                SetWindowPos(
                    window.hwnd,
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
                window.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                std::ptr::from_ref(&preference).cast(),
                std::mem::size_of_val(&preference) as u32,
            )
        };

        let mut state = CalendarState::new(today);
        state.set_view(layout.options.view);
        let day = DayLine::new(format, state.selected());
        let mut surface = CalendarSurface::new(window.hwnd);
        // Paint the first frame before exposing the window to avoid a blank flash.
        let input = InputState::default();
        surface.paint(renderer, &state, &day, &style, &layout, input)?;

        // Placing the hidden window may itself report a DPI change.
        let _ = drain_events();

        // Ready before the window can be asked about.
        let mut snapshot = Snapshot {
            state,
            day: day.clone(),
            focus: input.focus,
            active: false,
            origin: (bounds.left(), bounds.top()),
            layout,
        };
        publish(window.hwnd, snapshot.clone(), &[]);

        // SAFETY: shows and attempts to focus our own popup on the UI thread.
        unsafe {
            let _ = ShowWindow(window.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(window.hwnd);
            let _ = SetFocus(Some(window.hwnd));
        }
        // Drop what showing it queued, such as a WM_PAINT. Focus that was refused or
        // lost again this soon does not close it: a click has to show this calendar,
        // so it stays open without the keyboard, and a click on it activates it.
        let open = !drain_events()
            .iter()
            .any(|event| matches!(event, PopupEvent::CloseRequested));
        // SAFETY: plain query.
        let focused = unsafe { GetForegroundWindow() } == window.hwnd;
        // Draw twice more now that the window is visible. The frame from while it was
        // hidden is not shown. The first of these normally is, at once. It can be lost
        // when another window appears at that moment, and EndDraw still succeeds: the
        // pop-up would stay invisible until something else redraws it. The second, after
        // a compositor pass, always arrives, but on its own takes three times as long.
        if open {
            surface.mark_dirty();
            surface.paint(renderer, &state, &day, &style, &layout, input)?;
            // SAFETY: takes no arguments. On failure there is nothing to wait for.
            let _ = unsafe { DwmFlush() };
            surface.mark_dirty();
            surface.paint(renderer, &state, &day, &style, &layout, input)?;
        }

        snapshot.active = focused && open;
        let active = snapshot.active;
        publish(window.hwnd, snapshot, &[]);

        Ok(Self {
            surface,
            window,
            _class: class,
            state,
            format: format.clone(),
            day,
            style,
            layout,
            anchor,
            bounds,
            hover: None,
            pressed: None,
            focus: input.focus,
            keys: input.keys,
            pointer: None,
            wheel: MonthWheel::default(),
            focused,
            active,
            dismiss_on_focus_loss,
            open,
            outdated: None,
        })
    }

    /// Move "today" (midnight, clock change), recolor (theme change), or take
    /// the changed layout or clock format, and redraw. A selection still on the
    /// old today follows it.
    pub fn update(
        &mut self,
        renderer: &Renderer,
        today: Date,
        style: CalendarStyle,
        options: CalendarOptions,
        format: &CompiledFormat,
    ) -> Result<(), RenderError> {
        self.state.follow_today(today);
        let work_area = monitor_work_area(self.anchor)?;
        let layout = CalendarLayout::fitting(self.layout.dpi, options, self.anchor, work_area)
            .with_corners(style.corner_radius);
        if layout.options != self.layout.options {
            // What was under the pointer has moved, and the focused part may be gone.
            self.hover = None;
            self.pressed = None;
            self.focus = self.focus.within(options);
        }
        if layout.size != self.layout.size {
            self.place(layout.size, work_area)?;
        }
        // In another view, the current month stays that, side by side in the
        // middle. Otherwise the months stay where they are.
        self.state.set_view(layout.options.view);
        self.layout = layout;
        self.style = style;
        self.format = format.clone();
        self.day.reformat(&self.format);
        self.day.follow(&self.format, self.state.selected());
        self.publish(&[]);
        self.repaint(renderer)
    }

    /// Size the open window anew, still beside its anchor and in the work area.
    fn place(&mut self, size: PixelSize, work_area: PhysicalRect) -> Result<(), RenderError> {
        let bounds = place_popup(
            self.anchor,
            work_area,
            size,
            scale_dip(POPUP_GAP_DIP, self.layout.dpi),
        );
        // SAFETY: moves and sizes our own window on its UI thread.
        unsafe {
            SetWindowPos(
                self.window.hwnd,
                None,
                bounds.left(),
                bounds.top(),
                bounds.width(),
                bounds.height(),
                (SWP_NOACTIVATE | SWP_NOZORDER) as u32,
            )
        }
        .ok()
        .map_err(native("SetWindowPos"))?;
        self.bounds = bounds;
        Ok(())
    }

    fn publish(&self, invoked: &[Action]) {
        publish(
            self.window.hwnd,
            Snapshot {
                state: self.state,
                day: self.day.clone(),
                focus: self.focus,
                active: self.active,
                origin: (self.bounds.left(), self.bounds.top()),
                layout: self.layout,
            },
            invoked,
        );
    }

    fn repaint(&mut self, renderer: &Renderer) -> Result<(), RenderError> {
        self.outdated = None;
        self.surface.paint(
            renderer,
            &self.state,
            &self.day,
            &self.style,
            &self.layout,
            InputState {
                hover: self.hover,
                pressed: self.pressed,
                focus: self.focus,
                keys: self.keys,
            },
        )?;
        Ok(())
    }

    pub fn state(&self) -> &CalendarState {
        &self.state
    }

    /// Copy the selected day, which the events before this one may have moved.
    fn copy_day(&mut self) {
        self.day.follow(&self.format, self.state.selected());
        self.day.copy(&mut WindowsClipboard::new(self.window.hwnd));
    }

    pub fn bounds(&self) -> PhysicalRect {
        self.bounds
    }

    pub fn dpi(&self) -> u32 {
        self.layout.dpi
    }

    /// Whether the pop-up had the keyboard once it was open. Windows can refuse it.
    pub fn focused(&self) -> bool {
        self.focused
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Drain queued window events, update state and draw or ask for a frame as
    /// needed. Returns why the pop-up closed, or `None` while it stays open.
    pub fn service(&mut self, renderer: &Renderer) -> Result<Option<CloseCause>, RenderError> {
        if !self.open {
            return Ok(Some(CloseCause::Requested));
        }
        let mut need_paint = false;
        let mut asked = false;
        let mut closed = None;
        let mut invoked = Vec::new();
        let copies = self.day.attempts();
        let before = self.state;
        for event in drain_events() {
            match event {
                PopupEvent::Paint => {
                    self.surface.mark_dirty();
                    asked = true;
                }
                PopupEvent::MouseMove { x, y } => {
                    self.pointer = Some((x, y));
                    let next = self.layout.target_at(&self.state, x, y);
                    if next != self.hover {
                        self.hover = next;
                        need_paint = true;
                    }
                }
                PopupEvent::MouseLeave => {
                    self.pointer = None;
                    if self.hover.take().is_some() {
                        need_paint = true;
                    }
                }
                PopupEvent::MouseDown { x, y } => {
                    need_paint |= std::mem::take(&mut self.keys);
                    let target = self.layout.target_at(&self.state, x, y);
                    if target != self.pressed {
                        self.pressed = target;
                        need_paint = true;
                    }
                    if let Some(focus) = target.map(Focus::of)
                        && focus != self.focus
                    {
                        self.focus = focus;
                        need_paint = true;
                    }
                }
                PopupEvent::MouseUp { x, y } => {
                    let released = self.layout.target_at(&self.state, x, y);
                    let was_pressed = self.pressed.take();
                    if was_pressed.is_some() {
                        need_paint = true;
                    }
                    if let (Some(down), Some(up)) = (was_pressed, released)
                        && down == up
                    {
                        match handle_click(&mut self.state, up) {
                            PopupOutcome::Copy => self.copy_day(),
                            PopupOutcome::Repaint => need_paint = true,
                            PopupOutcome::Close | PopupOutcome::Ignored => {}
                        }
                    }
                }
                PopupEvent::CancelPress => {
                    if self.pressed.take().is_some() {
                        need_paint = true;
                    }
                }
                PopupEvent::KeyDown { key, shift_or_ctrl } => {
                    need_paint |= !std::mem::replace(&mut self.keys, true);
                    let options = self.layout.options;
                    match handle_key(
                        &mut self.state,
                        &mut self.focus,
                        key,
                        shift_or_ctrl,
                        options,
                    ) {
                        PopupOutcome::Close => closed = Some(CloseCause::Requested),
                        PopupOutcome::Repaint => need_paint = true,
                        PopupOutcome::Copy => self.copy_day(),
                        PopupOutcome::Ignored => {}
                    }
                }
                PopupEvent::Wheel { delta, at } => {
                    need_paint |= std::mem::take(&mut self.keys);
                    let months = self.wheel.turn(delta, at);
                    if handle_wheel(&mut self.state, months) == PopupOutcome::Repaint {
                        // A button held down is no longer on the day it was.
                        self.pressed = None;
                        need_paint = true;
                    }
                }
                PopupEvent::Automation(action) => {
                    let options = self.layout.options;
                    match action.apply(&mut self.state, &mut self.focus, options) {
                        PopupOutcome::Repaint => need_paint = true,
                        PopupOutcome::Copy => self.copy_day(),
                        PopupOutcome::Close | PopupOutcome::Ignored => {}
                    }
                    if matches!(action, Action::Invoke(_)) {
                        invoked.push(action);
                    }
                }
                PopupEvent::FocusGained => self.active = true,
                PopupEvent::Deactivated | PopupEvent::FocusLost => {
                    self.active = false;
                    if self.dismiss_on_focus_loss {
                        closed = Some(CloseCause::FocusLost);
                    }
                }
                PopupEvent::CloseRequested => closed = Some(CloseCause::Requested),
            }
            if closed.is_some() {
                self.open = false;
                return Ok(closed);
            }
        }
        // A copy repaints: its result is part of what is shown.
        need_paint |= copies != self.day.attempts();
        // Stacked, another month moves the cells under a pointer that rests.
        if self.layout.options.view == CalendarView::Stacked && before != self.state {
            self.hover = self
                .pointer
                .and_then(|(x, y)| self.layout.target_at(&self.state, x, y));
        }
        self.day.follow(&self.format, self.state.selected());
        self.publish(&invoked);
        let overdue = self
            .outdated
            .is_some_and(|since| since.elapsed() >= LONGEST_WAIT);
        if asked || overdue {
            self.repaint(renderer)?;
        } else if need_paint {
            // Windows asks for a frame once no input is waiting, and once for any
            // number of changes: slow drawing does not fall behind the input.
            self.outdated.get_or_insert_with(Instant::now);
            // SAFETY: invalidates our own window on its UI thread.
            let _ = unsafe { InvalidateRect(Some(self.window.hwnd), None, false) };
        }
        Ok(None)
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
            let _ = SetTimer(Some(self.window.hwnd), CYCLE_TIMER_ID, ms, None);
        }
        let result = self.run_until_closed(renderer);
        // SAFETY: cancels the timer on our own window before returning.
        unsafe {
            let _ = KillTimer(Some(self.window.hwnd), CYCLE_TIMER_ID);
        }
        result
    }

    /// Run a blocking Win32 message loop until the pop-up closes (Escape, loss
    /// of focus, DPI change, or window close). Creates no timers.
    pub fn run_until_closed(&mut self, renderer: &Renderer) -> Result<(), RenderError> {
        self.run_loop(renderer)
    }

    /// As [`Self::run_until_closed`], but return after `duration` and leave the
    /// pop-up open. Used by harnesses that change an open pop-up.
    pub fn serve_for(
        &mut self,
        renderer: &Renderer,
        duration: std::time::Duration,
    ) -> Result<(), RenderError> {
        let ms = duration.as_millis().clamp(1, u128::from(u32::MAX)) as u32;
        // SAFETY: arms a wakeup timer on our own window and kills it below.
        unsafe {
            let _ = SetTimer(Some(self.window.hwnd), SERVE_TIMER_ID, ms, None);
        }
        let result = self.run_loop(renderer);
        // SAFETY: cancels the timer on our own window before returning.
        unsafe {
            let _ = KillTimer(Some(self.window.hwnd), SERVE_TIMER_ID);
        }
        result
    }

    fn run_loop(&mut self, renderer: &Renderer) -> Result<(), RenderError> {
        let mut msg = MSG::default();
        while self.open {
            // SAFETY: standard UI-thread message loop.
            let status = unsafe { GetMessageW(&mut msg, None, 0, 0).0 };
            if status <= 0 {
                self.open = false;
                break;
            }
            if msg.message == WM_TIMER as u32
                && msg.hwnd == self.window.hwnd
                && msg.wParam == SERVE_TIMER_ID
            {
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
            if self.service(renderer)?.is_some() {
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
        VK_TAB => Some(Key::Tab),
        VK_RETURN => Some(Key::Enter),
        VK_SPACE => Some(Key::Space),
        code if code == i32::from(b'T') => Some(Key::Today),
        code if code == i32::from(b'C') => Some(Key::Copy),
        _ => None,
    }
}

fn wake(hwnd: HWND) {
    // SAFETY: posting to our own window; a failure only delays handling until the
    // next message.
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_POPUP_WAKE, 0, 0);
    }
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
            WM_GETOBJECT if is_root_object(lp) => match accessible(hwnd) {
                Some(accessible) => return_object(accessible.root(), hwnd, wp, lp),
                None => DefWindowProcW(hwnd, message, wp, lp),
            },
            _ if message == WM_POPUP_AUTOMATION => {
                if let Some(action) = Action::decode(wp, lp) {
                    push_event(PopupEvent::Automation(action));
                }
                0
            }
            WM_SETFOCUS => {
                push_event(PopupEvent::FocusGained);
                wake(hwnd);
                DefWindowProcW(hwnd, message, wp, lp)
            }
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
            // Sent to the window with the keyboard or under the pointer, which
            // may give screen coordinates; only the turn is used.
            WM_MOUSEWHEEL => {
                let delta = i32::from((wp >> 16) as u16 as i16);
                push_event(PopupEvent::Wheel {
                    delta,
                    at: Instant::now(),
                });
                wake(hwnd);
                0
            }
            WM_KEYDOWN => {
                let shift = GetKeyState(VK_SHIFT) < 0;
                let ctrl = GetKeyState(VK_CONTROL) < 0;
                // C copies only as Ctrl+C: not with Shift or AltGr, and once
                // however long it is held.
                let copies = ctrl && !shift && GetKeyState(VK_MENU) >= 0 && lp & (1 << 30) == 0;
                if let Some(key) = translate_vk(wp).filter(|key| *key != Key::Copy || copies) {
                    let key = if key == Key::Tab && shift {
                        Key::BackTab
                    } else {
                        key
                    };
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
                    wake(hwnd);
                }
                DefWindowProcW(hwnd, message, wp, lp)
            }
            WM_KILLFOCUS => {
                push_event(PopupEvent::FocusLost);
                wake(hwnd);
                DefWindowProcW(hwnd, message, wp, lp)
            }
            WM_TIMER if wp == CYCLE_TIMER_ID => {
                push_event(PopupEvent::CloseRequested);
                0
            }
            WM_CLOSE | WM_DPICHANGED => {
                push_event(PopupEvent::CloseRequested);
                wake(hwnd);
                0
            }
            _ => DefWindowProcW(hwnd, message, wp, lp),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    /// Held by a test for as long as it has a pop-up open. An open pop-up owns its
    /// window class, so a process has one at a time, and tests run in parallel.
    fn only_popup() -> MutexGuard<'static, ()> {
        static OPEN: Mutex<()> = Mutex::new(());
        OPEN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Dispatch what is queued for this thread.
    fn pump() {
        let mut message = MSG::default();
        // SAFETY: standard message pump on this thread.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE as u32).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }

    /// The real window: nothing made before it is asked for, a posted Invoke
    /// carried out by `service`, and every element gone once the pop-up closed.
    #[test]
    fn a_client_invoke_reaches_the_open_window_and_nothing_outlives_it() {
        use windows_core::Interface;
        let _only = only_popup();
        let renderer = Renderer::new().unwrap();
        let today = Date::from_calendar_date(2026, time::Month::December, 27).unwrap();
        let mut popup = CalendarPopup::open_with_dismiss(
            &renderer,
            default_anchor().unwrap(),
            today,
            CalendarColors::DARK.into(),
            CalendarOptions::default(),
            &CompiledFormat::parse("%g%V.%u").unwrap(),
            false,
        )
        .unwrap();
        assert!(
            ACCESSIBLE.with(|slot| slot.borrow().is_none()),
            "nothing is made before a client asks"
        );
        let provider = accessible(popup.window.hwnd).unwrap();
        let root: IRawElementProviderFragment = provider.root().cast().unwrap();
        // SAFETY: in-process providers on the window's thread.
        let next = unsafe {
            let title = root.Navigate(NavigateDirection_FirstChild).unwrap();
            let previous = title.Navigate(NavigateDirection_NextSibling).unwrap();
            previous.Navigate(NavigateDirection_NextSibling).unwrap()
        };
        let next: IRawElementProviderSimple = next.cast().unwrap();
        // SAFETY: as above.
        unsafe {
            let invoke: IInvokeProvider = next
                .GetPatternProvider(UIA_InvokePatternId)
                .unwrap()
                .cast()
                .unwrap();
            invoke.Invoke().ok().unwrap();
        }
        assert_eq!(popup.state().cursor(), today, "posted, not yet done");
        pump();
        assert_eq!(popup.service(&renderer).unwrap(), None);
        assert_eq!(
            popup.state().cursor(),
            Date::from_calendar_date(2027, time::Month::January, 27).unwrap()
        );
        assert_eq!(popup.state().selected(), today, "only browsed");
        assert_eq!(popup.focus, Focus::Grid, "Invoke leaves the focus alone");
        drop(popup);
        // SAFETY: as above.
        let after = unsafe { next.GetPropertyValue(UIA_NamePropertyId) };
        assert_eq!(
            after.err().map(|error| error.code().0),
            Some(UIA_E_ELEMENTNOTAVAILABLE as i32)
        );
        assert!(SNAPSHOT.with_borrow(Option::is_none));
    }

    /// Three months draw, and are what a client then finds; the option can be
    /// switched off while the pop-up is open.
    #[test]
    fn three_months_open_and_become_one_when_applied() {
        let _only = only_popup();
        let renderer = Renderer::new().unwrap();
        let today = Date::from_calendar_date(2026, time::Month::December, 27).unwrap();
        let anchor = default_anchor().unwrap();
        let format = CompiledFormat::parse("%g%V.%u").unwrap();
        let options = CalendarOptions {
            spacing: CalendarSpacing::Compact,
            view: CalendarView::SideBySide,
            ..Default::default()
        };
        let style = CalendarStyle::from(CalendarColors::DARK);
        let mut popup = CalendarPopup::open_with_dismiss(
            &renderer,
            anchor,
            today,
            style.clone(),
            options,
            &format,
            false,
        )
        .unwrap();
        // One month where the test display has no room for three.
        let fits = CalendarLayout::fitting(
            popup.dpi(),
            options,
            anchor,
            monitor_work_area(anchor).unwrap(),
        );
        assert_eq!(popup.state().view(), fits.options.view);
        assert_eq!(popup.bounds().width(), fits.size.width);
        popup
            .update(&renderer, today, style, CalendarOptions::default(), &format)
            .unwrap();
        assert_eq!(popup.state().view(), CalendarView::Month);
        assert_eq!(popup.state().selected(), today);
    }

    /// The tall views draw, take the wheel and become each other while open.
    #[test]
    fn the_tall_views_open_and_take_the_wheel() {
        let _only = only_popup();
        let renderer = Renderer::new().unwrap();
        let today = Date::from_calendar_date(2026, time::Month::December, 27).unwrap();
        let anchor = default_anchor().unwrap();
        let format = CompiledFormat::parse("%g%V.%u").unwrap();
        let style = CalendarStyle::from(CalendarColors::DARK);
        let options = |view| CalendarOptions {
            spacing: CalendarSpacing::Compact,
            view,
            ..Default::default()
        };
        let mut popup = CalendarPopup::open_with_dismiss(
            &renderer,
            anchor,
            today,
            style.clone(),
            options(CalendarView::Continuous),
            &format,
            false,
        )
        .unwrap();
        for view in [CalendarView::Continuous, CalendarView::Stacked] {
            popup
                .update(&renderer, today, style.clone(), options(view), &format)
                .unwrap();
            let fits = CalendarLayout::fitting(
                popup.dpi(),
                options(view),
                anchor,
                monitor_work_area(anchor).unwrap(),
            );
            assert_eq!(popup.state().view(), fits.options.view);
            assert_eq!(popup.bounds().height(), fits.size.height);
            // A swipe in two parts, scrolling on: one month. The last view's is over.
            std::thread::sleep(std::time::Duration::from_millis(200));
            let month = popup.state().shown();
            for _ in 0..2 {
                // SAFETY: a message to our own window on its thread.
                unsafe {
                    SendMessageW(
                        popup.window.hwnd,
                        WM_MOUSEWHEEL as u32,
                        ((-60i16 as u16 as usize) << 16) as WPARAM,
                        0,
                    );
                }
            }
            assert_eq!(popup.service(&renderer).unwrap(), None);
            assert_eq!(popup.state().shown(), month.shift_months(1));
            assert_eq!(popup.focus, Focus::Grid);
        }
    }

    /// What the last frame shows.
    fn on_screen(popup: &CalendarPopup) -> &PaintKey {
        popup.surface.painted.as_ref().expect("drawn when opened")
    }

    fn post(popup: &CalendarPopup, message: i32, wp: WPARAM, lp: LPARAM) {
        // SAFETY: a message to our own window.
        unsafe { PostMessageW(Some(popup.window.hwnd), message as u32, wp, lp) }
            .ok()
            .unwrap();
    }

    /// Queued input is all taken before the frame that shows it, and that frame
    /// always comes. While input keeps coming there is one now and then.
    #[test]
    fn queued_input_shares_a_frame_and_the_last_state_is_drawn() {
        let _only = only_popup();
        let renderer = Renderer::new().unwrap();
        let today = Date::from_calendar_date(2026, time::Month::December, 27).unwrap();
        let mut popup = CalendarPopup::open_with_dismiss(
            &renderer,
            default_anchor().unwrap(),
            today,
            CalendarColors::DARK.into(),
            CalendarOptions::default(),
            &CompiledFormat::parse("%g%V.%u").unwrap(),
            false,
        )
        .unwrap();
        let notch = (-120i16 as u16 as usize) << 16;
        let quiet = std::time::Duration::from_millis(50);
        popup.serve_for(&renderer, quiet).unwrap();
        let first = popup.state().shown();

        for _ in 0..12 {
            post(&popup, WM_MOUSEWHEEL, notch as WPARAM, 0);
        }
        post(&popup, WM_KEYDOWN, VK_RIGHT as WPARAM, 0);
        let rect = popup.layout.day_rect(&popup.state, 0, 2, 2);
        let over = (rect.left + 1) as LPARAM | ((rect.top + 1) as LPARAM) << 16;
        post(&popup, WM_MOUSEMOVE, 0, over);
        popup.serve_for(&renderer, quiet).unwrap();
        assert_eq!(popup.state().shown(), first.shift_months(12));
        assert_eq!(on_screen(&popup).state, *popup.state());
        assert_eq!(on_screen(&popup).hover, popup.hover);
        assert_eq!(on_screen(&popup).focus, popup.focus);
        assert!(on_screen(&popup).keys && popup.outdated.is_none());

        // Taken while more is waiting: not drawn yet, but known to a client.
        let shown = *popup.state();
        let turn = |popup: &CalendarPopup| {
            // SAFETY: a message to our own window on its thread.
            unsafe {
                SendMessageW(popup.window.hwnd, WM_MOUSEWHEEL as u32, notch as WPARAM, 0);
            }
        };
        turn(&popup);
        popup.service(&renderer).unwrap();
        assert_eq!(on_screen(&popup).state, shown);
        assert_eq!(
            SNAPSHOT.with_borrow(|known| known.as_ref().unwrap().state),
            *popup.state()
        );
        // Windows has still not asked after the longest wait.
        popup.outdated = Instant::now().checked_sub(LONGEST_WAIT);
        turn(&popup);
        popup.service(&renderer).unwrap();
        assert_eq!(popup.state().shown(), first.shift_months(14));
        assert_eq!(on_screen(&popup).state, *popup.state());

        // Other colors are drawn at once, with what was still to be drawn.
        turn(&popup);
        popup.service(&renderer).unwrap();
        let (options, format) = (popup.layout.options, popup.format.clone());
        popup
            .update(
                &renderer,
                today,
                CalendarColors::LIGHT.into(),
                options,
                &format,
            )
            .unwrap();
        assert_eq!(on_screen(&popup).state, *popup.state());
        assert_eq!(on_screen(&popup).colors, CalendarColors::LIGHT);

        // Closing does not wait for a frame.
        turn(&popup);
        post(&popup, WM_CLOSE, 0, 0);
        popup.run_until_closed(&renderer).unwrap();
        assert!(!popup.is_open());
    }

    /// Every part of the strip holds its month's name, in the sizes a strip can
    /// have, and every heading its own.
    #[test]
    fn month_names_of_the_tall_views_stay_in_their_places() {
        let renderer = Renderer::new().unwrap();
        for (dpi, spacing) in scales() {
            for view in [CalendarView::Continuous, CalendarView::Stacked] {
                let options = CalendarOptions {
                    spacing,
                    view,
                    ..Default::default()
                };
                let layout = CalendarLayout::new(dpi, options);
                let formats = CalendarFormats::create(&renderer, dpi, spacing, None, view).unwrap();
                let labels = formats.labels.as_ref().unwrap();
                for number in 1..=12 {
                    let month = YearMonth::new(9998, time::Month::try_from(number).unwrap());
                    let month = month.unwrap();
                    for format in [&labels.current, &labels.other, &labels.small] {
                        if view == CalendarView::Continuous {
                            // The shortest part is two rows less its insets.
                            for rows in 2..=6 {
                                let rect = layout.span_rect(0, rows).unwrap();
                                let rect = ClientRect {
                                    bottom: rect.bottom - 4 * layout.border_px,
                                    ..rect
                                };
                                let text =
                                    strip_label(&renderer, format, &Names::default(), month, rect)
                                        .unwrap();
                                let mut metrics = DWRITE_TEXT_METRICS::default();
                                // SAFETY: `metrics` is writable.
                                unsafe { text.GetMetrics(&mut metrics) }.ok().unwrap();
                                assert!(
                                    metrics.widthIncludingTrailingWhitespace
                                        <= rect.height() as f32
                                        && metrics.height <= rect.width() as f32,
                                    "dpi={dpi} {spacing:?} {month:?} {rows}"
                                );
                                // Nothing is cut in the usual font.
                                let [_, short] = span_labels(&Names::default(), month);
                                let whole = renderer
                                    .text_layout(format, &short, MEASURE_LENGTH, 100.0)
                                    .unwrap();
                                assert!(
                                    text_width(&whole).unwrap() <= rect.height() as f32,
                                    "dpi={dpi} {spacing:?} {short} in {rows} rows"
                                );
                            }
                        } else {
                            let title = header_title(&Names::default(), month);
                            let text = renderer
                                .text_layout(format, &title, MEASURE_LENGTH, 100.0)
                                .unwrap();
                            let mut metrics = DWRITE_TEXT_METRICS::default();
                            // SAFETY: `metrics` is writable.
                            unsafe { text.GetMetrics(&mut metrics) }.ok().unwrap();
                            let room = layout.next_button.right - layout.header_title.left;
                            assert!(
                                metrics.widthIncludingTrailingWhitespace < room as f32
                                    && metrics.height <= layout.heading_height as f32,
                                "dpi={dpi} {spacing:?} {title}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// 100%, 125%, 150% and 200%, in every spacing.
    fn scales() -> impl Iterator<Item = (u32, CalendarSpacing)> {
        [96, 120, 144, 192]
            .into_iter()
            .flat_map(|dpi| CalendarSpacing::ALL.map(|spacing| (dpi, spacing)))
    }

    /// Lines too wide for the box are cut to it, with the ellipsis.
    #[test]
    fn a_long_day_stays_inside_its_box() {
        let renderer = Renderer::new().unwrap();
        for ((dpi, spacing), hide_week_numbers) in
            scales().flat_map(|scale| [false, true].map(|hide| (scale, hide)))
        {
            let options = CalendarOptions {
                spacing,
                hide_week_numbers,
                ..Default::default()
            };
            let rect = CalendarLayout::new(dpi, options).day_text.unwrap();
            let formats =
                CalendarFormats::create(&renderer, dpi, spacing, None, CalendarView::Month)
                    .unwrap();
            let long = "Wednesday ".repeat(40);
            for text in [long.clone(), format!("{long}\n{long} \u{2026}")] {
                let layout = renderer
                    .text_layout(
                        &formats.value,
                        &text,
                        rect.width() as f32,
                        rect.height() as f32,
                    )
                    .unwrap();
                let mut metrics = DWRITE_TEXT_METRICS::default();
                // SAFETY: `metrics` is writable.
                unsafe { layout.GetMetrics(&mut metrics) }.ok().unwrap();
                assert!(
                    metrics.widthIncludingTrailingWhitespace <= rect.width() as f32
                        && metrics.height <= rect.height() as f32,
                    "dpi={dpi} {spacing:?}: {}x{} in {}x{}",
                    metrics.widthIncludingTrailingWhitespace,
                    metrics.height,
                    rect.width(),
                    rect.height()
                );
            }
        }
    }

    /// Real DirectWrite measurement of every kind of label against its box.
    #[test]
    fn every_label_fits_its_box_at_every_scale_and_spacing() {
        let renderer = Renderer::new().unwrap();
        for ((dpi, spacing), hide_week_numbers) in
            scales().flat_map(|scale| [false, true].map(|hide| (scale, hide)))
        {
            let options = CalendarOptions {
                spacing,
                hide_week_numbers,
                ..Default::default()
            };
            let layout = CalendarLayout::new(dpi, options);
            let [today_button, copy_button, day_text] =
                [layout.today_button, layout.copy_button, layout.day_text].map(Option::unwrap);
            let formats =
                CalendarFormats::create(&renderer, dpi, spacing, None, CalendarView::Month)
                    .unwrap();
            let mut labels = vec![
                (&formats.button, "\u{2039}", layout.prev_button),
                (&formats.button, "\u{203A}", layout.next_button),
                (&formats.button, "Today", today_button),
                (&formats.button, "Copy", copy_button),
                (&formats.button, "Copied", copy_button),
                (
                    &formats.value,
                    "The clipboard is in use.\nNothing was copied.",
                    day_text,
                ),
                (
                    &formats.value,
                    "Copying failed.\nThe clipboard is unchanged.",
                    day_text,
                ),
                (
                    &formats.value,
                    "Copying failed.\nThe clipboard was cleared.",
                    day_text,
                ),
                (&formats.value, "Wednesday 30 September\n2026", day_text),
                (&formats.day, "30", layout.day_cells[0][0]),
                (&formats.day_bold, "30", layout.day_cells[0][0]),
            ];
            assert_eq!(layout.week_header.is_none(), hide_week_numbers);
            if let (Some(header), Some(cells)) = (layout.week_header, layout.week_cells) {
                labels.push((&formats.caption, "Wk", header));
                labels.push((&formats.caption, "53", cells[0]));
            }
            // Without the selected day, a failed copy is said in the title.
            for message in [
                "The clipboard is in use.\nNothing was copied.",
                "Copying failed.\nThe clipboard is unchanged.",
                "Copying failed.\nThe clipboard was cleared.",
            ] {
                labels.push((&formats.value, message, layout.header_title));
            }
            for name in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
                labels.push((&formats.caption, name, layout.weekday_headers[0]));
            }
            let titles: Vec<String> = (1..=12)
                .map(|month| {
                    let month = time::Month::try_from(month).unwrap();
                    format!("{} 9998", Names::default().month(month, false))
                })
                .collect();
            for title in &titles {
                labels.push((&formats.header, title, layout.header_title));
            }
            for (format, text, rect) in labels {
                let measured = renderer
                    .text_layout(format, text, rect.width() as f32, rect.height() as f32)
                    .unwrap();
                let mut metrics = DWRITE_TEXT_METRICS::default();
                // SAFETY: `metrics` is writable.
                unsafe { measured.GetMetrics(&mut metrics) }.ok().unwrap();
                assert!(
                    metrics.widthIncludingTrailingWhitespace <= rect.width() as f32
                        && metrics.height <= rect.height() as f32,
                    "dpi={dpi} {spacing:?} hidden weeks={hide_week_numbers} {text}: {}x{} in {}x{}",
                    metrics.widthIncludingTrailingWhitespace,
                    metrics.height,
                    rect.width(),
                    rect.height()
                );
            }
        }
    }
}
