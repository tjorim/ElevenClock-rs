# SlickClock

A clock on the Windows 11 taskbar and a command bar, in one program. It combines two libraries:

- [ElevenClock-rs](https://github.com/tjorim/ElevenClock-rs) for the clock and calendar
- [Blurt](https://github.com/tjorim/blurt) for the command bar and notes

SlickClock is an independent project. It is not affiliated with or endorsed by SlickRun or ElevenClock.

**Early days:** both parts run side by side and stop together, but still look and act like two programs.
It has only been tried under Wine, where the taskbar clock cannot be seen. See [PLAN.md](PLAN.md).

## How it works

The clock runs on the main thread and the command bar on a second one (`src/app.rs`). Quitting either
stops both. Starting SlickClock again passes the line to the copy that is running:
`slickclock.exe np C:\notes.txt`.

It shares its settings, words and notes with ElevenClock-rs and Blurt, and will not start while either is
running on its own.

## Build

On Windows: `cargo build --release`

From Linux:

    sudo apt-get install mingw-w64
    rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu

Blurt is private, so git must be able to sign in to GitHub over SSH. Both libraries are pinned to a commit
in `Cargo.toml`.
