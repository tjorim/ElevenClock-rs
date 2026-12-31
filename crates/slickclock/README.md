# SlickClock

A clock on the Windows 11 taskbar and a command bar, in one program. It is made of two parts:

- [ElevenClock-rs](../../README.md) for the clock and calendar
- [Blurt](../blurt/README.md) for the command bar and notes. You can also build Blurt on its own.

SlickClock is an independent project. It is not affiliated with or endorsed by SlickRun or ElevenClock.

Its tray icon has one menu for both, with a switch for each:

- **Taskbar clock.** Off gives you the normal Windows clock.
- **Command bar.** Off removes the bar, its hotkeys and the notes window. Your words and notes stay.

A switch works at once and is remembered. A feature that is off is not running.

**Settings** in that menu opens one window, also when the clock is off. The clock's own pages come first, starting
with its switch. **Command bar**, **Words** and **Notes** follow, and save what you change as you go. **Help** explains the clock, the
command bar and the notes.
`setup` in the bar opens the Command bar page, `add` a new word, and `cal` opens the clock's calendar, also when the clock is off.
**General** has the switch to start SlickClock at sign-in.

The first start opens a **welcome guide** that sets up the clock and the bar in five steps. "Maybe later" asks again at
the next start, and a start at sign-in never opens it. The General page can open it again.

See the [changelog](../../CHANGELOG.md#slickclock) for completed work and the [roadmap](../../PLAN.md) for future plans.

## Downloads and support

Successful [Rust CI runs on main](https://github.com/tjorim/ElevenClock-rs/actions/workflows/rust-ci.yml?query=branch%3Amain+event%3Apush+is%3Asuccess)
include a `slickclock-dev-x64` development artifact while it is retained. The
[original SlickClock releases](https://github.com/tjorim/slickclock/releases) contain
earlier versions. SlickClock has its own startup registration and ships as a standalone
executable. The ElevenClock-rs release and update feed are for the standalone clock.

[Report a problem with SlickClock](https://github.com/tjorim/ElevenClock-rs/issues/new?template=command-bar.yml).

## How it works

`src/app.rs` owns the tray icon and runs each part on a thread of its own, new every time it is turned on.
`src/model.rs` decides what starts and stops. Quitting from inside either part quits SlickClock.
`src/settings.rs` adds those four pages, the clock's switch and the welcome guide to the settings window, and `src/words.rs` is the
word being edited. `src/help.rs` has the text of the Help page. The window itself is the clock's, and runs on the clock's thread, so that thread also runs while Settings is open with the clock off.

Starting SlickClock again passes the line to the bar of the copy that is running:
`slickclock.exe np C:\notes.txt`.

ElevenClock-rs can still run on its own, with the same clock settings. If it is already running,
SlickClock leaves the clock to it and says so.

## Your files

Everything except the clock's settings is in `%APPDATA%\SlickClock`:

| File | What |
| --- | --- |
| `settings.json` | The switches, the options of the command bar and notes, and where the bar and the notes window are |
| `words.json` | Your words |
| `words-backup.qrs` | Your words before the last import, or before the first change since SlickClock started. You can import it. |
| `notes.txt` | Your notes, unless you chose another file, such as one in a synced folder |
| `history.txt` | What you typed in the bar |

Change them in the program, not by hand. Words can be exported to and imported from `.qrs` word packs.
A file that SlickClock cannot read is never overwritten.

The first start of version 0.3 or later copies what Blurt and older versions had, from `%APPDATA%\Blurt` and
`slickclock.ini`. The old files stay as they are, and are not used again. The clock keeps its settings in
`%LOCALAPPDATA%\ElevenClock-rs`, also when it runs on its own.

## Build

From the workspace root on Windows, run `cargo build --locked --profile small -p slickclock`.
Add `-p blurt` to build both executables in `target/small`. SlickClock uses the clock and
command bar from this workspace. A plain `cargo build --locked` builds ElevenClock-rs alone.

Blurt shares its settings, words, notes and history with SlickClock. Only one command bar runs at a time.
If either program already has a bar open, running `blurt.exe` sends the command to that bar.

From Linux:

    sudo apt-get install mingw-w64
    rustup target add x86_64-pc-windows-gnu
    cargo build --locked --profile small --target x86_64-pc-windows-gnu -p slickclock

Run `cargo test --locked -p slickclock -p blurt` to test both applications.

## Licence

SlickClock and Blurt are licensed under the [Apache License 2.0](../../LICENSE), as is ElevenClock-rs.
