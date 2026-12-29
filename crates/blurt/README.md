# Blurt

A small floating command line for Windows, written in Rust. Type a word, press Enter, and it opens
a program, folder, file or web page. It also does sums and keeps notes.

Blurt is an independent program inspired by [SlickRun](https://bayden.com/slickrun/) by Eric Lawrence.
It contains no SlickRun code or artwork and is not affiliated with it. It can import SlickRun word
packs (`.qrs`) and libraries (`.srl`).

See [HELP.txt](HELP.txt) for everything it can do.

## How this was made

Blurt's code was written from scratch to behave in a similar way to SlickRun. What SlickRun does was
learned from:

- its public help pages and changelog, and its author's blog post about it
- the readable text and the list of resources in its installer and program file
- its word pack format, using the packs it offers for download

SlickRun's machine code was not decompiled, and none of its code, icons, sounds or word packs are
included here.

## Build

On Windows: `cargo build --release`

From Linux:

    sudo apt-get install mingw-w64
    rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu

GitHub builds and tests every push on Windows. Pushing a tag such as `v0.3.0`, matching the version in
`Cargo.toml`, also publishes `blurt.exe` as a pre-release.

`cargo test` runs the logic tests on any system. `src/win` is the Windows interface; the rest of
`src` is plain logic.
