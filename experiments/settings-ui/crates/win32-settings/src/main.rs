//! Baseline Date and time page using the same Win32 control kinds as current Settings.
//! Separate process; never reads or writes real preferences.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod native;

fn main() {
    let options = exp_model::LaunchOptions::from_env();
    native::run(options);
}
