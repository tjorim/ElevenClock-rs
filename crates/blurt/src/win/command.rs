//! The UTF-16 command format used by the bar and its combined host.
use super::util::wide;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    System::DataExchange::COPYDATASTRUCT,
    UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, SendMessageTimeoutW, ASFW_ANY, SMTO_ABORTIFHUNG, WM_COPYDATA,
    },
};

const MAX_BYTES: usize = 64 * 1024;

/// Forward a command and report whether the receiving window accepted it.
#[allow(clippy::not_unsafe_ptr_arg_deref)] // HWND is an opaque handle that USER validates.
pub fn send_line(window: HWND, tag: usize, line: &str, timeout_ms: u32) -> bool {
    if window.is_null() {
        return false;
    }
    let text = wide(line);
    let bytes = text.len() * size_of::<u16>();
    if bytes > MAX_BYTES {
        return false;
    }
    let data = COPYDATASTRUCT {
        dwData: tag,
        cbData: bytes as u32,
        lpData: text.as_ptr().cast_mut().cast(),
    };
    let mut accepted = 0;
    // SAFETY: both the structure and its buffer stay live until the synchronous send returns.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            0,
            &raw const data as LPARAM,
            SMTO_ABORTIFHUNG,
            timeout_ms,
            &mut accepted,
        ) != 0
            && accepted == 1
    }
}

/// Copy a command before returning from the window procedure.
///
/// # Safety
///
/// `lparam` must be from the current, system-marshalled `WM_COPYDATA` callback.
pub unsafe fn receive_line(lparam: LPARAM, tag: usize) -> Option<String> {
    // SAFETY: the message's structure and payload are valid during this callback.
    let data = unsafe { (lparam as *const COPYDATASTRUCT).as_ref()? };
    let len = data.cbData as usize;
    if data.dwData != tag
        || data.lpData.is_null()
        || len == 0
        || len > MAX_BYTES
        || !len.is_multiple_of(2)
    {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(data.lpData.cast::<u8>(), len) };
    // A marshalled byte buffer need not be aligned for u16.
    let units: Vec<u16> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|&unit| unit != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receive(tag: usize, bytes: &[u8]) -> Option<String> {
        let data = COPYDATASTRUCT {
            dwData: tag,
            cbData: bytes.len() as u32,
            lpData: bytes.as_ptr().cast_mut().cast(),
        };
        // SAFETY: a local fixture with the same layout and lifetime as a marshalled message.
        unsafe { receive_line(&raw const data as LPARAM, 1) }
    }

    #[test]
    fn copies_empty_and_quoted_unicode_commands() {
        assert_eq!(receive(1, &[0, 0]), Some(String::new()));
        let line = r#"np "C:\Müller\日本語.txt""#;
        let bytes: Vec<_> = wide(line).into_iter().flat_map(u16::to_le_bytes).collect();
        assert_eq!(receive(1, &bytes).as_deref(), Some(line));
    }

    #[test]
    fn rejects_other_messages_and_malformed_payloads() {
        assert_eq!(unsafe { receive_line(0, 1) }, None);
        assert_eq!(receive(2, &[0, 0]), None);
        assert_eq!(receive(1, &[]), None);
        assert_eq!(receive(1, &[65, 0, 0]), None);
        assert_eq!(receive(1, &vec![0; MAX_BYTES + 2]), None);
    }
}
