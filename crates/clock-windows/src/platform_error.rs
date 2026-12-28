//! The app's failure to start or keep running, as shown to the user.
use crate::bindings::*;
use std::fmt;
use windows_core::{PCWSTR, w};

/// Native failures are retained for developer investigation, with a GUI error
/// surface for users. No stdout, console attachment or implicit fallback.
#[derive(Debug)]
pub struct PlatformError {
    context: &'static str,
    source: windows_core::Error,
}
impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.context, self.source)
    }
}
impl std::error::Error for PlatformError {}
impl From<windows_core::Error> for PlatformError {
    fn from(source: windows_core::Error) -> Self {
        Self::new("ElevenClock-rs could not start", source)
    }
}
impl PlatformError {
    pub fn new(context: &'static str, source: windows_core::Error) -> Self {
        Self { context, source }
    }
    /// An error with no underlying Win32 failure, such as an unresponsive peer.
    pub fn message(context: &'static str) -> Self {
        Self::new(
            context,
            windows_core::Error::new(windows_core::HRESULT(0x80004005u32 as i32), "Failed"),
        )
    }
    pub fn show(&self) {
        let text: Vec<u16> = self.to_string().encode_utf16().chain(Some(0)).collect();
        // SAFETY: text is NUL terminated and lives throughout this synchronous call.
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                w!("ElevenClock-rs"),
                (MB_OK | MB_ICONERROR) as u32,
            );
        }
    }
}
