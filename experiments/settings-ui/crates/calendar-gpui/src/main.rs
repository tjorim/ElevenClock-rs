//! GPUI (`gpui-kit` 1.1.0) calendar pop-up comparison binary.
//!
//! Uses `clock_core::CalendarState` / `MonthGrid` for dates and
//! `clock_windows::calendar` (`CalendarColors`, `CalendarLayout`, `place_popup`,
//! `handle_key`, `handle_click`) for colors, sizing, placement and navigation.
#![cfg_attr(windows, windows_subsystem = "windows")]

use clock_core::{CalendarState, DAYS_PER_WEEK, PhysicalRect};
use clock_windows::{
    calendar::{
        CalendarColors, CalendarLayout, HitTarget, Key, POPUP_GAP_DIP, PopupOutcome, handle_click,
        handle_key, header_title, place_popup, weekday_header_label,
    },
    render::{BASE_DPI, scale_dip},
    theme::Rgb,
};
use exp_model::popup::{
    CALENDAR_WINDOW_TITLE, CYCLE_OPEN_DURATION, CalendarPopupOptions, PopupTheme,
    accessible_day_name,
};
use gpui_kit::base::StyledExt;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use time::Date;

fn gpui_rgb(c: Rgb) -> Hsla {
    rgb((u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b)).into()
}

fn today_default() -> Date {
    #[cfg(windows)]
    {
        clock_windows::clock_time::local_now().date()
    }
    #[cfg(not(windows))]
    {
        exp_model::now_local().date()
    }
}

fn resolve_placement(
    anchor: Option<PhysicalRect>,
    cx: &App,
) -> (Option<DisplayId>, Bounds<Pixels>) {
    let layout_dip = CalendarLayout::for_dpi(BASE_DPI);
    #[cfg(windows)]
    {
        use clock_windows::{
            bindings::{MONITOR_DEFAULTTONEAREST, MonitorFromRect, RECT},
            calendar::{default_anchor, monitor_work_area},
        };
        let resolved_anchor = anchor.or_else(|| default_anchor().ok());
        if let Some(anchor) = resolved_anchor
            && let Ok(work_area) = monitor_work_area(anchor)
        {
            let rect = RECT {
                left: anchor.left(),
                top: anchor.top(),
                right: anchor.right(),
                bottom: anchor.bottom(),
            };
            // SAFETY: read-only Win32 monitor lookup for the anchor rect.
            let hmonitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST as u32) };
            let target_id = hmonitor as usize as u64;
            let display = cx
                .displays()
                .into_iter()
                .find(|d| u64::from(d.id()) == target_id)
                .or_else(|| cx.primary_display());
            let scale = display
                .as_ref()
                .map(|d| {
                    let logical_w = f32::from(d.visible_bounds().size.width);
                    if logical_w > 0.0 {
                        work_area.width() as f32 / logical_w
                    } else {
                        1.0
                    }
                })
                .filter(|s| s.is_finite() && *s > 0.0)
                .unwrap_or(1.0);
            let dpi = (scale * BASE_DPI as f32).round().max(BASE_DPI as f32) as u32;
            let layout_px = CalendarLayout::for_dpi(dpi);
            let placed = place_popup(
                anchor,
                work_area,
                layout_px.size,
                scale_dip(POPUP_GAP_DIP, dpi),
            );
            let bounds = Bounds {
                origin: point(
                    px(placed.left() as f32 / scale),
                    px(placed.top() as f32 / scale),
                ),
                size: size(
                    px(placed.width() as f32 / scale),
                    px(placed.height() as f32 / scale),
                ),
            };
            return (display.map(|d| d.id()), bounds);
        }
    }

    let _ = anchor;
    let display = cx.primary_display();
    let work = display
        .as_ref()
        .map(|d| d.visible_bounds())
        .unwrap_or_else(|| Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(1280.), px(720.)),
        });
    let work_rect = PhysicalRect::new(
        f32::from(work.origin.x).round() as i32,
        f32::from(work.origin.y).round() as i32,
        f32::from(work.size.width).round().max(1.0) as i32,
        f32::from(work.size.height).round().max(1.0) as i32,
    )
    .expect("valid fallback work area");
    let fallback_anchor = anchor.unwrap_or_else(|| {
        PhysicalRect::new(work_rect.right() - 84, work_rect.bottom(), 76, 48)
            .expect("valid fallback anchor")
    });
    let placed = place_popup(
        fallback_anchor,
        work_rect,
        layout_dip.size,
        scale_dip(POPUP_GAP_DIP, BASE_DPI),
    );
    (
        display.map(|d| d.id()),
        Bounds {
            origin: point(px(placed.left() as f32), px(placed.top() as f32)),
            size: size(px(placed.width() as f32), px(placed.height() as f32)),
        },
    )
}

fn popup_window_options(display_id: Option<DisplayId>, bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(CALENDAR_WINDOW_TITLE.into()),
            appears_transparent: true,
            ..Default::default()
        }),
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id,
        ..Default::default()
    }
}

fn translate_key(key: &str) -> Option<Key> {
    match key {
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "pageup" => Some(Key::PageUp),
        "pagedown" => Some(Key::PageDown),
        "home" => Some(Key::Home),
        "end" => Some(Key::End),
        "escape" => Some(Key::Escape),
        "t" | "T" => Some(Key::Today),
        _ => None,
    }
}

fn main() {
    let options = match CalendarPopupOptions::from_env() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    let today = options.today.unwrap_or_else(today_default);
    let colors = match options.theme {
        PopupTheme::Light => CalendarColors::LIGHT,
        PopupTheme::Dark => CalendarColors::DARK,
    };

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        cx.set_quit_mode(QuitMode::Explicit);

        let selected = Rc::new(Cell::new(today));
        let (display_id, bounds) = resolve_placement(options.anchor, cx);

        if options.cycles > 0 {
            let cycles = options.cycles;
            cx.spawn(async move |cx| {
                for _ in 0..=cycles {
                    let selected_cycle = Rc::new(Cell::new(today));
                    let open_task = cx.update(|cx| {
                        gpui_kit::open_window(
                            popup_window_options(display_id, bounds),
                            cx,
                            move |window, cx| {
                                cx.new(|cx| {
                                    CalendarView::new(
                                        today,
                                        colors,
                                        false,
                                        selected_cycle.clone(),
                                        window,
                                        cx,
                                    )
                                })
                            },
                        )
                    });
                    let Ok((handle, _)) = open_task.await else {
                        break;
                    };
                    cx.background_executor().timer(CYCLE_OPEN_DURATION).await;
                    let _ = handle.update(cx, |_, window, _| {
                        window.remove_window();
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                }
                // Stay alive with no window until killed by the measurement script.
            })
            .detach();
            return;
        }

        let dismiss = !options.no_dismiss;
        let options_on_close = options.clone();
        let selected_on_close = selected.clone();
        cx.on_window_closed(move |cx, _| {
            if cx.windows().is_empty() {
                let _ = options_on_close.write_result(selected_on_close.get());
                cx.quit();
            }
        })
        .detach();

        let selected_view = selected.clone();
        gpui_kit::open_window(
            popup_window_options(display_id, bounds),
            cx,
            move |window, cx| {
                cx.new(|cx| CalendarView::new(today, colors, dismiss, selected_view, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

struct CalendarView {
    state: CalendarState,
    colors: CalendarColors,
    layout: CalendarLayout,
    focus_handle: FocusHandle,
    selected_out: Rc<Cell<Date>>,
    dismiss_on_focus_loss: bool,
    was_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl CalendarView {
    fn new(
        today: Date,
        colors: CalendarColors,
        dismiss_on_focus_loss: bool,
        selected_out: Rc<Cell<Date>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = CalendarState::new(today);
        selected_out.set(state.selected());
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let initially_active = window.is_window_active();
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.observe_window_activation(window, |this, window, _cx| {
            if window.is_window_active() {
                this.was_active = true;
            } else if this.dismiss_on_focus_loss && this.was_active {
                this.selected_out.set(this.state.selected());
                window.remove_window();
            }
        }));
        Self {
            state,
            colors,
            layout: CalendarLayout::for_dpi(BASE_DPI),
            focus_handle,
            selected_out,
            dismiss_on_focus_loss,
            was_active: initially_active,
            _subscriptions: subscriptions,
        }
    }

    fn apply_click(&mut self, target: HitTarget, cx: &mut Context<Self>) {
        if handle_click(&mut self.state, target) == PopupOutcome::Repaint {
            self.selected_out.set(self.state.selected());
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = translate_key(event.keystroke.key.as_str()) else {
            return;
        };
        let shift_or_ctrl = event.keystroke.modifiers.shift || event.keystroke.modifiers.control;
        match handle_key(&mut self.state, key, shift_or_ctrl) {
            PopupOutcome::Close => {
                self.selected_out.set(self.state.selected());
                window.remove_window();
            }
            PopupOutcome::Repaint => {
                self.selected_out.set(self.state.selected());
                cx.notify();
            }
            PopupOutcome::Ignored => {}
        }
    }
}

impl Render for CalendarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        let l = self.layout;
        let grid = self.state.grid();
        let title = header_title(self.state.shown());

        let bg = gpui_rgb(c.background);
        let text = gpui_rgb(c.text);
        let muted = gpui_rgb(c.muted_text);
        let week_color = gpui_rgb(c.week_numbers);
        let today_color = gpui_rgb(c.today);
        let selected_bg = gpui_rgb(c.selected);
        let selected_fg = gpui_rgb(c.selected_text);
        let border_color = gpui_rgb(c.border);
        let hover_bg = gpui_rgb(c.hover);

        let nav_w = px(l.prev_button.width() as f32);
        let nav_h = px(l.prev_button.height() as f32);
        let week_w = px(l.week_header.width() as f32);
        let day_w = px(l.day_cells[0][0].width() as f32);
        let day_h = px(l.day_cells[0][0].height() as f32);
        let weekday_h = px(l.weekday_headers[0].height() as f32);
        let radius = px(l.corner_radius_px as f32);

        let header = div()
            .h_flex()
            .w_full()
            .h(px(l.header_title.height() as f32))
            .justify_between()
            .items_center()
            .child(
                div()
                    .id("calendar-title")
                    .role(Role::Heading)
                    .aria_label(title.clone())
                    .text_size(px(14.67))
                    .font_weight(FontWeight::BOLD)
                    .text_color(text)
                    .child(title),
            )
            .child(
                div()
                    .h_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .id("prev-month")
                            .role(Role::Button)
                            .aria_label("Previous month")
                            .w(nav_w)
                            .h(nav_h)
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(radius)
                            .border_1()
                            .border_color(border_color)
                            .text_size(px(13.33))
                            .text_color(text)
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.apply_click(HitTarget::PrevMonth, cx);
                            }))
                            .child("\u{2039}"),
                    )
                    .child(
                        div()
                            .id("next-month")
                            .role(Role::Button)
                            .aria_label("Next month")
                            .w(nav_w)
                            .h(nav_h)
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(radius)
                            .border_1()
                            .border_color(border_color)
                            .text_size(px(13.33))
                            .text_color(text)
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.apply_click(HitTarget::NextMonth, cx);
                            }))
                            .child("\u{203A}"),
                    ),
            );

        let mut weekday_row = div()
            .h_flex()
            .h(weekday_h)
            .items_center()
            .child(
                div()
                    .w(week_w)
                    .flex()
                    .justify_center()
                    .text_size(px(10.67))
                    .text_color(week_color)
                    .child("Wk"),
            )
            .child(
                div()
                    .w(px(8.))
                    .h_full()
                    .flex()
                    .justify_center()
                    .child(div().w(px(1.)).h_full().bg(border_color)),
            );
        for weekday in grid.rule.weekdays() {
            weekday_row = weekday_row.child(
                div()
                    .w(day_w)
                    .flex()
                    .justify_center()
                    .text_size(px(10.67))
                    .text_color(muted)
                    .child(weekday_header_label(weekday)),
            );
        }

        let mut grid_rows = div().v_flex().child(weekday_row);
        for (row_idx, week) in grid.weeks.iter().enumerate() {
            let mut row = div()
                .h_flex()
                .h(day_h)
                .items_center()
                .child(
                    div()
                        .w(week_w)
                        .h(day_h)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.67))
                        .text_color(week_color)
                        .child(format!("{:02}", week.iso_week.week)),
                )
                .child(
                    div()
                        .w(px(8.))
                        .h(day_h)
                        .flex()
                        .justify_center()
                        .child(div().w(px(1.)).h_full().bg(border_color)),
                );

            for (col_idx, day) in week.days.iter().enumerate() {
                let is_today = day.date == self.state.today();
                let is_selected = day.date == self.state.selected();
                let day_label = day.date.day().to_string();
                let accessible = accessible_day_name(day.date);

                let cell = div()
                    .id(("day", row_idx * DAYS_PER_WEEK + col_idx))
                    .role(Role::Button)
                    .aria_label(accessible)
                    .w(day_w)
                    .h(day_h)
                    .p(px(1.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_click(
                            HitTarget::Day {
                                row: row_idx,
                                col: col_idx,
                            },
                            cx,
                        );
                    }));

                let cell = match (is_today, is_selected) {
                    (true, true) => {
                        // Outer 2px ring + inner solid fill + bold text + underline marker.
                        cell.child(
                            div()
                                .size_full()
                                .rounded(radius)
                                .border_2()
                                .border_color(today_color)
                                .p(px(1.))
                                .child(
                                    div()
                                        .size_full()
                                        .rounded(px(2.))
                                        .bg(selected_bg)
                                        .v_flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(selected_fg)
                                                .child(day_label),
                                        )
                                        .child(div().w(px(12.)).h(px(2.)).bg(selected_fg)),
                                ),
                        )
                    }
                    (false, true) => {
                        // Solid fill + crisp outer contrast frame.
                        cell.child(
                            div()
                                .size_full()
                                .rounded(radius)
                                .border_1()
                                .border_color(text)
                                .p(px(1.))
                                .child(
                                    div()
                                        .size_full()
                                        .rounded(px(3.))
                                        .bg(selected_bg)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.))
                                        .text_color(selected_fg)
                                        .child(day_label),
                                ),
                        )
                    }
                    (true, false) => {
                        // 2px outline + bold text + underline marker bar.
                        cell.child(
                            div()
                                .size_full()
                                .rounded(radius)
                                .border_2()
                                .border_color(today_color)
                                .v_flex()
                                .items_center()
                                .justify_center()
                                .hover(move |s| s.bg(hover_bg))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(today_color)
                                        .child(day_label),
                                )
                                .child(div().w(px(12.)).h(px(2.)).bg(today_color)),
                        )
                    }
                    (false, false) => {
                        let fg = if day.in_shown_month { text } else { muted };
                        let in_range = day.in_range;
                        cell.child(
                            div()
                                .size_full()
                                .rounded(radius)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.))
                                .text_color(fg)
                                .when(in_range, |el| el.hover(move |s| s.bg(hover_bg)))
                                .child(day_label),
                        )
                    }
                };
                row = row.child(cell);
            }
            grid_rows = grid_rows.child(row);
        }

        let footer = div()
            .w_full()
            .h(px(l.today_button.height() as f32))
            .flex()
            .items_center()
            .justify_end()
            .child(
                div()
                    .id("today-button")
                    .role(Role::Button)
                    .aria_label("Today")
                    .w(px(l.today_button.width() as f32))
                    .h(px(l.today_button.height() as f32))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius)
                    .border_1()
                    .border_color(border_color)
                    .text_size(px(13.33))
                    .text_color(text)
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.apply_click(HitTarget::Today, cx);
                    }))
                    .child("Today"),
            );

        div()
            .id("calendar-popup-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .bg(bg)
            .border_1()
            .border_color(border_color)
            .p(px(12.))
            .v_flex()
            .gap(px(8.))
            .child(header)
            .child(grid_rows)
            .child(div().w_full().h(px(1.)).bg(border_color))
            .child(footer)
    }
}
