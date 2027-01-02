//! What the app's own drawn windows (the calendar pop-up and Settings) share:
//! their rectangle, and on Windows their Direct2D target and the plumbing of a
//! UI Automation provider.

#[cfg(windows)]
pub(crate) mod dialogs;
#[cfg(windows)]
pub(crate) mod native;
#[cfg(windows)]
pub(crate) mod uia;

pub use window_controls::{geometry::ClientRect, input::Wheel};
