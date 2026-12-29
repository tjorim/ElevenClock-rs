# SlickClock

A clock on the Windows 11 taskbar and a command bar, in one program. It combines two libraries:

- [ElevenClock-rs](https://github.com/tjorim/ElevenClock-rs) for the clock and calendar
- [Blurt](https://github.com/tjorim/blurt) for the command bar and notes

SlickClock is an independent project. It is not affiliated with or endorsed by SlickRun or ElevenClock.

Its tray icon has one menu for both, with a switch for each:

- **Taskbar clock.** Off gives you the normal Windows clock.
- **Command bar.** Off removes the bar, its hotkeys and Jot. Your words and notes stay.

A switch works at once and is remembered. A feature that is off is not running.

**Early days:** each part still has its own settings, under its own name. It has only been tried under Wine,
where the taskbar clock cannot be seen. See [PLAN.md](PLAN.md).

## How it works

`src/app.rs` owns the tray icon and runs each part on a thread of its own, new every time it is turned on.
`src/model.rs` decides what starts and stops. Quitting from inside either part quits SlickClock.

Starting SlickClock again passes the line to the bar of the copy that is running:
`slickclock.exe np C:\notes.txt`. The switches are kept in `%APPDATA%\SlickClock\slickclock.ini`.

Everything else is shared with ElevenClock-rs and Blurt. If one of them is running on its own, SlickClock
leaves that part to it and says so.

## Build

On Windows: `cargo build --release`

From Linux:

    sudo apt-get install mingw-w64
    rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu

Blurt is private, so git must be able to sign in to GitHub over SSH. Both libraries are pinned to a commit
in `Cargo.toml`.
