//! Capture of a small part of the composited screen (see [`crate::matching`]).
//!
//! The screen DC capture includes DWM's acrylic blending; a `GetDC` on Explorer's
//! own window may not. What the pixels mean is decided by the portable rules.
use crate::bindings::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HGDIOBJ, ReleaseDC, SRCCOPY,
    SelectObject,
};
use clock_core::PhysicalRect;

/// The pixels of a screen region, row by row from the top, as 32-bit B,G,R words.
/// `None` when the capture fails.
pub fn capture(region: PhysicalRect) -> Option<Vec<u32>> {
    let width = region.width();
    let height = region.height();
    if width <= 0 || height <= 0 {
        return None;
    }
    // SAFETY: every GDI object is created and released in this call; the DIB
    // section's bits pointer is valid while the section lives.
    unsafe {
        let screen = GetDC(None);
        if screen.is_null() {
            return None;
        }
        let memory = CreateCompatibleDC(Some(screen));
        if memory.is_null() {
            let _ = ReleaseDC(None, screen);
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
        let section = CreateDIBSection(
            Some(screen),
            core::ptr::from_ref(&info),
            DIB_RGB_COLORS as u32,
            &mut bits,
            None,
            0,
        );
        if section.is_null() || bits.is_null() {
            let _ = DeleteDC(memory);
            let _ = ReleaseDC(None, screen);
            return None;
        }
        let original = SelectObject(memory, section as HGDIOBJ);
        let copied = BitBlt(
            memory,
            0,
            0,
            width,
            height,
            Some(screen),
            region.left(),
            region.top(),
            SRCCOPY,
        );
        // GDI batches drawing: flush before reading the section's memory.
        let result = (copied.as_bool() && GdiFlush().as_bool()).then(|| {
            std::slice::from_raw_parts(bits as *const u32, (width * height) as usize).to_vec()
        });
        // A bitmap still selected into a DC cannot be deleted.
        SelectObject(memory, original);
        let _ = DeleteObject(section as HGDIOBJ);
        let _ = DeleteDC(memory);
        let _ = ReleaseDC(None, screen);
        result
    }
}
