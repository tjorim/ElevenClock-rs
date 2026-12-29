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
//! --region LOCALE      Read Windows' day and month names for this locale, such
//!                      as nl-NL, instead of for the user's regional format
//! --damaged            Act as if the saved preferences were damaged
//! --page NAME          Open at clock, position, calendar, general or support
//! --managed            Act as a managed copy
//! --updates-off        Act as if the organization turned update checks off
//! --update-banner      Act as if the app had just been updated; the banner shows
//!                      only if this version has release notes (or with
//!                      `--features whats-new-test`)
//! --first-run          Act as the first start
//! --startup STATE      What Windows holds: off (default), on, disabled, stale
//!                      or unknown
//! --status-problem     Act as if taskbar discovery is on hold
//! --result-file PATH   Append what was applied, and how the window ended, here
//!                      instead of stdout
//! ```
//!
//! What the window asks of the app is written to the result file and nothing is
//! changed: no registry, clipboard, browser or file. The standard Windows
//! dialogs are the real ones.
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
    region: Option<String>,
    page: Option<String>,
    managed: bool,
    updates_off: bool,
    update_banner: bool,
    first_run: bool,
    startup: Option<String>,
    status_problem: bool,
    result_file: Option<PathBuf>,
}

const PAGES: [&str; 5] = ["clock", "position", "calendar", "general", "support"];
const STARTUP: [&str; 5] = ["off", "on", "disabled", "stale", "unknown"];

fn one_of(value: &str, all: &[&str]) -> Result<String, String> {
    all.contains(&value)
        .then(|| value.to_owned())
        .ok_or_else(|| format!("'{value}' is not one of {}", all.join(", ")))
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
            "--region" => options.region = Some(value()?),
            "--damaged" => options.damaged = true,
            "--page" => options.page = Some(one_of(&value()?, &PAGES)?),
            "--managed" => options.managed = true,
            "--updates-off" => options.updates_off = true,
            "--update-banner" => options.update_banner = true,
            "--first-run" => options.first_run = true,
            "--startup" => options.startup = Some(one_of(&value()?, &STARTUP)?),
            "--status-problem" => options.status_problem = true,
            "--result-file" => options.result_file = Some(PathBuf::from(value()?)),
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
        CompiledFormat, Names, Preferences, TextStyle, ThemeFileName, Times, ValidatedPreferences,
        template::ClockTemplate, theme::CustomTheme,
    };
    use clock_windows::{
        calendar::themes::{SavedTheme, Scan, ThemeError},
        date_names,
        preferences_store::{
            MemoryPreferencesStore, PreferenceSession, PreferencesStore, StoreError,
            StoredPreferences,
        },
        render::{Fit, PixelSize, Renderer, WorstCase, font_families, font_family_exists},
        runtime::Diagnostics,
        settings_model::{
            ApplyHost, FitProblem, FitQuery, LayoutCheck, SettingsController, StartupAction,
        },
        settings_window::{
            Page, SettingsWindow, preview_taskbar,
            session::{Host, Open, PreviewTaskbar},
        },
        startup::{Stale, StartupError, StartupState},
        support::{ClipboardError, Environment},
        template_protocol::Links,
        templates::SavedTemplate,
        time_zone,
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

    /// What the window asks of the app, held in memory and reported.
    struct Fake {
        renderer: Renderer,
        saved: Vec<SavedTemplate>,
        startup: Option<StartupState>,
        links: Links,
        environment: Environment,
        status_problem: bool,
        region: Option<String>,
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
            now: Times,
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
        fn second_time(&mut self, zone: &str, at: OffsetDateTime) -> Option<OffsetDateTime> {
            time_zone::time_in(zone, at)
        }
        fn date_names(&mut self) -> Names {
            date_names::read(self.region.as_deref()).map_or_else(Names::default, Names::from)
        }
    }
    /// The example writes no files.
    impl ApplyHost for Fake {
        fn save_theme(&mut self, _: &CustomTheme) -> Result<SavedTheme, ThemeError> {
            self.report.line("saved a theme");
            Ok(SavedTheme {
                file: ThemeFileName::new("example.json").ok_or(ThemeError::FileName)?,
                created: false,
            })
        }
        fn remove_theme(&mut self, _: &ThemeFileName) {}
    }
    impl Host for Fake {
        fn now(&mut self) -> OffsetDateTime {
            clock_windows::clock_time::local_now()
        }
        fn time_zones(&mut self) -> Vec<time_zone::Zone> {
            time_zone::list()
        }
        fn font_families(&mut self) -> Vec<String> {
            font_families()
        }
        fn preview_taskbar(&mut self) -> PreviewTaskbar {
            preview_taskbar()
        }
        fn saved_clocks(&mut self) -> Option<Vec<SavedTemplate>> {
            Some(self.saved.clone())
        }
        fn save_clock(&mut self, name: &str, clock: &ClockTemplate) -> Result<(), String> {
            let name = name.trim();
            if name.is_empty() {
                return Err("Enter a name for the preset.".to_owned());
            }
            self.saved
                .retain(|saved| !saved.name.eq_ignore_ascii_case(name));
            self.saved.push(SavedTemplate {
                name: name.to_owned(),
                link: clock.share_link(),
            });
            self.report.line(&format!("saved {name}"));
            Ok(())
        }
        fn delete_clock(&mut self, name: &str) -> Result<(), String> {
            self.saved.retain(|saved| saved.name != name);
            self.report.line(&format!("deleted {name}"));
            Ok(())
        }
        fn themes(&mut self) -> Scan {
            Scan::default()
        }
        fn startup_state(&mut self) -> Option<Result<StartupState, StartupError>> {
            self.startup.clone().map(Ok)
        }
        fn change_startup(&mut self, action: StartupAction) -> Result<(), StartupError> {
            self.startup = Some(match action {
                StartupAction::Disable => StartupState::Off,
                StartupAction::Enable | StartupAction::Repair => StartupState::On,
            });
            self.report.line(&format!("startup {action:?}"));
            Ok(())
        }
        fn template_links(&mut self) -> Option<Links> {
            Some(self.links)
        }
        fn set_template_links(&mut self, enabled: bool) -> Option<bool> {
            self.links = if enabled { Links::On } else { Links::Off };
            self.report.line(&format!("links {enabled}"));
            Some(true)
        }
        fn environment(&mut self) -> Environment {
            self.environment.clone()
        }
        fn diagnostics(&mut self) -> Diagnostics {
            Diagnostics {
                generation: clock_core::ShellGeneration(1),
                paused: false,
                taskbars: Vec::new(),
                last_seen: Vec::new(),
                last_discovery_failure: None,
                consecutive_failures: 0,
                discovery_disabled: self.status_problem,
                discovery_health: Default::default(),
                shell_running: true,
                discovery_pending: false,
                discovery_completed: 1,
                second_zone: Default::default(),
            }
        }
        fn recent_log(&mut self) -> Vec<String> {
            vec!["this is the example: nothing is logged".to_owned()]
        }
        fn refresh_status(&mut self) {
            self.report.line("refresh");
        }
        fn restart(&mut self) {
            self.report.line("restart");
        }
        /// The clipboard is left alone; the start of the text is reported.
        fn copy(&mut self, text: &str) -> Result<(), ClipboardError> {
            let first = text.lines().next().unwrap_or_default();
            self.report.line(&format!("copy {first}"));
            Ok(())
        }
        fn open(&mut self, what: Open) -> bool {
            self.report.line(&format!("open {what:?}"));
            true
        }
        fn check_for_updates(&mut self) -> bool {
            self.report.line("check");
            true
        }
        fn checking_for_updates(&mut self) -> bool {
            false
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
                "applied format={} size={} family={} bold={} italic={} align={:?} text={} background={} \
                 monitors={:?} left={} second={} cover={} notifications={} location={:?} pin={} \
                 width={} offset={} vertical={} click={:?} view={:?} updates={} names={} zone={} tooltip={} \
                 tooltip_format={}",
                p.format.replace('\n', "\\n"),
                p.font_size_pt,
                p.font_family.as_deref().unwrap_or("system"),
                p.text_style.bold,
                p.text_style.italic,
                p.text_style.alignment,
                color(p.font_color),
                color(p.background_color),
                p.monitors,
                p.clock_on_left,
                p.second_clock,
                p.cover_windows_clock,
                p.cover_notifications,
                p.location,
                p.pin_to_desktop,
                p.extra_width_dip,
                p.x_offset_dip,
                p.y_offset_dip,
                p.click_action,
                p.calendar_options.view,
                p.update_check_enabled,
                p.windows_date_names,
                p.second_zone.as_deref().unwrap_or("none"),
                p.tooltip,
                p.tooltip_format.replace('\n', "\\n"),
            ));
        }
        fn announcement_ended(&mut self) {
            self.report.line("announcement ended");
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
            memory: if options.update_banner {
                MemoryPreferencesStore::used_before()
            } else {
                MemoryPreferencesStore::default()
            },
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
        let mut controller = SettingsController::new(preferences);
        // An ordinary start: neither the first one nor the first after an update.
        if !options.first_run {
            controller.finish_first_run();
            if !options.update_banner {
                controller.release_notes_seen();
            }
        }
        let mut environment = Environment::unknown();
        environment.managed = options.managed;
        environment.update_policy = options.updates_off;
        let mut host = Fake {
            renderer: Renderer::new().map_err(|error| error.to_string())?,
            saved,
            startup: match options.startup.as_deref().unwrap_or("off") {
                "off" => Some(StartupState::Off),
                "on" => Some(StartupState::On),
                "disabled" => Some(StartupState::DisabledInWindows),
                "stale" => Some(StartupState::Stale(Stale::Unrecognised)),
                _ => None,
            },
            links: Links::Off,
            environment,
            status_problem: options.status_problem,
            region: options.region.clone(),
            report: Report(options.result_file.clone()),
        };
        let mut window =
            SettingsWindow::open(controller, &mut host).map_err(|(error, _)| error.to_string())?;
        if let Some(wanted) = &options.page
            && let Some(page) = Page::ALL
                .into_iter()
                .find(|page| page.title().eq_ignore_ascii_case(wanted))
        {
            window.show_page(&mut host, page, None);
        }
        window
            .run_until_closed(&mut host)
            .map_err(|error| error.to_string())?;
        drop(window);
        Report(options.result_file).line("closed");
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
        let options =
            parsed(&["--format", "%H\\n%d", "--saved", "Work=%A %d", "--damaged"]).unwrap();
        assert_eq!(options.format.as_deref(), Some("%H\n%d"));
        assert_eq!(options.saved, [("Work".to_owned(), "%A %d".to_owned())]);
        assert!(options.damaged);
        assert!(parsed(&["--size"]).is_err());
        assert!(parsed(&["--saved", "Work"]).is_err());
        assert!(parsed(&["--what"]).is_err());
        let options = parsed(&["--page", "support", "--startup", "stale"]).unwrap();
        assert_eq!(options.page.as_deref(), Some("support"));
        assert!(parsed(&["--page", "Support"]).is_err());
    }
}
