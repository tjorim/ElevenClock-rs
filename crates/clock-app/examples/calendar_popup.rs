//! Development example: opens the calendar pop-up without the clock, for
//! desktop tests and screenshots. Never part of `elevenclock-rs.exe`.
//!
//! ```text
//! cargo run -p clock-app --example calendar_popup --locked -- [OPTIONS]
//!
//! --theme light|dark               Color set (default: dark)
//! --anchor left,top,width,height   Rectangle to open beside, in physical pixels
//!                                  (default: bottom right of the primary display)
//! --today YYYY-MM-DD               Date to treat as today (default: local date)
//! --format FORMAT                  Clock format for the selected day; `\n` starts
//!                                  a new line (default: the app's default)
//! --no-dismiss                     Stay open when focus is lost
//! --cycles N                       Open and close N+1 times, then idle until killed
//! --result-file PATH               Write the selected day here instead of stdout
//! ```
//!
//! On close it reports `selected=YYYY-MM-DD`. The window title is
//! `ElevenClock-rs Calendar`. The DPI-v2 manifest comes from `build.rs`.
#![cfg_attr(windows, windows_subsystem = "windows")]
// Only the argument parser and its tests are built on other hosts.
#![cfg_attr(not(windows), allow(dead_code))]

use clock_core::{CompiledFormat, PhysicalRect, calendar::is_in_range};
use std::path::PathBuf;
use time::{Date, Month};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ThemeArg {
    Light,
    #[default]
    Dark,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Options {
    theme: ThemeArg,
    anchor: Option<PhysicalRect>,
    today: Option<Date>,
    format: Option<CompiledFormat>,
    no_dismiss: bool,
    cycles: u32,
    result_file: Option<PathBuf>,
}

fn parse_anchor(raw: &str) -> Result<PhysicalRect, String> {
    let invalid = |why: &str| format!("Invalid --anchor '{raw}': {why}");
    let numbers = raw
        .split(',')
        .map(|part| part.trim().parse::<i32>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| invalid("expected integers"))?;
    let [left, top, width, height] = numbers[..] else {
        return Err(invalid("expected left,top,width,height"));
    };
    PhysicalRect::new(left, top, width, height).map_err(|error| invalid(&error.to_string()))
}

fn parse_today(raw: &str) -> Result<Date, String> {
    let parse = || {
        let mut parts = raw.split('-');
        let year = parts.next()?.parse().ok()?;
        let month = Month::try_from(parts.next()?.parse::<u8>().ok()?).ok()?;
        let day = parts.next()?.parse().ok()?;
        parts.next().is_none().then_some(())?;
        Date::from_calendar_date(year, month, day).ok()
    };
    parse()
        .filter(|date| is_in_range(*date))
        .ok_or_else(|| format!("Invalid or out-of-range --today '{raw}': expected YYYY-MM-DD"))
}

fn parse_args<I, S>(args: I) -> Result<Options, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        let flag = flag.as_ref();
        let mut value = || {
            args.next()
                .map(|value| value.as_ref().to_owned())
                .ok_or_else(|| format!("Missing value for {flag}"))
        };
        match flag {
            "--theme" => {
                options.theme = match value()?.as_str() {
                    "light" => ThemeArg::Light,
                    "dark" => ThemeArg::Dark,
                    other => return Err(format!("Invalid --theme '{other}': light or dark")),
                };
            }
            "--anchor" => options.anchor = Some(parse_anchor(&value()?)?),
            "--today" => options.today = Some(parse_today(&value()?)?),
            "--format" => {
                let raw = value()?.replace("\\n", "\n");
                options.format = Some(
                    CompiledFormat::parse(&raw)
                        .map_err(|error| format!("Invalid --format '{raw}': {error}"))?,
                );
            }
            "--no-dismiss" => options.no_dismiss = true,
            "--cycles" => {
                let raw = value()?;
                options.cycles = raw
                    .parse()
                    .map_err(|_| format!("Invalid --cycles '{raw}': expected a count"))?;
            }
            "--result-file" => options.result_file = Some(PathBuf::from(value()?)),
            other => return Err(format!("Unknown argument '{other}'")),
        }
    }
    Ok(options)
}

fn result_line(selected: Date) -> String {
    format!(
        "selected={:04}-{:02}-{:02}\n",
        selected.year(),
        u8::from(selected.month()),
        selected.day()
    )
}

#[cfg(not(windows))]
fn main() {
    eprintln!("calendar_popup requires Windows");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn run() -> Result<(), Box<dyn std::error::Error>> {
    use clock_core::Preferences;
    use clock_windows::{
        calendar::{CalendarColors, CalendarPopup, default_anchor},
        clock_time::local_now,
        render::Renderer,
    };
    /// How long each pop-up of `--cycles` stays open.
    const CYCLE_OPEN: std::time::Duration = std::time::Duration::from_millis(100);

    let options = parse_args(std::env::args().skip(1))?;
    let colors = match options.theme {
        ThemeArg::Light => CalendarColors::LIGHT,
        ThemeArg::Dark => CalendarColors::DARK,
    };
    let anchor = match options.anchor {
        Some(anchor) => anchor,
        None => default_anchor()?,
    };
    let today = options.today.unwrap_or_else(|| local_now().date());
    let format = match options.format {
        Some(format) => format,
        None => CompiledFormat::parse(&Preferences::default().format)?,
    };
    let renderer = Renderer::new()?;

    if options.cycles > 0 {
        // One warm-up cycle, then `cycles` more to compare resources against.
        for _ in 0..=options.cycles {
            CalendarPopup::open_with_dismiss(&renderer, anchor, today, colors, &format, false)?
                .run_for(&renderer, CYCLE_OPEN)?;
        }
        // Stay alive with no pop-up, and the renderer the app would keep, until
        // the harness has measured and ends the process.
        loop {
            std::thread::park();
        }
    }

    let dismiss = !options.no_dismiss;
    let mut popup =
        CalendarPopup::open_with_dismiss(&renderer, anchor, today, colors, &format, dismiss)?;
    popup.run_until_closed(&renderer)?;
    let selected = popup.state().selected();
    drop(popup);
    match options.result_file {
        Some(path) => std::fs::write(path, result_line(selected))?,
        None => print!("{}", result_line(selected)),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_flag() {
        assert_eq!(parse_args::<[&str; 0], _>([]), Ok(Options::default()));
        assert_eq!(
            parse_args([
                "--theme",
                "light",
                "--anchor",
                "-200,1032,76,48",
                "--today",
                "2026-12-27",
                "--format",
                "%A\\n%Y",
                "--no-dismiss",
                "--cycles",
                "5",
                "--result-file",
                "out.txt",
            ]),
            Ok(Options {
                theme: ThemeArg::Light,
                anchor: Some(PhysicalRect::new(-200, 1032, 76, 48).unwrap()),
                today: Some(Date::from_calendar_date(2026, Month::December, 27).unwrap()),
                format: Some(CompiledFormat::parse("%A\n%Y").unwrap()),
                no_dismiss: true,
                cycles: 5,
                result_file: Some("out.txt".into()),
            })
        );
    }

    #[test]
    fn rejects_bad_values_and_formats_the_result() {
        for args in [
            &["--theme", "auto"][..],
            &["--anchor", "0,0,0,48"],
            &["--anchor", "1,2,3"],
            &["--today", "2025-02-29"],
            &["--today", "1800-01-01"],
            &["--format", "%Q"],
            &["--cycles", "-1"],
            &["--result-file"],
            &["--unknown"],
        ] {
            assert!(parse_args(args).is_err(), "{args:?}");
        }
        let day = Date::from_calendar_date(2027, Month::January, 1).unwrap();
        assert_eq!(result_line(day), "selected=2027-01-01\n");
    }
}
