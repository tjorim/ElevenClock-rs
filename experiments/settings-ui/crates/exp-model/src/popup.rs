//! Shared command-line contract, accessible-name formatting and result writing
//! for the three calendar pop-up comparison binaries (`calendar-custom`,
//! `calendar-gpui`, `calendar-winui`).

use clock_core::{PhysicalRect, calendar::date_from_ymd, format::month_name};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use time::Date;

/// Exact native window title required by the comparison harness.
pub const CALENDAR_WINDOW_TITLE: &str = "ElevenClock-rs Calendar";
/// Approximate open duration per pop-up cycle under `--cycles N`.
pub const CYCLE_OPEN_DURATION: Duration = Duration::from_millis(100);
/// Exit code when a library cannot reopen a pop-up window in one process.
pub const EXIT_CANNOT_REOPEN: i32 = 3;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PopupTheme {
    Light,
    #[default]
    Dark,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CalendarPopupOptions {
    pub theme: PopupTheme,
    pub anchor: Option<PhysicalRect>,
    pub today: Option<Date>,
    pub no_dismiss: bool,
    pub cycles: u32,
    pub result_file: Option<PathBuf>,
}

impl CalendarPopupOptions {
    pub fn from_env() -> Result<Self, String> {
        Self::parse_args(env::args().skip(1))
    }

    pub fn parse_args<I, S>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut options = Self::default();
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            match arg.as_ref() {
                "--theme" => {
                    let value = iter
                        .next()
                        .ok_or_else(|| "Missing value for --theme (light|dark)".to_owned())?;
                    options.theme = match value.as_ref() {
                        "light" => PopupTheme::Light,
                        "dark" => PopupTheme::Dark,
                        other => {
                            return Err(format!(
                                "Invalid --theme '{other}': expected 'light' or 'dark'"
                            ));
                        }
                    };
                }
                "--anchor" => {
                    let value = iter.next().ok_or_else(|| {
                        "Missing value for --anchor (left,top,width,height)".to_owned()
                    })?;
                    options.anchor = Some(parse_anchor(value.as_ref())?);
                }
                "--today" => {
                    let value = iter
                        .next()
                        .ok_or_else(|| "Missing value for --today (YYYY-MM-DD)".to_owned())?;
                    options.today = Some(parse_today(value.as_ref())?);
                }
                "--no-dismiss" => options.no_dismiss = true,
                "--cycles" => {
                    let value = iter
                        .next()
                        .ok_or_else(|| "Missing value for --cycles N".to_owned())?;
                    options.cycles = value.as_ref().parse().map_err(|_| {
                        format!("Invalid --cycles '{}': expected u32", value.as_ref())
                    })?;
                }
                "--result-file" => {
                    let value = iter
                        .next()
                        .ok_or_else(|| "Missing value for --result-file PATH".to_owned())?;
                    options.result_file = Some(PathBuf::from(value.as_ref()));
                }
                other => return Err(format!("Unknown argument '{other}'")),
            }
        }
        Ok(options)
    }

    pub fn write_result(&self, selected: Date) -> std::io::Result<()> {
        let line = format_selected_result(selected);
        if let Some(path) = &self.result_file {
            fs::write(path, line)
        } else {
            print!("{line}");
            Ok(())
        }
    }
}

/// Format `selected=YYYY-MM-DD\n` for stdout or `--result-file`.
pub fn format_selected_result(date: Date) -> String {
    format!(
        "selected={:04}-{:02}-{:02}\n",
        date.year(),
        u8::from(date.month()),
        date.day(),
    )
}

/// Accessible name for a day cell, e.g. `"27 December 2026"`.
pub fn accessible_day_name(date: Date) -> String {
    format!(
        "{} {} {}",
        date.day(),
        month_name(date.month()),
        date.year()
    )
}

fn parse_anchor(raw: &str) -> Result<PhysicalRect, String> {
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 4 {
        return Err(format!(
            "Invalid --anchor '{raw}': expected left,top,width,height"
        ));
    }
    let parse_i32 = |s: &str| {
        s.trim()
            .parse::<i32>()
            .map_err(|_| format!("Invalid integer '{s}' in --anchor '{raw}'"))
    };
    PhysicalRect::new(
        parse_i32(parts[0])?,
        parse_i32(parts[1])?,
        parse_i32(parts[2])?,
        parse_i32(parts[3])?,
    )
    .map_err(|err| format!("Invalid --anchor '{raw}': {err}"))
}

fn parse_today(raw: &str) -> Result<Date, String> {
    let parts: Vec<&str> = raw.split('-').collect();
    if parts.len() != 3 {
        return Err(format!("Invalid --today '{raw}': expected YYYY-MM-DD"));
    }
    let year: i32 = parts[0]
        .parse()
        .map_err(|_| format!("Invalid year in --today '{raw}'"))?;
    let month: u8 = parts[1]
        .parse()
        .map_err(|_| format!("Invalid month in --today '{raw}'"))?;
    let day: u8 = parts[2]
        .parse()
        .map_err(|_| format!("Invalid day in --today '{raw}'"))?;
    date_from_ymd(year, month, day)
        .ok_or_else(|| format!("Invalid or out-of-range date in --today '{raw}'"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Month;

    #[test]
    fn parses_all_contract_flags() {
        let defaults = CalendarPopupOptions::parse_args::<[&str; 0], _>([]).unwrap();
        assert_eq!(defaults.theme, PopupTheme::Dark);
        assert_eq!(defaults.anchor, None);
        assert_eq!(defaults.today, None);
        assert!(!defaults.no_dismiss);
        assert_eq!(defaults.cycles, 0);
        assert_eq!(defaults.result_file, None);

        let parsed = CalendarPopupOptions::parse_args([
            "--theme",
            "light",
            "--anchor",
            "-200,1032,76,48",
            "--today",
            "2026-12-27",
            "--no-dismiss",
            "--cycles",
            "5",
            "--result-file",
            "out.txt",
        ])
        .unwrap();
        assert_eq!(parsed.theme, PopupTheme::Light);
        assert_eq!(
            parsed.anchor,
            Some(PhysicalRect::new(-200, 1032, 76, 48).unwrap())
        );
        assert_eq!(
            parsed.today,
            Some(Date::from_calendar_date(2026, Month::December, 27).unwrap())
        );
        assert!(parsed.no_dismiss);
        assert_eq!(parsed.cycles, 5);
        assert_eq!(parsed.result_file, Some(PathBuf::from("out.txt")));
    }

    #[test]
    fn formats_selected_result_and_accessible_day_names() {
        let day = Date::from_calendar_date(2026, Month::December, 27).unwrap();
        assert_eq!(format_selected_result(day), "selected=2026-12-27\n");
        assert_eq!(accessible_day_name(day), "27 December 2026");

        let jan = Date::from_calendar_date(2027, Month::January, 1).unwrap();
        assert_eq!(format_selected_result(jan), "selected=2027-01-01\n");
        assert_eq!(accessible_day_name(jan), "1 January 2027");
    }

    #[test]
    fn rejects_invalid_flags() {
        assert!(CalendarPopupOptions::parse_args(["--theme", "auto"]).is_err());
        assert!(CalendarPopupOptions::parse_args(["--anchor", "0,0,0,48"]).is_err());
        assert!(CalendarPopupOptions::parse_args(["--today", "2025-02-29"]).is_err());
        assert!(CalendarPopupOptions::parse_args(["--cycles", "-1"]).is_err());
        assert!(CalendarPopupOptions::parse_args(["--unknown"]).is_err());
    }
}
