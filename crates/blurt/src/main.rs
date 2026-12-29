#![windows_subsystem = "windows"]
#[cfg(windows)]
fn main() {
    let line = blurt::win::command_line();
    if !blurt::win::hand_over(&line) { blurt::win::run(&line, true); }
}

#[cfg(not(windows))]
fn main() { eprintln!("Blurt's window is Windows-only. Build with --target x86_64-pc-windows-gnu.") }
