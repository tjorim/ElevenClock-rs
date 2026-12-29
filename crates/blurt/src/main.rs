#![windows_subsystem = "windows"]
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() { win::main() }

#[cfg(not(windows))]
fn main() { eprintln!("Blurt's window is Windows-only. Build with --target x86_64-pc-windows-gnu.") }
