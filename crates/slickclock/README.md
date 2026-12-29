# SlickClock

A clock on the Windows 11 taskbar and a command bar, in one program. It is made of two parts:

- [ElevenClock-rs](https://github.com/tjorim/ElevenClock-rs) for the clock and calendar
- [Blurt](crates/blurt/README.md) for the command bar and notes. It is in this repository, in `crates/blurt`.

SlickClock is an independent project. It is not affiliated with or endorsed by SlickRun or ElevenClock.

Its tray icon has one menu for both, with a switch for each:

- **Taskbar clock.** Off gives you the normal Windows clock.
- **Command bar.** Off removes the bar, its hotkeys and Jot. Your words and notes stay.

A switch works at once and is remembered. A feature that is off is not running.

**Settings** in that menu opens one window, also when the clock is off. The clock's own pages come first, starting
with its switch. **Command bar**, **Words** and **Notes** follow, and save what you change as you go.
`setup` and `add` in the bar open the Words page, and `cal` opens the clock's calendar, also when the clock is off.
**General** has the switch to start SlickClock at sign-in.

**Early days:** SlickClock has only been tried under Wine, where the taskbar clock cannot be seen. See [PLAN.md](PLAN.md).

## How it works

`src/app.rs` owns the tray icon and runs each part on a thread of its own, new every time it is turned on.
`src/model.rs` decides what starts and stops. Quitting from inside either part quits SlickClock.
`src/settings.rs` adds those three pages and the clock's switch to the settings window, and `src/words.rs` is the
word being edited. The window itself is the clock's, and runs on the clock's thread, so that thread also runs while Settings is open with the clock off.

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

ElevenClock-rs is pinned to a commit in `Cargo.toml`.

Blurt can still be built as a program of its own: add `-p blurt`. `cargo test --workspace` tests both.
