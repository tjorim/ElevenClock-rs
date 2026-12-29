//! Blurt as a library. `win` is the whole Windows program; everything else is logic that runs and is
//! tested on any OS.
pub mod complete;
pub mod config;
pub mod engine;
pub mod history;
pub mod idle;
pub mod math;
pub mod place;
#[cfg(windows)]
pub mod win;
pub mod words;
