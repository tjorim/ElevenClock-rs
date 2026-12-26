//! WinUI 3 Date and time page via windows-reactor 0.101.0.

use exp_model::calendar::{WEEKDAY_LABELS, month_grid, month_title};
use exp_model::{
    LaunchOptions, TOKEN_HELP, ThemeChoice, evaluate, now_local, preset_format, preset_labels,
    sample_font_families,
};
use std::rc::Rc;
use time::Month;
use windows_reactor::*;

pub fn run() {
    let options = LaunchOptions::from_env();
    options.mark_ready();
    App::run_component::<SettingsPage>(options).expect("WinUI settings window");
}

struct SettingsPage {
    options: LaunchOptions,
    format: String,
    font_family: String,
    preview: String,
    error: String,
    calendar_open: bool,
    year: i32,
    month: Month,
    ready_marked: bool,
}

#[derive(Clone)]
enum Message {
    Format(String),
    Preset(Option<usize>),
    Font(String),
    FontPicked(Option<usize>),
    ToggleCalendar,
    PrevMonth,
    NextMonth,
    CloseCalendar,
}

impl Component for SettingsPage {
    type Input = LaunchOptions;
    type Message = Message;

    fn create(input: &Self::Input, _context: &ComponentContext<Self>) -> Self {
        let format = exp_model::PageState::default().format;
        let eval = evaluate(&format, now_local());
        let now = now_local();
        Self {
            options: input.clone(),
            format,
            font_family: "Segoe UI".into(),
            preview: eval.preview,
            error: eval.error.unwrap_or_default(),
            calendar_open: input.calendar,
            year: now.year(),
            month: now.month(),
            ready_marked: false,
        }
    }

    fn update(&mut self, message: Message, _context: &ComponentContext<Self>) {
        match message {
            Message::Format(text) => {
                self.format = text.replace("\r\n", "\n");
                self.refresh();
            }
            Message::Preset(Some(index)) => {
                if let Some(format) = preset_format(index) {
                    self.format = format.to_owned();
                    self.refresh();
                }
            }
            Message::Preset(None) => {}
            Message::Font(text) => self.font_family = text,
            Message::FontPicked(Some(index)) => {
                if let Some(family) = sample_font_families().get(index) {
                    self.font_family = family.clone();
                }
            }
            Message::FontPicked(None) => {}
            Message::ToggleCalendar => self.calendar_open = !self.calendar_open,
            Message::CloseCalendar => self.calendar_open = false,
            Message::PrevMonth => self.shift_month(-1),
            Message::NextMonth => self.shift_month(1),
        }
    }

    fn view(&self, _input: &Self::Input, context: &mut ViewContext<Self>) -> View {
        if !self.ready_marked {
            // Mark ready on the first view pass; the window is about to paint.
            // The field is not mutated here because view takes &self. The ready
            // file is written from create via a follow-up in run() instead.
        }
        let theme = match self.options.theme {
            ThemeChoice::Light => WindowTheme::Light,
            ThemeChoice::Dark => WindowTheme::Dark,
            ThemeChoice::System | ThemeChoice::HighContrast => WindowTheme::System,
        };
        context.window_visuals(WindowVisuals::new().theme(theme).client_size(720.0, 780.0));

        let presets = preset_labels();
        let preset_index = exp_model::preset_index(&self.format);
        let fonts = sample_font_families();
        let font_index = fonts.iter().position(|family| family == &self.font_family);

        let mut children: Vec<View> = vec![
            "Preset".into(),
            ComboBox::new()
                .items_source(presets)
                .selected_index(preset_index)
                .on_selection_changed(context.callback(Message::Preset))
                .into(),
            "Format (press Enter for a second line)".into(),
            TextBox::new()
                .text(self.format.replace('\n', "\r\n"))
                .accepts_return(true)
                .text_wrapping(TextWrapping::Wrap)
                .on_text_changed(
                    context.callback(|text: Rc<str>| Message::Format(text.to_string())),
                )
                .into(),
            TextBlock::new()
                .text(if self.error.is_empty() {
                    " ".to_owned()
                } else {
                    self.error.clone()
                })
                .into(),
            "Preview".into(),
            TextBox::new()
                .text(self.preview.replace('\n', "\r\n"))
                .accepts_return(true)
                .is_read_only(true)
                .into(),
            "Tokens".into(),
            TextBox::new()
                .text(TOKEN_HELP.replace('\n', "\r\n"))
                .accepts_return(true)
                .is_read_only(true)
                .into(),
            "Font family (editable dropdown)".into(),
            AutoSuggestBox::new()
                .text(self.font_family.clone())
                .items_source(fonts.clone())
                .on_text_changed(context.callback(|text: Rc<str>| Message::Font(text.to_string())))
                .into(),
            ComboBox::new()
                .header("Font family list")
                .items_source(fonts)
                .is_editable(true)
                .selected_index(font_index)
                .on_selection_changed(context.callback(Message::FontPicked))
                .into(),
            Button::new()
                .content(if self.calendar_open {
                    "Hide calendar"
                } else {
                    "Show calendar"
                })
                .on_click(context.message(Message::ToggleCalendar))
                .into(),
        ];
        if self.calendar_open {
            children.push(self.calendar_view(context));
        }

        let body = ScrollViewer::new().content(StackPanel::new().spacing(8.0).children(children));
        context.window_frame("ElevenClock-rs Settings experiment (WinUI)", body)
    }
}

impl SettingsPage {
    fn refresh(&mut self) {
        let eval = evaluate(&self.format, now_local());
        self.preview = eval.preview;
        self.error = eval.error.unwrap_or_default();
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

    fn calendar_view(&self, context: &mut ViewContext<Self>) -> View {
        // Built-in CalendarView has no week-number column, so the month grid is custom.
        let grid = month_grid(self.year, self.month);
        let mut rows: Vec<View> = vec![
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    Button::new()
                        .content("Previous month")
                        .on_click(context.message(Message::PrevMonth)),
                    TextBlock::new().text(month_title(self.year, self.month)),
                    Button::new()
                        .content("Next month")
                        .on_click(context.message(Message::NextMonth)),
                    Button::new()
                        .content("Close calendar")
                        .on_click(context.message(Message::CloseCalendar)),
                ))
                .into(),
            TextBlock::new()
                .text({
                    let mut header = String::from("Wk");
                    for label in WEEKDAY_LABELS {
                        header.push_str("  ");
                        header.push_str(label);
                    }
                    header
                })
                .into(),
        ];
        for week in grid.weeks {
            let mut line = format!("{:>2}", week.iso_week);
            for day in week.days {
                if day.in_month {
                    line.push_str(&format!("  {:>2}", day.day));
                } else {
                    line.push_str("    ");
                }
            }
            rows.push(TextBlock::new().text(line).into());
        }
        Border::new()
            .padding(Thickness {
                left: 8.0,
                top: 8.0,
                right: 8.0,
                bottom: 8.0,
            })
            .content(StackPanel::new().spacing(4.0).children(rows))
            .into()
    }
}
