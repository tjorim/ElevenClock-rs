# Blurt

Blurt is a small floating command line for Windows, written in Rust. Run it on its own or as part of [SlickClock](../slickclock/README.md). Type a word, press Enter, and it opens
a program, folder, file or web page. It also does sums and keeps notes.

Blurt is an independent program inspired by [SlickRun](https://bayden.com/slickrun/) by Eric Lawrence.
It contains no SlickRun code or artwork and is not affiliated with it. It can import SlickRun word
packs (`.qrs`) and libraries (`.srl`).

See the [changelog](../../CHANGELOG.md#blurt) and [roadmap](../../PLAN.md).

## Standalone Blurt

Run `blurt.exe` to open the bar. On a fresh installation it stays visible and Notes are enabled.
The default shortcut is Win+Q. Try `np`, `=12*34` or `jot`. Right-click the bar for its menu.

- `setup` changes the hotkeys, idle text, visibility, pointer placement and Notes switch.
- `add` opens the word editor. You can also import or export a word pack.
- `cal` opens the Windows month control with week numbers.
- `help` shows the basic commands. `quit` closes the program that owns the bar.

Blurt starts without the taskbar clock, tray icon or SlickClock welcome guide. Both programs use
`%APPDATA%\SlickClock` and keep your existing choices. If the bar is hidden, run `blurt.exe` again
or press your configured hotkey. A second invocation such as `blurt.exe np` uses the running bar.
Close SlickClock or switch off its command bar before starting a separate Blurt session.

SlickClock provides the full settings pages and the ElevenClock-rs calendar. See its
[Help text](../slickclock/src/help.rs) for more on words, macros and keyboard shortcuts.

## Downloads and support

Successful [Rust CI runs on main](https://github.com/tjorim/ElevenClock-rs/actions/workflows/rust-ci.yml?query=branch%3Amain+event%3Apush+is%3Asuccess)
include a `blurt-dev-x64` development artifact while it is retained.
[Report a problem with Blurt](https://github.com/tjorim/ElevenClock-rs/issues/new?template=command-bar.yml).

## How this was made

Blurt's code was written from scratch to behave in a similar way to SlickRun. What SlickRun does was
learned from:

- its public help pages and changelog, and its author's blog post about it
- the readable text and the list of resources in its installer and program file
- its word pack format, using the packs it offers for download

SlickRun's machine code was not decompiled, and none of its code, icons, sounds or word packs are
included here.

## Build

From the workspace root on Windows, run `cargo build --locked --profile small -p blurt`.
The result is `target/small/blurt.exe`. Blurt runs without the clock libraries.

To cross-compile from Linux, follow the [SlickClock build instructions](../slickclock/README.md#build)
and replace `-p slickclock` with `-p blurt`. Run `cargo test --locked -p blurt` on any
platform to test the command bar logic.

## License

Blurt is licensed under the [Apache License 2.0](../../LICENSE).
