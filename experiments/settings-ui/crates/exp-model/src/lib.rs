//! Shared Date and time page model for the Settings UI experiment.
//!
//! Format rules and user-facing messages match `clock_windows::settings_model`.
//! Nothing here reads or writes real preferences.

use clock_core::format::{
    CompiledFormat, FormatError, FormatErrorKind, PRESETS, month_abbreviation, weekday_abbreviation,
};
use std::env;
use std::fs;
use std::path::PathBuf;
use time::{Date, Month, OffsetDateTime, UtcOffset};

pub mod calendar;
pub mod popup;

/// Same token help as Settings.
pub const TOKEN_HELP: &str = "\
Time: %H hour (00 to 23)   %I hour (01 to 12)   %M minute   %S second   %p AM or PM\n\
Date: %d day   %m month   %b short month   %B month   %a short weekday   %A weekday\n\
Calendar year: %Y (2026)   %y (26)\n\
ISO week-year: %G (2026)   %g (26). This is the year the ISO week belongs to, so it \
differs from the calendar year around 1 January.\n\
ISO week and weekday: %V week (01 to 53)   %u weekday (Monday = 1 to Sunday = 7)\n\
%% shows a percent sign. Press Enter for another line. Text automatically shrinks to fit, down to 6 pt. Other \
text is shown as typed.";

pub const PREVIEW_INVALID: &str = "Fix the format to see a preview.";
pub const CUSTOM_PRESET: &str = "Custom format";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThemeChoice {
    System,
    Light,
    Dark,
    HighContrast,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchOptions {
    pub theme: ThemeChoice,
    pub calendar: bool,
    /// Open the test dialog at start, to check closing the window over it.
    pub dialog: bool,
    /// WinUI only: leave out the custom title bar (windows-rs#5440).
    pub no_title_bar: bool,
    pub keep_alive: bool,
    pub cycles: u32,
    pub ready_file: Option<PathBuf>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            calendar: false,
            dialog: false,
            no_title_bar: false,
            keep_alive: false,
            cycles: 0,
            ready_file: None,
        }
    }
}

impl LaunchOptions {
    pub fn from_env() -> Self {
        let mut options = Self::default();
        let mut args = env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--theme" => {
                    if let Some(value) = args.next() {
                        options.theme = match value.as_str() {
                            "light" => ThemeChoice::Light,
                            "dark" => ThemeChoice::Dark,
                            "high-contrast" | "hc" => ThemeChoice::HighContrast,
                            _ => ThemeChoice::System,
                        };
                    }
                }
                "--calendar" => options.calendar = true,
                "--dialog" => options.dialog = true,
                "--no-title-bar" => options.no_title_bar = true,
                "--keep-alive" => options.keep_alive = true,
                "--cycles" => {
                    options.cycles = args.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                }
                "--ready-file" => {
                    options.ready_file = args.next().map(PathBuf::from);
                }
                _ => {}
            }
        }
        options
    }

    pub fn mark_ready(&self) {
        if let Some(path) = &self.ready_file {
            let _ = fs::write(path, b"ready\n");
        }
    }
}

pub fn preset_labels() -> Vec<String> {
    let mut labels: Vec<String> = PRESETS
        .iter()
        .map(|preset| {
            format!(
                "{} ({})",
                preset.name,
                preset.format.replace('\n', " \u{21b5} ")
            )
        })
        .collect();
    labels.push(CUSTOM_PRESET.to_owned());
    labels
}

pub fn preset_index(format: &str) -> usize {
    PRESETS
        .iter()
        .position(|preset| preset.format == format)
        .unwrap_or(PRESETS.len())
}

pub fn preset_format(index: usize) -> Option<&'static str> {
    PRESETS.get(index).map(|preset| preset.format)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageState {
    pub format: String,
}

impl Default for PageState {
    fn default() -> Self {
        Self {
            format: PRESETS[0].format.to_owned(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Evaluation {
    pub preview: String,
    pub error: Option<String>,
    pub preset: usize,
}

pub fn evaluate(format: &str, now: OffsetDateTime) -> Evaluation {
    let format = format.replace("\r\n", "\n");
    match CompiledFormat::parse(&format) {
        Ok(compiled) => Evaluation {
            preview: preview_text(&compiled, now),
            error: None,
            preset: preset_index(&format),
        },
        Err(error) => Evaluation {
            preview: PREVIEW_INVALID.to_owned(),
            error: Some(format_problem(&format, &error)),
            preset: preset_index(&format),
        },
    }
}

pub fn now_local() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

fn sample(year: i32, month: Month, day: u8, offset_hours: i8) -> Option<OffsetDateTime> {
    Some(
        Date::from_calendar_date(year, month, day)
            .ok()?
            .with_hms(12, 34, 56)
            .ok()?
            .assume_offset(UtcOffset::from_hms(offset_hours, 0, 0).ok()?),
    )
}

fn examples() -> Vec<OffsetDateTime> {
    [
        (2026, Month::October, 13, 2),
        (2025, Month::December, 29, 1),
        (2027, Month::January, 1, 1),
        (2027, Month::January, 4, 1),
    ]
    .into_iter()
    .filter_map(|(year, month, day, hours)| sample(year, month, day, hours))
    .collect()
}

fn describe(when: OffsetDateTime) -> String {
    let (week_year, week, _) = when.to_iso_week_date();
    format!(
        "{} {} {} {} (ISO week-year {week_year}, week {week})",
        weekday_abbreviation(when.weekday()),
        when.day(),
        month_abbreviation(when.month()),
        when.year(),
    )
}

fn lines_text(lines: &[String]) -> String {
    lines.join(" \u{21b5} ")
}

fn preview_text(format: &CompiledFormat, now: OffsetDateTime) -> String {
    std::iter::once(("Now".to_owned(), now))
        .chain(examples().into_iter().map(|when| (describe(when), when)))
        .map(|(label, when)| match format.render(when) {
            Ok(text) => format!("{label}: {}", lines_text(&text.lines)),
            Err(error) => format!("{label}: cannot be shown ({})", render_reason(error.kind)),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_reason(kind: FormatErrorKind) -> &'static str {
    match kind {
        FormatErrorKind::OutputTooLong => "the result is longer than 512 characters",
        _ => "the date is out of range",
    }
}

/// Same sentences as `settings_model::format_problem`.
pub fn format_problem(text: &str, error: &FormatError) -> String {
    let chars: Vec<char> = text.chars().collect();
    let snippet: String = chars
        .get(error.span.clone())
        .map(|part| part.iter().collect())
        .unwrap_or_default();
    match error.kind {
        FormatErrorKind::InputTooLong => "Use at most 256 characters.".to_owned(),
        FormatErrorKind::EmptyLine => {
            if chars.is_empty() {
                "Enter a format, or choose a preset.".to_owned()
            } else {
                "Each line needs some content. Remove the empty line or add a token.".to_owned()
            }
        }
        FormatErrorKind::ControlCharacter => {
            "Tabs and other control characters cannot be used.".to_owned()
        }
        FormatErrorKind::IncompleteDirective => {
            "A % must be followed by a token. Use %% to show a percent sign.".to_owned()
        }
        FormatErrorKind::UnsupportedDirective => format!(
            "\u{201c}{snippet}\u{201d} is not a supported token. The token list below shows what you can use."
        ),
        FormatErrorKind::OutputTooLong => {
            "The result would be longer than 512 characters.".to_owned()
        }
    }
}

/// Font families used by the editable dropdown. Includes a blank entry meaning
/// "system font", matching Settings.
pub fn sample_font_families() -> Vec<String> {
    [
        "",
        "Segoe UI",
        "Segoe UI Variable Text",
        "Consolas",
        "Calibri",
        "Cambria",
        "Georgia",
        "Tahoma",
        "Verdana",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> OffsetDateTime {
        sample(2026, Month::October, 13, 2).unwrap()
    }

    #[test]
    fn invalid_token_uses_settings_wording() {
        let eval = evaluate("%Q", fixture());
        assert_eq!(eval.preview, PREVIEW_INVALID);
        assert_eq!(
            eval.error.as_deref(),
            Some(
                "\u{201c}%Q\u{201d} is not a supported token. The token list below shows what you can use."
            )
        );
    }

    #[test]
    fn iso_preset_previews_the_fixture() {
        let eval = evaluate("%g%V.%u", fixture());
        assert!(eval.error.is_none());
        assert!(eval.preview.contains("2642.2"));
        assert_eq!(eval.preset, 0);
    }

    #[test]
    fn custom_format_is_the_last_preset_entry() {
        assert_eq!(preset_labels().last().unwrap(), CUSTOM_PRESET);
        assert_eq!(preset_index("not-a-preset"), PRESETS.len());
    }
}
