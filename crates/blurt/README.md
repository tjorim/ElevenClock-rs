# Blurt

A small floating command line for Windows, written in Rust. Type a word, press Enter, and it opens
a program, folder, file or web page. It also does sums and keeps notes.

Blurt is an independent program inspired by [SlickRun](https://bayden.com/slickrun/) by Eric Lawrence.
It contains no SlickRun code or artwork and is not affiliated with it. It can import SlickRun word
packs (`.qrs`) and libraries (`.srl`).

See [HELP.txt](HELP.txt) for everything it can do.

## Build

On Windows: `cargo build --release`

From Linux:

    sudo apt-get install mingw-w64
    rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu

`cargo test` runs the logic tests on any system. `src/win` is the Windows interface; the rest of
`src` is plain logic.
