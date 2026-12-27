//! Development example: opens the new, self-drawn Settings window without the
//! app, for desktop tests, measurement and screenshots. It keeps the
//! preferences in memory, so nothing is read or saved, and it is never part of
//! `elevenclock-rs.exe`.
//!
//! ```text
//! cargo run -p clock-app --example settings_window --locked -- [OPTIONS]
//!
//! --format FORMAT      Start with this format; `\n` starts a new line
//! --size POINTS        Start with this maximum font size
//! --saved NAME=FORMAT  Offer this as a saved clock (may be repeated)
//! --damaged            Act as if the saved preferences were damaged
//! --result-file PATH   Append what was applied, and how the window ended, here
//!                      instead of stdout
//! --wait               Behave like the app before Settings is asked for: open
//!                      on a line from stdin, and after the window has closed
//!                      stay until a second line
//! ```
//!
//! The window title is `ElevenClock-rs Settings`. The DPI-v2 manifest comes from
//! `build.rs`.
#![cfg_attr(windows, windows_subsystem = "windows")]
// Only the argument parser and its tests are built on other hosts.
#![cfg_attr(not(windows), allow(dead_code))]
#![forbid(unsafe_code)]

use std::path::PathBuf;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Options {
    format: Option<String>,
    size: Option<String>,
    saved: Vec<(String, String)>,
    damaged: bool,
    result_file: Option<PathBuf>,
    wait: bool,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(name) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("{name} requires a value"))
        };
        match name.as_str() {
            "--format" => options.format = Some(value()?.replace("\\n", "\n")),
            "--size" => options.size = Some(value()?),
            "--saved" => {
                let raw = value()?;
                let (name, format) = raw
                    .split_once('=')
                    .ok_or_else(|| format!("Invalid --saved '{raw}': expected NAME=FORMAT"))?;
                options
                    .saved
                    .push((name.to_owned(), format.replace("\\n", "\n")));
            }
            "--damaged" => options.damaged = true,
            "--result-file" => options.result_file = Some(PathBuf::from(value()?)),
            "--wait" => options.wait = true,
            other => return Err(format!("Unknown argument '{other}'")),
        }
    }
    Ok(options)
}

#[cfg(not(windows))]
fn main() {
    eprintln!("settings_window requires Windows");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    if let Err(error) = app::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod app {
    use super::Options;
    use clock_core::{
        CompiledFormat, Preferences, TextStyle, ValidatedPreferences, template::ClockTemplate,
    };
    use clock_windows::{
        preferences_store::{
            MemoryPreferencesStore, PreferenceSession, PreferencesStore, StoreError,
            StoredPreferences,
        },
        render::{Fit, PixelSize, Renderer, WorstCase, font_families, font_family_exists},
        settings_model::{FitProblem, FitQuery, LayoutCheck, SettingsController},
        settings_window::{
            SettingsWindow, idle_like_the_app, preview_taskbar,
            session::{Host, PreviewTaskbar},
        },
        templates::SavedTemplate,
    };
    use std::{io::Write, path::PathBuf};
    use time::OffsetDateTime;

    /// In memory; `damaged` behaves like a preferences file that cannot be read.
    struct Store {
        memory: MemoryPreferencesStore,
        damaged: bool,
    }
    impl PreferencesStore for Store {
        fn load(&self) -> Result<StoredPreferences, StoreError> {
            if self.damaged {
                Err(StoreError::DamagedData)
            } else {
                self.memory.load()
            }
        }
        fn save(&mut self, value: &StoredPreferences) -> Result<(), StoreError> {
            self.memory.save(value)
        }
        fn preserve_for_recovery(&mut self) -> Result<(), StoreError> {
            self.damaged = false;
            Ok(())
        }
    }

    struct Report(Option<PathBuf>);
    impl Report {
        fn line(&self, line: &str) {
            // A report that cannot be written fails the test that reads it.
            let _ = match &self.0 {
                Some(path) => std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .and_then(|mut file| writeln!(file, "{line}")),
                None => writeln!(std::io::stdout(), "{line}"),
            };
        }
    }

    struct Fake {
        renderer: Renderer,
        saved: Vec<SavedTemplate>,
        report: Report,
    }
    impl LayoutCheck for Fake {
        /// Against a slot of the Windows clock's usual size.
        fn check(
            &mut self,
            format: &CompiledFormat,
            font_pt: u8,
            style: TextStyle,
            family: Option<&str>,
            query: FitQuery,
            now: OffsetDateTime,
        ) -> Vec<FitProblem> {
            let Ok(current) = format.render(now) else {
                return Vec::new();
            };
            let region = PixelSize {
                width: 80 + i32::from(query.extra_width_dip),
                height: 48,
            };
            let fit = self.renderer.plan_fit_for(
                family,
                &current,
                &WorstCase::for_format(format),
                region,
                96,
                font_pt,
                style,
            );
            match fit {
                Ok(Fit::Overflow(overflow)) => vec![FitProblem {
                    primary: true,
                    overflow,
                }],
                _ => Vec::new(),
            }
        }
        fn has_font(&mut self, family: &str) -> bool {
            font_family_exists(family)
        }
    }
    impl Host for Fake {
        fn now(&mut self) -> OffsetDateTime {
            clock_windows::clock_time::local_now()
        }
        fn font_families(&mut self) -> Vec<String> {
            font_families()
        }
        fn saved_clocks(&mut self) -> Vec<SavedTemplate> {
            self.saved.clone()
        }
        fn preview_taskbar(&mut self) -> PreviewTaskbar {
            preview_taskbar()
        }
        fn applied(&mut self, preferences: ValidatedPreferences) {
            let p = preferences.draft();
            let color = |c: Option<clock_core::FontColor>| {
                c.map_or_else(
                    || "none".to_owned(),
                    |c| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b),
                )
            };
            self.report.line(&format!(
                "applied format={} size={} family={} bold={} italic={} align={:?} text={} background={}",
                p.format.replace('\n', "\\n"),
                p.font_size_pt,
                p.font_family.as_deref().unwrap_or("system"),
                p.text_style.bold,
                p.text_style.italic,
                p.text_style.alignment,
                color(p.font_color),
                color(p.background_color),
            ));
        }
        fn exit(&mut self) {
            self.report.line("exit");
        }
    }

    pub fn run() -> Result<(), String> {
        let options: Options = super::parse(std::env::args().skip(1))?;
        let saved = options
            .saved
            .iter()
            .map(|(name, format)| {
                let template = ClockTemplate::new(format, 9)
                    .map_err(|error| format!("--saved {name}: {error}"))?;
                Ok(SavedTemplate {
                    name: name.clone(),
                    link: template.share_link(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let store = Store {
            memory: MemoryPreferencesStore::default(),
            damaged: options.damaged,
        };
        // Saved before the window opens, which starts from what is saved.
        let mut preferences = PreferenceSession::open(store);
        if options.format.is_some() || options.size.is_some() {
            let mut start = Preferences::default();
            if let Some(format) = &options.format {
                start.format.clone_from(format);
            }
            if let Some(size) = &options.size {
                start.font_size_pt = size
                    .parse()
                    .map_err(|_| format!("Invalid --size '{size}'"))?;
            }
            preferences
                .apply(start)
                .map_err(|error| format!("--format or --size: {error}"))?;
        }
        let controller = SettingsController::new(preferences);
        let host = Fake {
            renderer: Renderer::new().map_err(|error| error.to_string())?,
            saved,
            report: Report(options.result_file.clone()),
        };
        let wait = || {
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
        };
        let _baseline = if options.wait {
            let baseline = idle_like_the_app().map_err(|error| error.to_string())?;
            host.report.line("ready");
            wait();
            Some(baseline)
        } else {
            None
        };
        let mut window =
            SettingsWindow::open(controller, host).map_err(|error| error.to_string())?;
        window
            .run_until_closed()
            .map_err(|error| error.to_string())?;
        drop(window);
        Report(options.result_file).line("closed");
        if options.wait {
            wait();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Options, String> {
        parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn options_are_read_and_mistakes_are_named() {
        let options = parsed(&[
            "--format",
            "%H\\n%d",
            "--saved",
            "Work=%A %d",
            "--damaged",
            "--wait",
        ])
        .unwrap();
        assert_eq!(options.format.as_deref(), Some("%H\n%d"));
        assert_eq!(options.saved, [("Work".to_owned(), "%A %d".to_owned())]);
        assert!(options.damaged && options.wait);
        assert!(parsed(&["--size"]).is_err());
        assert!(parsed(&["--saved", "Work"]).is_err());
        assert!(parsed(&["--what"]).is_err());
    }
}
