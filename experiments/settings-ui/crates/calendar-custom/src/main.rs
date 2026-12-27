//! Custom DirectWrite/Direct2D calendar pop-up comparison binary.
//!
//! Thin wrapper around `clock_windows::calendar::CalendarPopup`. Sets the
//! per-monitor-v2 DPI awareness context because this experiment binary has no
//! embedded application manifest.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("calendar-custom requires Windows");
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
    use clock_windows::{
        bindings::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        calendar::{CalendarColors, CalendarPopup, default_anchor},
        clock_time::local_now,
        render::Renderer,
    };
    use exp_model::popup::{CYCLE_OPEN_DURATION, CalendarPopupOptions, PopupTheme};
    use std::time::Duration;

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: first Win32 call in a process with no embedded DPI manifest.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        let options = CalendarPopupOptions::from_env()?;
        let colors = match options.theme {
            PopupTheme::Light => CalendarColors::LIGHT,
            PopupTheme::Dark => CalendarColors::DARK,
        };
        let anchor = match options.anchor {
            Some(rect) => rect,
            None => default_anchor()?,
        };
        let today = options.today.unwrap_or_else(|| local_now().date());
        let renderer = Renderer::new()?;

        if options.cycles > 0 {
            for _ in 0..=options.cycles {
                let mut popup =
                    CalendarPopup::open_with_dismiss(&renderer, anchor, today, colors, false)?;
                popup.run_for(&renderer, CYCLE_OPEN_DURATION)?;
                drop(popup);
            }
            // Keep the process alive with no pop-up window (and the shared Renderer
            // still alive, as in the host app) until the harness terminates it.
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }

        let mut popup = CalendarPopup::open_with_dismiss(
            &renderer,
            anchor,
            today,
            colors,
            !options.no_dismiss,
        )?;
        popup.run_until_closed(&renderer)?;
        let selected = popup.state().selected();
        drop(popup);
        options.write_result(selected)?;
        Ok(())
    }
}
