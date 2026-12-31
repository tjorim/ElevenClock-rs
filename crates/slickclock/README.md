# SlickClock

SlickClock combines the [ElevenClock-rs](../../README.md) taskbar clock and calendar
with the [Blurt](../blurt/README.md) command bar and Notes in one Windows 11 program.
It is independent of the original ElevenClock and SlickRun projects.

## Getting started

The welcome guide walks you through setup in five steps. Choose **Maybe later** to
see it next time you open SlickClock. The guide stays closed at sign-in. You can
reopen it from **Settings > General**, where you can also turn on startup at sign-in.

The tray menu remembers two independent switches.

- **Taskbar clock** turns the custom clock on or off. With it off, Windows shows its
  normal clock. You can still open Settings and use `cal` in the bar for the calendar.
- **Command bar** controls the bar, its hotkeys and Notes. Turning it off keeps your
  words and notes.

Open **Settings** from the tray even when both switches are off. The **Command bar**,
**Words** and **Notes** pages save changes as you go. Type `setup` in the bar to open
its settings or `add` to create a word. **Help** covers both the clock and the bar.

See the [changelog](../../CHANGELOG.md#slickclock) for completed work and the [roadmap](../../PLAN.md) for future plans.

## Downloads and support

Successful [Rust CI runs on main](https://github.com/tjorim/ElevenClock-rs/actions/workflows/rust-ci.yml?query=branch%3Amain+event%3Apush+is%3Asuccess)
include a `slickclock-dev-x64` development artifact while it is retained. The
[original SlickClock releases](https://github.com/tjorim/slickclock/releases) contain
earlier versions. SlickClock has its own startup registration and ships as a standalone
executable. The ElevenClock-rs release and update feed are for the standalone clock.

[Report a problem with SlickClock](https://github.com/tjorim/ElevenClock-rs/issues/new?template=command-bar.yml).

## Running alongside the other apps

If ElevenClock-rs is already running, SlickClock leaves the clock to it and tells you.
Both apps use the same clock settings.

Only one command bar runs at a time. Use `blurt.exe np` to send a command to
the open bar, whether Blurt or SlickClock owns it. If SlickClock is already running,
you can also send it a command with `slickclock.exe np C:\notes.txt`.

## Your files

SlickClock and Blurt share these files in `%APPDATA%\SlickClock` by default.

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

To cross-compile from Linux with MinGW, run the following commands.

    sudo apt-get install mingw-w64
    rustup target add x86_64-pc-windows-gnu
    cargo build --locked --profile small --target x86_64-pc-windows-gnu -p slickclock

Run `cargo test --locked -p slickclock -p blurt` to test both applications.

## License

SlickClock and Blurt are licensed under the [Apache License 2.0](../../LICENSE), as is ElevenClock-rs.
