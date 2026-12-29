//! Safe platform facade. Native resources stay on their owning thread/process.

#[cfg(windows)]
#[doc(hidden)]
#[allow(non_upper_case_globals, non_snake_case)]
pub mod bindings;

#[cfg(windows)]
mod apartment;
#[cfg(windows)]
pub mod date_names;
#[cfg(windows)]
mod platform_error;
#[cfg(windows)]
#[doc(hidden)]
pub mod sampler;
#[cfg(windows)]
mod settings_app;
pub mod taskbar;
#[cfg(test)]
mod test_names;
#[cfg(windows)]
pub use platform_error::PlatformError;

pub mod overlay;

#[cfg(windows)]
pub mod inventory_facts;
#[cfg(any(windows, test))]
mod inventory_version;
pub mod logging;
pub mod managed;
pub mod matching;
pub mod preferences_store;
pub mod report_files;
pub mod settings_model;
pub mod settings_window;
pub mod startup;
pub mod summary_output;
pub mod support;
pub mod sweep;
pub mod template_protocol;
pub mod templates;
pub mod update_check;
pub mod update_policy;
pub mod whats_new;

pub mod render;
pub mod theme;
pub mod time_zone;
#[cfg(any(windows, test))]
pub(crate) mod ui_guard;

#[cfg(windows)]
pub(crate) mod accessibility;
pub mod calendar;
pub mod clock_time;
pub mod container;
pub mod events;
pub mod instance;
pub mod interaction;
pub mod runtime;
pub mod tray;
pub mod ui;
