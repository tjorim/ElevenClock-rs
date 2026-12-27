//! WinUI 3 (`windows-reactor` 0.101.0) calendar pop-up comparison binary.
//!
//! Uses `clock_core::CalendarState` / `MonthGrid` for dates and
//! `clock_windows::calendar` (`CalendarColors`, `CalendarLayout`, `place_popup`,
//! `handle_key`, `handle_click`) for colors, sizing, placement and navigation.
//!
//! `windows-reactor` provides always-on-top, theme, title, initial position,
//! DIP sizing, keyboard preview routing, accessibility names and reopenable
//! application windows. Small Win32 calls on the raw HWND (`run_window`) supply
//! borderless `WS_POPUP`, `WS_EX_TOOLWINDOW` (no taskbar button), exact physical
//! placement after stripping the frame, and `EVENT_SYSTEM_FOREGROUND` focus-loss
//! dismissal.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("calendar-winui requires Windows");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    if let Err(error) = native::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod native {
    use clock_core::{CalendarState, PhysicalRect};
    use clock_windows::{
        calendar::{
            CalendarColors, CalendarLayout, HitTarget, Key, POPUP_GAP_DIP, PopupOutcome,
            default_anchor, handle_click, handle_key, header_title, monitor_work_area, place_popup,
            weekday_header_label,
        },
        clock_time::local_now,
        render::{BASE_DPI, scale_dip},
        theme::Rgb,
    };
    use exp_model::popup::{
        CALENDAR_WINDOW_TITLE, CYCLE_OPEN_DURATION, CalendarPopupOptions, PopupTheme,
        accessible_day_name,
    };
    use std::cell::{Cell, RefCell};
    use std::ptr;
    use std::rc::Rc;
    use std::time::Duration;
    use time::Date;
    use windows_reactor::*;
    use windows_sys::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetProcessDpiAwarenessContext,
            },
            WindowsAndMessaging::{
                EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow,
                GetWindowLongPtrW, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE,
                SetWindowLongPtrW, SetWindowPos, WINEVENT_OUTOFCONTEXT, WS_CAPTION,
                WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
                WS_SYSMENU, WS_THICKFRAME,
            },
        },
    };

    const WINDOW_KEY: &str = "calendar";

    fn to_color(rgb: Rgb) -> Color {
        Color::rgb(rgb.r, rgb.g, rgb.b)
    }

    fn translate_vk(vk: VirtualKey) -> Option<Key> {
        match vk {
            VirtualKey::LEFT => Some(Key::Left),
            VirtualKey::RIGHT => Some(Key::Right),
            VirtualKey::UP => Some(Key::Up),
            VirtualKey::DOWN => Some(Key::Down),
            VirtualKey::PAGE_UP => Some(Key::PageUp),
            VirtualKey::PAGE_DOWN => Some(Key::PageDown),
            VirtualKey::HOME => Some(Key::Home),
            VirtualKey::END => Some(Key::End),
            VirtualKey::ESCAPE => Some(Key::Escape),
            VirtualKey::T => Some(Key::Today),
            _ => None,
        }
    }

    struct FocusWatch {
        hwnd: isize,
        seen_foreground: bool,
        sender: LocalSender<WinMessage>,
    }

    thread_local! {
        static FOCUS_WATCH: RefCell<Option<FocusWatch>> = const { RefCell::new(None) };
    }

    unsafe extern "system" fn foreground_hook(
        _hook: HWINEVENTHOOK,
        _event: u32,
        hwnd: HWND,
        _id_object: i32,
        _id_child: i32,
        _event_thread: u32,
        _event_time: u32,
    ) {
        let _ = std::panic::catch_unwind(|| {
            let notify = FOCUS_WATCH.with(|slot| {
                let mut slot = slot.borrow_mut();
                let watch = slot.as_mut()?;
                let fg = hwnd as isize;
                if fg == watch.hwnd {
                    watch.seen_foreground = true;
                    None
                } else if watch.seen_foreground {
                    Some(watch.sender.clone())
                } else {
                    None
                }
            });
            if let Some(sender) = notify {
                let _ = sender.send(WinMessage::FocusLost);
            }
        });
    }

    struct FocusHookGuard(HWINEVENTHOOK);
    impl Drop for FocusHookGuard {
        fn drop(&mut self) {
            FOCUS_WATCH.with(|slot| {
                slot.borrow_mut().take();
            });
            if !self.0.is_null() {
                // SAFETY: unhooks the event hook installed on this UI thread.
                unsafe {
                    let _ = UnhookWinEvent(self.0);
                }
            }
        }
    }

    fn configure_popup_hwnd(
        raw_hwnd: *mut core::ffi::c_void,
        anchor: PhysicalRect,
        work_area: PhysicalRect,
        dismiss_on_focus_loss: bool,
        sender: LocalSender<WinMessage>,
    ) -> Option<FocusHookGuard> {
        let hwnd = raw_hwnd as HWND;
        // SAFETY: mutates styles and placement of our own WinUI HWND on the UI thread.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let strip = (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)
                as isize;
            let new_style = (style & !strip) | WS_POPUP as isize;
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);

            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex = (ex_style & !(WS_EX_APPWINDOW as isize)) | WS_EX_TOOLWINDOW as isize;
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);

            let preference = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                ptr::from_ref(&preference).cast(),
                std::mem::size_of_val(&preference) as u32,
            );

            let dpi = GetDpiForWindow(hwnd);
            let dpi = if dpi == 0 { BASE_DPI } else { dpi };
            let layout = CalendarLayout::for_dpi(dpi);
            let placed = place_popup(
                anchor,
                work_area,
                layout.size,
                scale_dip(POPUP_GAP_DIP, dpi),
            );
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                placed.left(),
                placed.top(),
                placed.width(),
                placed.height(),
                SWP_FRAMECHANGED | SWP_NOACTIVATE,
            );

            if dismiss_on_focus_loss {
                let seen_foreground = GetForegroundWindow() == hwnd;
                FOCUS_WATCH.with(|slot| {
                    *slot.borrow_mut() = Some(FocusWatch {
                        hwnd: hwnd as isize,
                        seen_foreground,
                        sender,
                    });
                });
                let hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    ptr::null_mut(),
                    Some(foreground_hook),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                if hook.is_null() {
                    FOCUS_WATCH.with(|slot| {
                        slot.borrow_mut().take();
                    });
                    None
                } else {
                    Some(FocusHookGuard(hook))
                }
            } else {
                None
            }
        }
    }

    struct AppInput {
        options: CalendarPopupOptions,
        anchor: PhysicalRect,
        work_area: PhysicalRect,
        today: Date,
        selected_out: Rc<Cell<Date>>,
    }

    enum AppMessage {
        ReopenNextCycle,
    }

    struct CalendarApp {
        remaining_cycles: u32,
        cycle_index: u32,
        app_sender: LocalSender<AppMessage>,
    }

    impl Application for CalendarApp {
        type Input = AppInput;
        type Message = AppMessage;

        fn create(input: &Self::Input, context: &ApplicationContext<Self>) -> Self {
            context.show_window(WINDOW_KEY);
            Self {
                remaining_cycles: input.options.cycles,
                cycle_index: 0,
                app_sender: context.sender(),
            }
        }

        fn update(&mut self, message: Self::Message, context: &ApplicationContext<Self>) {
            match message {
                AppMessage::ReopenNextCycle => {
                    if self.remaining_cycles > 0 {
                        self.remaining_cycles -= 1;
                        self.cycle_index += 1;
                        // Queued during closure: Reactor reopens once the old instance closes.
                        context.show_window(WINDOW_KEY);
                    }
                }
            }
        }

        fn view(
            &self,
            input: &Self::Input,
            _context: &ApplicationViewContext<Self>,
        ) -> ApplicationView {
            let win_input = WinInput {
                theme: input.options.theme,
                anchor: input.anchor,
                work_area: input.work_area,
                today: input.today,
                dismiss_on_focus_loss: !input.options.no_dismiss && input.options.cycles == 0,
                cycle_mode: input.options.cycles > 0,
                reopen_after_close: self.remaining_cycles > 0,
                cycle_index: self.cycle_index,
                app_sender: self.app_sender.clone(),
                selected_out: Rc::clone(&input.selected_out),
            };
            ApplicationView::new().window::<CalendarWin>(WINDOW_KEY, win_input)
        }
    }

    #[derive(Clone)]
    struct WinInput {
        theme: PopupTheme,
        anchor: PhysicalRect,
        work_area: PhysicalRect,
        today: Date,
        dismiss_on_focus_loss: bool,
        cycle_mode: bool,
        reopen_after_close: bool,
        cycle_index: u32,
        app_sender: LocalSender<AppMessage>,
        selected_out: Rc<Cell<Date>>,
    }

    impl PartialEq for WinInput {
        fn eq(&self, other: &Self) -> bool {
            self.theme == other.theme
                && self.anchor == other.anchor
                && self.work_area == other.work_area
                && self.today == other.today
                && self.dismiss_on_focus_loss == other.dismiss_on_focus_loss
                && self.cycle_mode == other.cycle_mode
                && self.reopen_after_close == other.reopen_after_close
                && self.cycle_index == other.cycle_index
                && Rc::ptr_eq(&self.selected_out, &other.selected_out)
        }
    }

    enum WinMessage {
        Click(HitTarget),
        Key(Key, bool),
        FocusLost,
        CycleElapsed,
        HookInstalled(Option<FocusHookGuard>),
    }

    struct CalendarWin {
        state: CalendarState,
        colors: CalendarColors,
        theme: WindowTheme,
        layout_dip: CalendarLayout,
        initial_pos: ScreenPoint,
        selected_out: Rc<Cell<Date>>,
        app_sender: LocalSender<AppMessage>,
        reopen_after_close: bool,
        _focus_hook: Option<FocusHookGuard>,
        _cycle_timer: Option<ComponentTimer>,
    }

    impl Component for CalendarWin {
        type Input = WinInput;
        type Message = WinMessage;

        fn create(input: &Self::Input, context: &ComponentContext<Self>) -> Self {
            let state = CalendarState::new(input.today);
            input.selected_out.set(state.selected());
            let (colors, theme) = match input.theme {
                PopupTheme::Light => (CalendarColors::LIGHT, WindowTheme::Light),
                PopupTheme::Dark => (CalendarColors::DARK, WindowTheme::Dark),
            };
            let layout_dip = CalendarLayout::for_dpi(BASE_DPI);
            let initial_placed = place_popup(
                input.anchor,
                input.work_area,
                layout_dip.size,
                scale_dip(POPUP_GAP_DIP, BASE_DPI),
            );
            let anchor = input.anchor;
            let work_area = input.work_area;
            let dismiss = input.dismiss_on_focus_loss;
            let sender = context.sender();
            let _ = context.run_window(move |handle| {
                let guard =
                    configure_popup_hwnd(handle.as_raw(), anchor, work_area, dismiss, sender);
                WinMessage::HookInstalled(guard)
            });

            let cycle_timer = input.cycle_mode.then(|| {
                context.set_local_timeout(CYCLE_OPEN_DURATION, || WinMessage::CycleElapsed)
            });

            let _ = input.cycle_index;
            Self {
                state,
                colors,
                theme,
                layout_dip,
                initial_pos: ScreenPoint::new(initial_placed.left(), initial_placed.top()),
                selected_out: Rc::clone(&input.selected_out),
                app_sender: input.app_sender.clone(),
                reopen_after_close: input.reopen_after_close,
                _focus_hook: None,
                _cycle_timer: cycle_timer,
            }
        }

        fn update(&mut self, message: Self::Message, context: &ComponentContext<Self>) {
            match message {
                WinMessage::Click(target) => {
                    if handle_click(&mut self.state, target) == PopupOutcome::Repaint {
                        self.selected_out.set(self.state.selected());
                    }
                }
                WinMessage::Key(key, shift_or_ctrl) => {
                    match handle_key(&mut self.state, key, shift_or_ctrl) {
                        PopupOutcome::Close => {
                            self.selected_out.set(self.state.selected());
                            let _ = context.close_window();
                        }
                        PopupOutcome::Repaint => {
                            self.selected_out.set(self.state.selected());
                        }
                        PopupOutcome::Ignored => {}
                    }
                }
                WinMessage::FocusLost => {
                    self.selected_out.set(self.state.selected());
                    let _ = context.close_window();
                }
                WinMessage::CycleElapsed => {
                    self.selected_out.set(self.state.selected());
                    if self.reopen_after_close {
                        let _ = self.app_sender.send(AppMessage::ReopenNextCycle);
                    }
                    let _ = context.close_window();
                }
                WinMessage::HookInstalled(guard) => {
                    self._focus_hook = guard;
                }
            }
        }

        fn view(&self, _input: &Self::Input, context: &mut ViewContext<Self>) -> View {
            let l = self.layout_dip;
            let c = self.colors;
            context.window_title(CALENDAR_WINDOW_TITLE);
            context.window_visuals(
                WindowVisuals::new()
                    .theme(self.theme)
                    .always_on_top(true)
                    .minimizable(false)
                    .maximizable(false)
                    .initial_position(self.initial_pos)
                    .client_size(f64::from(l.size.width), f64::from(l.size.height)),
            );

            let grid = self.state.grid();
            let title = header_title(self.state.shown());
            let bg = Brush::Solid(to_color(c.background));
            let text = Brush::Solid(to_color(c.text));
            let muted = Brush::Solid(to_color(c.muted_text));
            let week_brush = Brush::Solid(to_color(c.week_numbers));
            let today_brush = Brush::Solid(to_color(c.today));
            let selected_bg = Brush::Solid(to_color(c.selected));
            let selected_fg = Brush::Solid(to_color(c.selected_text));
            let border_brush = Brush::Solid(to_color(c.border));
            let transparent = Brush::Solid(Color::transparent());
            let radius = CornerRadius::uniform(f64::from(l.corner_radius_px));

            let nav_w = f64::from(l.prev_button.width());
            let nav_h = f64::from(l.prev_button.height());
            let week_w = f64::from(l.week_header.width());
            let day_w = f64::from(l.day_cells[0][0].width());
            let day_h = f64::from(l.day_cells[0][0].height());
            let weekday_h = f64::from(l.weekday_headers[0].height());

            let header = Grid::new()
                .columns([
                    GridLength::STAR,
                    GridLength::Pixel(nav_w),
                    GridLength::Pixel(nav_w),
                ])
                .column_spacing(4.0)
                .height(f64::from(l.header_title.height()))
                .children((
                    TextBlock::new()
                        .text(&title)
                        .automation_name(&title)
                        .font_size(14.67)
                        .font_weight(FontWeight::BOLD)
                        .foreground(text)
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_column(0),
                    Button::new()
                        .automation_name("Previous month")
                        .style(ButtonStyle::Subtle)
                        .width(nav_w)
                        .height(nav_h)
                        .padding(Thickness::uniform(0.0))
                        .background(transparent)
                        .on_click(context.callback(|()| WinMessage::Click(HitTarget::PrevMonth)))
                        .content(
                            Border::new()
                                .width(nav_w - 2.0) // the button has its own 1 px border
                                .height(nav_h - 2.0)
                                .border_brush(border_brush)
                                .border_thickness(Thickness::uniform(1.0))
                                .corner_radius(radius)
                                .content(
                                    TextBlock::new()
                                        .text("\u{2039}")
                                        .font_size(13.33)
                                        .foreground(text)
                                        .horizontal_alignment(HorizontalAlignment::Center)
                                        .vertical_alignment(VerticalAlignment::Center),
                                ),
                        )
                        .grid_column(1),
                    Button::new()
                        .automation_name("Next month")
                        .style(ButtonStyle::Subtle)
                        .width(nav_w)
                        .height(nav_h)
                        .padding(Thickness::uniform(0.0))
                        .background(transparent)
                        .on_click(context.callback(|()| WinMessage::Click(HitTarget::NextMonth)))
                        .content(
                            Border::new()
                                .width(nav_w - 2.0) // the button has its own 1 px border
                                .height(nav_h - 2.0)
                                .border_brush(border_brush)
                                .border_thickness(Thickness::uniform(1.0))
                                .corner_radius(radius)
                                .content(
                                    TextBlock::new()
                                        .text("\u{203A}")
                                        .font_size(13.33)
                                        .foreground(text)
                                        .horizontal_alignment(HorizontalAlignment::Center)
                                        .vertical_alignment(VerticalAlignment::Center),
                                ),
                        )
                        .grid_column(2),
                ));

            let mut grid_children: Vec<View> = Vec::with_capacity(64);
            grid_children.push(
                TextBlock::new()
                    .text("Wk")
                    .font_size(10.67)
                    .foreground(week_brush)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_row(0)
                    .grid_column(0)
                    .into(),
            );
            grid_children.push(
                Border::new()
                    .width(1.0)
                    .background(border_brush)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .grid_row(0)
                    .grid_row_span(7)
                    .grid_column(1)
                    .into(),
            );
            for (col, weekday) in grid.rule.weekdays().into_iter().enumerate() {
                grid_children.push(
                    TextBlock::new()
                        .text(weekday_header_label(weekday))
                        .font_size(10.67)
                        .foreground(muted)
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_row(0)
                        .grid_column((col + 2) as i32)
                        .into(),
                );
            }

            for (row_idx, week) in grid.weeks.iter().enumerate() {
                let grid_row = (row_idx + 1) as i32;
                grid_children.push(
                    TextBlock::new()
                        .text(format!("{:02}", week.iso_week.week))
                        .font_size(10.67)
                        .foreground(week_brush)
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_row(grid_row)
                        .grid_column(0)
                        .into(),
                );
                for (col_idx, day) in week.days.iter().enumerate() {
                    let is_today = day.date == self.state.today();
                    let is_selected = day.date == self.state.selected();
                    let label = day.date.day().to_string();
                    let accessible = accessible_day_name(day.date);

                    let inner_view: View = match (is_today, is_selected) {
                        (true, true) => Border::new()
                            .width(day_w - 2.0)
                            .height(day_h - 2.0)
                            .border_brush(today_brush)
                            .border_thickness(Thickness::uniform(2.0))
                            .corner_radius(radius)
                            .padding(Thickness::uniform(1.0))
                            .content(
                                Border::new()
                                    .background(selected_bg)
                                    .corner_radius(CornerRadius::uniform(2.0))
                                    .content(
                                        StackPanel::new()
                                            .horizontal_alignment(HorizontalAlignment::Center)
                                            .vertical_alignment(VerticalAlignment::Center)
                                            .children((
                                                TextBlock::new()
                                                    .text(&label)
                                                    .font_size(12.0)
                                                    .font_weight(FontWeight::BOLD)
                                                    .foreground(selected_fg)
                                                    .horizontal_alignment(
                                                        HorizontalAlignment::Center,
                                                    ),
                                                Border::new()
                                                    .width(12.0)
                                                    .height(2.0)
                                                    .background(selected_fg)
                                                    .horizontal_alignment(
                                                        HorizontalAlignment::Center,
                                                    ),
                                            )),
                                    ),
                            )
                            .into(),
                        (false, true) => Border::new()
                            .width(day_w - 2.0)
                            .height(day_h - 2.0)
                            .border_brush(text)
                            .border_thickness(Thickness::uniform(1.0))
                            .corner_radius(radius)
                            .padding(Thickness::uniform(1.0))
                            .content(
                                Border::new()
                                    .background(selected_bg)
                                    .corner_radius(CornerRadius::uniform(3.0))
                                    .content(
                                        TextBlock::new()
                                            .text(&label)
                                            .font_size(12.0)
                                            .foreground(selected_fg)
                                            .horizontal_alignment(HorizontalAlignment::Center)
                                            .vertical_alignment(VerticalAlignment::Center),
                                    ),
                            )
                            .into(),
                        (true, false) => Border::new()
                            .width(day_w - 2.0)
                            .height(day_h - 2.0)
                            .border_brush(today_brush)
                            .border_thickness(Thickness::uniform(2.0))
                            .corner_radius(radius)
                            .content(
                                StackPanel::new()
                                    .horizontal_alignment(HorizontalAlignment::Center)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .children((
                                        TextBlock::new()
                                            .text(&label)
                                            .font_size(12.0)
                                            .font_weight(FontWeight::BOLD)
                                            .foreground(today_brush)
                                            .horizontal_alignment(HorizontalAlignment::Center),
                                        Border::new()
                                            .width(12.0)
                                            .height(2.0)
                                            .background(today_brush)
                                            .horizontal_alignment(HorizontalAlignment::Center),
                                    )),
                            )
                            .into(),
                        (false, false) => {
                            let fg = if day.in_shown_month { text } else { muted };
                            TextBlock::new()
                                .text(&label)
                                .font_size(12.0)
                                .foreground(fg)
                                .horizontal_alignment(HorizontalAlignment::Center)
                                .vertical_alignment(VerticalAlignment::Center)
                                .into()
                        }
                    };

                    grid_children.push(
                        Button::new()
                            .automation_name(&accessible)
                            .style(ButtonStyle::Subtle)
                            .width(day_w)
                            .height(day_h)
                            .padding(Thickness::uniform(0.0))
                            .background(transparent)
                            .horizontal_content_alignment(HorizontalAlignment::Center)
                            .vertical_content_alignment(VerticalAlignment::Center)
                            .on_click(context.callback(move |()| {
                                WinMessage::Click(HitTarget::Day {
                                    row: row_idx,
                                    col: col_idx,
                                })
                            }))
                            .content(inner_view)
                            .grid_row(grid_row)
                            .grid_column((col_idx + 2) as i32)
                            .into(),
                    );
                }
            }

            let month_grid = Grid::new()
                .columns([
                    GridLength::Pixel(week_w),
                    GridLength::Pixel(8.0),
                    GridLength::Pixel(day_w),
                    GridLength::Pixel(day_w),
                    GridLength::Pixel(day_w),
                    GridLength::Pixel(day_w),
                    GridLength::Pixel(day_w),
                    GridLength::Pixel(day_w),
                    GridLength::Pixel(day_w),
                ])
                .rows([
                    GridLength::Pixel(weekday_h),
                    GridLength::Pixel(day_h),
                    GridLength::Pixel(day_h),
                    GridLength::Pixel(day_h),
                    GridLength::Pixel(day_h),
                    GridLength::Pixel(day_h),
                    GridLength::Pixel(day_h),
                ])
                .children(grid_children);

            let today_w = f64::from(l.today_button.width());
            let today_h = f64::from(l.today_button.height());
            let footer = Button::new()
                .automation_name("Today")
                .style(ButtonStyle::Subtle)
                .width(today_w)
                .height(today_h)
                .padding(Thickness::uniform(0.0))
                .background(transparent)
                .horizontal_alignment(HorizontalAlignment::Right)
                .on_click(context.callback(|()| WinMessage::Click(HitTarget::Today)))
                .content(
                    Border::new()
                        .width(today_w - 2.0)
                        .height(today_h - 2.0)
                        .border_brush(border_brush)
                        .border_thickness(Thickness::uniform(1.0))
                        .corner_radius(radius)
                        .content(
                            TextBlock::new()
                                .text("Today")
                                .font_size(13.33)
                                .foreground(text)
                                .horizontal_alignment(HorizontalAlignment::Center)
                                .vertical_alignment(VerticalAlignment::Center),
                        ),
                );

            let key_sender = context.sender();
            Border::new()
                .background(bg)
                .border_brush(border_brush)
                .border_thickness(Thickness::uniform(1.0))
                .padding(Thickness::uniform(12.0))
                .is_tab_stop(true)
                .on_preview_key_down(RoutedCallback::new(move |info: KeyEventInfo| {
                    let Some(key) = translate_vk(info.key) else {
                        return false;
                    };
                    let shift_or_ctrl = info.modifiers.contains(InputModifiers::SHIFT)
                        || info.modifiers.contains(InputModifiers::CONTROL);
                    let _ = key_sender.send(WinMessage::Key(key, shift_or_ctrl));
                    true
                }))
                .content(StackPanel::new().spacing(5.0).children((
                    header,
                    month_grid,
                    Border::new().height(1.0).background(border_brush),
                    footer,
                )))
                .into()
        }
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: establish per-monitor-v2 DPI awareness before querying monitor
        // rectangles and before WinUI initializes (this binary has no manifest).
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let options = CalendarPopupOptions::from_env()?;
        let anchor = match options.anchor {
            Some(rect) => rect,
            None => default_anchor()?,
        };
        let work_area = monitor_work_area(anchor)?;
        let today = options.today.unwrap_or_else(|| local_now().date());
        let selected_out = Rc::new(Cell::new(today));
        let cycles = options.cycles;
        let options_for_result = options.clone();

        App::run_application::<CalendarApp>(AppInput {
            options,
            anchor,
            work_area,
            today,
            selected_out: Rc::clone(&selected_out),
        })?;

        if cycles > 0 {
            // `windows-reactor` exits `App::run_application` once zero windows and
            // zero notification icons remain; keep the process alive with no window
            // until the measurement script terminates it.
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }

        options_for_result.write_result(selected_out.get())?;
        Ok(())
    }
}
