//! The command bar and notes shared by Blurt and SlickClock. `win` is everything that needs Windows; the rest is logic that runs and
//! is tested on any OS.
pub mod complete;
pub mod config;
pub mod engine;
pub mod folder;
pub mod history;
pub mod idle;
pub mod math;
pub mod notes;
pub mod place;
pub mod queue;
pub mod sound;
pub mod store;
#[cfg(windows)]
pub mod win;
pub mod words;
