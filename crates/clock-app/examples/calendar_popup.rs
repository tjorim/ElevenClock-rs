//! Development example: opens the calendar pop-up without the clock, for
//! desktop tests and screenshots. Never part of `elevenclock-rs.exe`.
//!
//! ```text
//! cargo run -p clock-app --example calendar_popup --locked -- [OPTIONS]
//!
//! --theme light|dark|harbor|paper|forest|plum
//!                                  Color set (default: dark)
//! --theme-file PATH                Draw with this theme file, read as the app reads
//!                                  one; a file it cannot use leaves `--theme`
//! --anchor left,top,width,height   Rectangle to open beside, in physical pixels
//!                                  (default: bottom right of the primary display)
//! --today YYYY-MM-DD               Date to treat as today (default: local date)
//! --format FORMAT                  Clock format for the selected day; `\n` starts
//!                                  a new line (default: the app's default)
//! --spacing compact|comfortable|large
//!                                  Spacing (default: comfortable); a smaller one
//!                                  is used where it does not fit beside the anchor
//! --view month|continuous|stacked|side-by-side
//!                                  Which days are shown (default: month); one month
//!                                  where another view does not fit
//! --hide-week-numbers              Leave out the week-number column
//! --hide-today                     Leave out the Today button
//! --hide-selected-day              Leave out the selected day and its Copy button
//! --apply-after MS                 Start with the default layout and switch to the
//!                                  one above after this long, as applying Settings
//!                                  does while the calendar is open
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

use clock_core::{
    BuiltInTheme, CalendarOptions, CalendarSpacing, CalendarView, CompiledFormat, PhysicalRect,
    ThemeFileName, calendar::is_in_range,
};
use std::path::PathBuf;
use time::{Date, Month};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ThemeArg {
    Light,
    #[default]
    Dark,
    BuiltIn(BuiltInTheme),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Options {
    theme: ThemeArg,
    theme_file: Option<(PathBuf, ThemeFileName)>,
    anchor: Option<PhysicalRect>,
    today: Option<Date>,
    format: Option<CompiledFormat>,
    layout: CalendarOptions,
    apply_after: Option<std::time::Duration>,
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

/// The folder and file name of `--theme-file`.
fn parse_theme_file(raw: &str) -> Result<(PathBuf, ThemeFileName), String> {
    let path = PathBuf::from(raw);
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(ThemeFileName::new)
        .zip(path.parent())
        .map(|(name, folder)| (folder.to_owned(), name))
        .ok_or_else(|| format!("Invalid --theme-file '{raw}'"))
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
                    other => ThemeArg::BuiltIn(
                        BuiltInTheme::ALL
                            .into_iter()
                            .find(|theme| theme.id() == other)
                            .ok_or_else(|| format!("Unknown --theme '{other}'"))?,
                    ),
                };
            }
            "--theme-file" => options.theme_file = Some(parse_theme_file(&value()?)?),
            "--anchor" => options.anchor = Some(parse_anchor(&value()?)?),
            "--today" => options.today = Some(parse_today(&value()?)?),
            "--format" => {
                let raw = value()?.replace("\\n", "\n");
                options.format = Some(
                    CompiledFormat::parse(&raw)
                        .map_err(|error| format!("Invalid --format '{raw}': {error}"))?,
                );
            }
            "--spacing" => {
                options.layout.spacing = match value()?.as_str() {
                    "compact" => CalendarSpacing::Compact,
                    "comfortable" => CalendarSpacing::Comfortable,
                    "large" => CalendarSpacing::Large,
                    other => return Err(format!("Unknown --spacing '{other}'")),
                };
            }
            "--view" => {
                options.layout.view = match value()?.as_str() {
                    "month" => CalendarView::Month,
                    "continuous" => CalendarView::Continuous,
                    "stacked" => CalendarView::Stacked,
                    "side-by-side" => CalendarView::SideBySide,
                    other => return Err(format!("Unknown --view '{other}'")),
                };
            }
            "--hide-week-numbers" => options.layout.hide_week_numbers = true,
            "--hide-today" => options.layout.hide_today = true,
            "--hide-selected-day" => options.layout.hide_selected_day = true,
            "--apply-after" => {
                let raw = value()?;
                let milliseconds = raw
                    .parse()
                    .map_err(|_| format!("Invalid --apply-after '{raw}': expected milliseconds"))?;
                options.apply_after = Some(std::time::Duration::from_millis(milliseconds));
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
        calendar::{
            CalendarColors, CalendarPopup, default_anchor,
            themes::{self, CalendarStyle},
        },
        clock_time::local_now,
        render::Renderer,
    };
    /// How long each pop-up of `--cycles` stays open.
    const CYCLE_OPEN: std::time::Duration = std::time::Duration::from_millis(100);

    let options = parse_args(std::env::args().skip(1))?;
    let chosen = match options.theme {
        ThemeArg::Light => CalendarColors::LIGHT,
        ThemeArg::Dark => CalendarColors::DARK,
        ThemeArg::BuiltIn(theme) => themes::built_in(theme).calendar_colors(),
    };
    let style = options
        .theme_file
        .as_ref()
        .and_then(|(folder, name)| match themes::load(folder, name) {
            Ok(theme) => Some(CalendarStyle {
                colors: theme.colors.calendar_colors(),
                font: theme.font.map(Into::into),
                corner_radius: theme.corner_radius,
            }),
            Err(error) => {
                eprintln!("{}", themes::fallback_message(error));
                None
            }
        })
        .unwrap_or_else(|| chosen.into());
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
            CalendarPopup::open_with_dismiss(
                &renderer,
                anchor,
                today,
                style.clone(),
                options.layout,
                &format,
                false,
            )?
            .run_for(&renderer, CYCLE_OPEN)?;
        }
        // Stay alive with no pop-up, and the renderer the app would keep, until
        // the harness has measured and ends the process.
        loop {
            std::thread::park();
        }
    }

    let dismiss = !options.no_dismiss;
    let layout = if options.apply_after.is_some() {
        CalendarOptions::default()
    } else {
        options.layout
    };
    let mut popup = CalendarPopup::open_with_dismiss(
        &renderer,
        anchor,
        today,
        style.clone(),
        layout,
        &format,
        dismiss,
    )?;
    if let Some(after) = options.apply_after {
        // `run_for` marks the pop-up closed when its time is up, so serve the
        // window here until then.
        popup.serve_for(&renderer, after)?;
        if popup.is_open() {
            popup.update(&renderer, today, style, options.layout, &format)?;
        }
    }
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
                "--theme-file",
                "themes/a.json",
                "--anchor",
                "-200,1032,76,48",
                "--today",
                "2026-12-27",
                "--format",
                "%A\\n%Y",
                "--spacing",
                "large",
                "--view",
                "stacked",
                "--hide-week-numbers",
                "--hide-today",
                "--hide-selected-day",
                "--apply-after",
                "1500",
                "--no-dismiss",
                "--cycles",
                "5",
                "--result-file",
                "out.txt",
            ]),
            Ok(Options {
                theme: ThemeArg::Light,
                theme_file: Some((
                    PathBuf::from("themes"),
                    ThemeFileName::new("a.json").unwrap()
                )),
                anchor: Some(PhysicalRect::new(-200, 1032, 76, 48).unwrap()),
                today: Some(Date::from_calendar_date(2026, Month::December, 27).unwrap()),
                format: Some(CompiledFormat::parse("%A\n%Y").unwrap()),
                layout: CalendarOptions {
                    spacing: CalendarSpacing::Large,
                    hide_today: true,
                    hide_selected_day: true,
                    hide_week_numbers: true,
                    view: CalendarView::Stacked,
                },
                apply_after: Some(std::time::Duration::from_millis(1500)),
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
            &["--spacing", "huge"],
            &["--spacing"],
            &["--view", "three"],
            &["--compact"],
            &["--theme-file", "themes/a.txt"],
            &["--anchor", "0,0,0,48"],
            &["--anchor", "1,2,3"],
            &["--today", "2025-02-29"],
            &["--today", "1800-01-01"],
            &["--format", "%Q"],
            &["--cycles", "-1"],
            &["--apply-after", "soon"],
            &["--result-file"],
            &["--unknown"],
        ] {
            assert!(parse_args(args).is_err(), "{args:?}");
        }
        let day = Date::from_calendar_date(2027, Month::January, 1).unwrap();
        assert_eq!(result_line(day), "selected=2027-01-01\n");
    }
}
