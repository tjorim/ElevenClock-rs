//! Where new windows go.

/// Top edge for a window of height `h` that would like to be at `top`, moved clear of the bar where the
/// screen has room. Ranges are (top, bottom).
pub fn clear_of(top: i32, h: i32, bar: (i32, i32), area: (i32, i32), gap: i32) -> i32 {
    if top >= bar.1 || top + h <= bar.0 { return top }
    let (below, above) = (bar.1 + gap, bar.0 - gap - h);
    if below + h <= area.1 { below } else if above >= area.0 { above } else { top }
}

#[cfg(test)]
mod tests {
    use super::clear_of;
    #[test]
    fn windows_open_clear_of_the_bar() {
        let area = (0, 900);
        assert_eq!(clear_of(300, 400, (100, 130), area, 8), 300);
        assert_eq!(clear_of(230, 440, (225, 256), area, 8), 264);
        assert_eq!(clear_of(230, 440, (600, 630), area, 8), 152);
        // No room on either side: stay put rather than leave the screen.
        assert_eq!(clear_of(100, 700, (430, 460), area, 8), 100);
    }
}
