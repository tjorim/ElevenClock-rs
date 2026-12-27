//! GPUI + GPUI Kit Date and time page. Separate process; no real preferences.
#![cfg_attr(windows, windows_subsystem = "windows")]

use exp_model::calendar::{WEEKDAY_LABELS, month_grid, month_title};
use exp_model::{
    LaunchOptions, TOKEN_HELP, ThemeChoice, evaluate, now_local, preset_format, preset_labels,
    sample_font_families,
};
use gpui_kit::base::StyledExt;
use gpui_kit::component::{
    ActiveTheme as _, Root, Theme, ThemeMode, WindowExt as _,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    select::{Select, SelectEvent, SelectState},
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use time::Month;

actions!(settings_experiment, [NextField, PreviousField]);

fn main() {
    let options = LaunchOptions::from_env();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            // The kit's text area types a tab character. A settings page needs Tab to
            // move on, as formats cannot contain tabs. Later bindings win.
            cx.bind_keys([
                KeyBinding::new("tab", NextField, Some("SettingsPage > Input")),
                KeyBinding::new("shift-tab", PreviousField, Some("SettingsPage > Input")),
            ]);
            match options.theme {
                ThemeChoice::Dark => Theme::change(ThemeMode::Dark, None, cx),
                ThemeChoice::Light | ThemeChoice::HighContrast | ThemeChoice::System => {
                    Theme::change(ThemeMode::Light, None, cx)
                }
            }
            let options = options.clone();
            gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("ElevenClock-rs Settings experiment (GPUI)".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: point(px(80.), px(80.)),
                        size: size(px(640.), px(700.)),
                    })),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let page = cx.new(|cx| SettingsPage::new(options.clone(), window, cx));
                    cx.new(|cx| Root::new(page, window, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

fn open_test_dialog(window: &mut Window, cx: &mut App) {
    window.open_alert_dialog(cx, |dialog, _, _| {
        dialog
            .title("Test dialog")
            .description("Close the window while this is open.")
    });
}

struct SettingsPage {
    options: LaunchOptions,
    format: Entity<TextareaState>,
    preview: Entity<TextareaState>,
    tokens: Entity<TextareaState>,
    font: Entity<InputState>,
    preset: Entity<SelectState<Vec<SharedString>>>,
    error: String,
    preview_text: String,
    calendar_open: bool,
    year: i32,
    month: Month,
    ready_marked: bool,
    _subscriptions: Vec<Subscription>,
}

impl SettingsPage {
    fn new(options: LaunchOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial = exp_model::PageState::default().format;
        let eval = evaluate(&initial, now_local());
        let format = cx.new(|cx| TextareaState::new(window, cx).rows(3).placeholder("Format"));
        format.update(cx, |state, cx| {
            state.set_value(initial.clone(), window, cx);
        });
        let preview = cx.new(|cx| TextareaState::new(window, cx).rows(6));
        preview.update(cx, |state, cx| {
            state.set_value(eval.preview.clone(), window, cx);
        });
        let tokens = cx.new(|cx| TextareaState::new(window, cx).rows(6));
        tokens.update(cx, |state, cx| {
            state.set_value(TOKEN_HELP, window, cx);
        });
        let font = cx.new(|cx| InputState::new(window, cx).placeholder("Font family"));
        font.update(cx, |state, cx| {
            state.set_value("Segoe UI", window, cx);
        });
        let labels: Vec<SharedString> = preset_labels().into_iter().map(Into::into).collect();
        let preset = cx.new(|cx| SelectState::new(labels, Some(Default::default()), window, cx));
        let now = now_local();
        if options.dialog {
            window.defer(cx, open_test_dialog);
        }
        let mut page = Self {
            options: options.clone(),
            format: format.clone(),
            preview: preview.clone(),
            tokens,
            font,
            preset: preset.clone(),
            error: eval.error.unwrap_or_default(),
            preview_text: eval.preview,
            calendar_open: options.calendar,
            year: now.year(),
            month: now.month(),
            ready_marked: false,
            _subscriptions: Vec::new(),
        };
        page._subscriptions.push(
            cx.subscribe_in(&format, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.on_format_changed(window, cx);
                }
            }),
        );
        page._subscriptions.push(
            cx.subscribe_in(&preset, window, |this, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.on_preset(value, window, cx);
                }
            }),
        );
        page
    }

    fn on_format_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.format.read(cx).value().to_string();
        let eval = evaluate(&text, now_local());
        self.error = eval.error.unwrap_or_default();
        self.preview_text = eval.preview.clone();
        self.preview.update(cx, |state, cx| {
            state.set_value(eval.preview, window, cx);
        });
        let labels = preset_labels();
        if let Some(label) = labels.get(eval.preset).cloned() {
            let value: SharedString = label.into();
            self.preset.update(cx, |state, cx| {
                state.set_selected_value(&value, window, cx);
            });
        }
        cx.notify();
    }

    fn on_preset(&mut self, value: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let labels = preset_labels();
        if let Some(index) = labels.iter().position(|label| label == value.as_ref()) {
            if let Some(format) = preset_format(index) {
                self.format.update(cx, |state, cx| {
                    state.set_value(format, window, cx);
                });
                self.on_format_changed(window, cx);
            }
        }
    }

    fn shift_month(&mut self, delta: i32) {
        let mut month = self.month as i32 + delta;
        if month < 1 {
            month = 12;
            self.year -= 1;
        } else if month > 12 {
            month = 1;
            self.year += 1;
        }
        self.month = Month::try_from(month as u8).unwrap_or(Month::January);
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.ready_marked {
            self.options.mark_ready();
            self.ready_marked = true;
        }
        let error = self.error.clone();
        let calendar_open = self.calendar_open;
        div()
            .id("settings-page")
            .key_context("SettingsPage")
            .on_action(|_: &NextField, window, cx| window.focus_next(cx))
            .on_action(|_: &PreviousField, window, cx| window.focus_prev(cx))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .p_4()
            .overflow_y_scroll()
            .v_flex()
            .gap_2()
            .child("Preset")
            .child(
                Select::new(&self.preset)
                    .w_full()
                    .accessibility_label("Preset"),
            )
            .child("Format (press Enter for a second line)")
            .child(Textarea::new(&self.format).h(px(72.)).aria_label("Format"))
            .when(!error.is_empty(), |this| {
                this.child(
                    div()
                        .id("format-error")
                        // Plain text is not in the accessibility tree without a role and name.
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            .child("Preview")
            .child(
                Textarea::new(&self.preview)
                    .readonly(true)
                    .h(px(120.))
                    .aria_label("Preview"),
            )
            .child("Tokens")
            .child(
                Textarea::new(&self.tokens)
                    .readonly(true)
                    .h(px(120.))
                    .aria_label("Tokens"),
            )
            .child("Font family (editable dropdown)")
            .child(Input::new(&self.font).w_full().aria_label("Font family"))
            .child(
                div().h_flex().gap_2().children(
                    sample_font_families()
                        .into_iter()
                        .enumerate()
                        .map(|(index, family)| {
                            let label = if family.is_empty() {
                                "System font".to_owned()
                            } else {
                                family.clone()
                            };
                            Button::new(("font", index))
                                .label(label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.font.update(cx, |state, cx| {
                                        state.set_value(family.clone(), window, cx);
                                    });
                                }))
                        }),
                ),
            )
            .child(
                Button::new("calendar")
                    .primary()
                    .label(if calendar_open {
                        "Hide calendar"
                    } else {
                        "Show calendar"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.calendar_open = !this.calendar_open;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("dialog")
                    .label("Open test dialog")
                    .on_click(|_, window, cx| open_test_dialog(window, cx)),
            )
            .when(calendar_open, |this| this.child(self.calendar_view(cx)))
    }
}

impl SettingsPage {
    fn calendar_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let grid = month_grid(self.year, self.month);
        let mut rows = div().v_flex().gap_1().child(
            div()
                .h_flex()
                .gap_2()
                .child(
                    Button::new("prev-month")
                        .label("Previous month")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shift_month(-1);
                            cx.notify();
                        })),
                )
                .child(month_title(self.year, self.month))
                .child(
                    Button::new("next-month")
                        .label("Next month")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shift_month(1);
                            cx.notify();
                        })),
                ),
        );
        let mut header = div().h_flex().gap_2().child(div().w(px(28.)).child("Wk"));
        for label in WEEKDAY_LABELS {
            header = header.child(div().w(px(28.)).child(label));
        }
        rows = rows.child(header);
        for week in grid.weeks {
            let mut row = div()
                .h_flex()
                .gap_2()
                .child(div().w(px(28.)).child(format!("{}", week.iso_week)));
            for day in week.days {
                let text = if day.in_month {
                    day.day.to_string()
                } else {
                    String::new()
                };
                row = row.child(
                    div()
                        .id((
                            "day",
                            day.iso_year as u32 * 400 + day.iso_week as u32 * 8 + day.day as u32,
                        ))
                        .w(px(28.))
                        .child(text),
                );
            }
            rows = rows.child(row);
        }
        div()
            .id("calendar-popup")
            .border_1()
            .border_color(cx.theme().border)
            .p_2()
            .child(rows)
    }
}
