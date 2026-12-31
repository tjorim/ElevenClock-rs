//! Hears from Explorer when a full-screen window comes or goes.
//!
//! A window that grows to full screen while it stays in front (F11, a video player) causes
//! no foreground event. One that closes does, but before Explorer has put its taskbar back
//! on top. Explorer tells app bars at the right moment, so the host window registers as an
//! app bar that never asks for a place on the screen.
use crate::bindings::{
    ABM_NEW, ABM_REMOVE, ABN_FULLSCREENAPP, APPBARDATA, HWND, SHAppBarMessage, WM_APP, WPARAM,
};
use std::{
    sync::{Mutex, PoisonError, mpsc},
    time::Duration,
};

/// What Explorer sends the host window; `wparam` says what it is about.
pub const WM_APP_BAR: u32 = WM_APP as u32 + 20;
/// How long a stuck Explorer may hold up the exit.
const REMOVE_LIMIT: Duration = Duration::from_millis(500);

pub fn is_full_screen_notice(message: u32, wparam: WPARAM) -> bool {
    message == WM_APP_BAR && wparam == ABN_FULLSCREENAPP as usize
}

pub struct AppBar {
    host: usize,
    registered: bool,
}

impl AppBar {
    pub fn new(host: HWND) -> Self {
        Self {
            host: host as usize,
            registered: false,
        }
    }

    /// Each Explorer keeps its own list, so also after it restarted. Without a
    /// registration the recovery poll still notices a full-screen window.
    pub fn register(&mut self) {
        self.registered = true;
        drop(send(ABM_NEW as u32, self.host));
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        // Explorer forgets a window that is gone by itself, only later.
        if self.registered {
            let _ = send(ABM_REMOVE as u32, self.host).recv_timeout(REMOVE_LIMIT);
        }
    }
}

/// Explorer answers before the call returns, so it runs on a thread of its own: a busy
/// Explorer must not hold up the clock. The receiver hears when it is done.
fn send(message: u32, host: usize) -> mpsc::Receiver<()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let (done, finished) = mpsc::channel();
    let _ = std::thread::Builder::new().spawn(move || {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: host as *mut _,
            uCallbackMessage: WM_APP_BAR,
            ..Default::default()
        };
        // SAFETY: a complete structure that outlives the call. Explorer checks the handle.
        unsafe { SHAppBarMessage(message, &mut data) };
        let _ = done.send(());
    });
    finished
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_full_screen_notice_counts() {
        assert!(is_full_screen_notice(WM_APP_BAR, 2));
        for other in [0, 1, 3] {
            assert!(!is_full_screen_notice(WM_APP_BAR, other));
        }
        assert!(!is_full_screen_notice(WM_APP as u32, 2));
    }
}
