# Blurt

SlickClock's command bar: a small floating command line for Windows, written in Rust. It was a separate program until
SlickClock 0.3, and the crate kept its name. Type a word, press Enter, and it opens
a program, folder, file or web page. It also does sums and keeps notes.

Blurt is an independent program inspired by [SlickRun](https://bayden.com/slickrun/) by Eric Lawrence.
It contains no SlickRun code or artwork and is not affiliated with it. It can import SlickRun word
packs (`.qrs`) and libraries (`.srl`).

See the Help page in Settings, or [its text](../../src/help.rs), for everything it can do.

## How this was made

Blurt's code was written from scratch to behave in a similar way to SlickRun. What SlickRun does was
learned from:

- its public help pages and changelog, and its author's blog post about it
- the readable text and the list of resources in its installer and program file
- its word pack format, using the packs it offers for download

SlickRun's machine code was not decompiled, and none of its code, icons, sounds or word packs are
included here.

## Build

It is built as part of [SlickClock](../../README.md). `cargo test -p blurt` runs the logic tests on any system.
`src/win` is the Windows interface and `src/store.rs` the files; the rest of `src` is plain logic.
