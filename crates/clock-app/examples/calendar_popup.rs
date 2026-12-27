//! Development-only proof of concept for the calendar pop-up (#239/#242).
//!
//! Opens the native calendar pop-up beside a supplied or default anchor
//! rectangle with a light or dark color set. Never linked into or shipped with
//! `elevenclock-rs.exe`.
use clock_core::{PhysicalRect, calendar::date_from_ymd};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ThemeArg {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Options {
    theme: ThemeArg,
    anchor: Option<PhysicalRect>,
    today: Option<(i32, u8, u8)>,
    help: bool,
}

const USAGE: &str = "\
Development example: calendar_popup

Usage:
  cargo run -p clock-app --example calendar_popup --locked -- [OPTIONS]

Options:
  --theme <light|dark>             Color set to draw with (default: dark)
  --anchor <left,top,width,height> Anchor rectangle in physical pixels
                                   (default: bottom-right of primary taskbar)
  --today <YYYY-MM-DD>             Override today's date (default: local date)
  -h, --help                       Show this help text";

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
    let left = parse_i32(parts[0])?;
    let top = parse_i32(parts[1])?;
    let width = parse_i32(parts[2])?;
    let height = parse_i32(parts[3])?;
    PhysicalRect::new(left, top, width, height)
        .map_err(|err| format!("Invalid --anchor '{raw}': {err}"))
}

fn parse_today(raw: &str) -> Result<(i32, u8, u8), String> {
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
    if date_from_ymd(year, month, day).is_none() {
        return Err(format!("Out-of-range or invalid date in --today '{raw}'"));
    }
    Ok((year, month, day))
}

fn parse_args<I, S>(args: I) -> Result<Options, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut options = Options {
        theme: ThemeArg::Dark,
        anchor: None,
        today: None,
        help: false,
    };
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_ref() {
            "-h" | "--help" => {
                options.help = true;
                return Ok(options);
            }
            "--theme" => {
                let value = iter.next().ok_or_else(|| {
                    "Missing value for --theme (expected light or dark)".to_owned()
                })?;
                options.theme = match value.as_ref() {
                    "light" => ThemeArg::Light,
                    "dark" => ThemeArg::Dark,
                    other => {
                        return Err(format!(
                            "Invalid --theme '{other}': expected 'light' or 'dark'"
                        ));
                    }
                };
            }
            "--anchor" => {
                let value = iter.next().ok_or_else(|| {
                    "Missing value for --anchor (expected left,top,width,height)".to_owned()
                })?;
                options.anchor = Some(parse_anchor(value.as_ref())?);
            }
            "--today" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Missing value for --today (expected YYYY-MM-DD)".to_owned())?;
                options.today = Some(parse_today(value.as_ref())?);
            }
            other => {
                return Err(format!("Unknown argument '{other}'\n\n{USAGE}"));
            }
        }
    }
    Ok(options)
}

#[cfg(not(windows))]
fn main() {
    match parse_args(std::env::args().skip(1)) {
        Ok(options) if options.help => {
            println!("{USAGE}");
        }
        Ok(_) => {
            eprintln!("calendar_popup requires an interactive Windows desktop.");
            std::process::exit(1);
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    }
}

#[cfg(windows)]
fn main() {
    if let Err(error) = native_main::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod native_main {
    use super::{ThemeArg, USAGE, parse_args};
    use clock_core::calendar::date_from_ymd;
    use clock_windows::{
        calendar::{CalendarPopup, CalendarTheme, default_anchor},
        clock_time::local_now,
        render::Renderer,
    };

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let options = parse_args(std::env::args().skip(1))?;
        if options.help {
            println!("{USAGE}");
            return Ok(());
        }
        let theme = match options.theme {
            ThemeArg::Light => CalendarTheme::Light,
            ThemeArg::Dark => CalendarTheme::Dark,
        };
        let anchor = match options.anchor {
            Some(rect) => rect,
            None => default_anchor()?,
        };
        let today = match options.today {
            Some((y, m, d)) => date_from_ymd(y, m, d).ok_or("Invalid --today date")?,
            None => local_now().date(),
        };

        let renderer = Renderer::new()?;
        let mut popup = CalendarPopup::open(&renderer, anchor, today, theme.colors())?;
        let bounds = popup.bounds();
        eprintln!(
            "Opened calendar pop-up ({:?}, {} DPI, focused={}) at ({}, {}, {}x{}) beside anchor ({}, {}, {}x{})",
            theme,
            popup.dpi(),
            popup.focused(),
            bounds.left(),
            bounds.top(),
            bounds.width(),
            bounds.height(),
            anchor.left(),
            anchor.top(),
            anchor.width(),
            anchor.height(),
        );
        popup.run_until_closed(&renderer)?;

        let selected = popup.state().selected();
        let iso = popup.state().rule().week_number(selected);
        println!(
            "Closed (selected: {:04}-{:02}-{:02}, ISO {:04}-W{:02})",
            selected.year(),
            u8::from(selected.month()),
            selected.day(),
            iso.year,
            iso.week,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_defaults_theme_negative_anchor_and_today() {
        let defaults = parse_args::<[&str; 0], _>([]).unwrap();
        assert_eq!(defaults.theme, ThemeArg::Dark);
        assert_eq!(defaults.anchor, None);
        assert_eq!(defaults.today, None);
        assert!(!defaults.help);

        let parsed = parse_args([
            "--theme",
            "light",
            "--anchor",
            "-200,1032,76,48",
            "--today",
            "2026-12-31",
        ])
        .unwrap();
        assert_eq!(parsed.theme, ThemeArg::Light);
        assert_eq!(
            parsed.anchor,
            Some(PhysicalRect::new(-200, 1032, 76, 48).unwrap())
        );
        assert_eq!(parsed.today, Some((2026, 12, 31)));

        let help = parse_args(["--help"]).unwrap();
        assert!(help.help);
    }

    #[test]
    fn rejects_invalid_arguments() {
        assert!(parse_args(["--theme", "neon"]).is_err());
        assert!(parse_args(["--anchor", "0,0,0,48"]).is_err());
        assert!(parse_args(["--anchor", "1,2,3"]).is_err());
        assert!(parse_args(["--today", "2025-02-29"]).is_err());
        assert!(parse_args(["--today", "1800-01-01"]).is_err());
        assert!(parse_args(["--bogus"]).is_err());
    }
}
