#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    blurt::win::standalone()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Blurt is a Windows program. Build with --target x86_64-pc-windows-gnu.");
}
